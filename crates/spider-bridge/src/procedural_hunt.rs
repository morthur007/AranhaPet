//! Deterministic skill controller for the flat-world hunt laboratory.
use crate::{
    procedural_gait::{GroundCommand, ProceduralGait, Species},
    procedural_needs, procedural_senses,
};
use spider_brain::experience::{Brain, Experience, Opportunity, Strategy};
use spider_brain::physiology::{Needs, Physiology};
use spider_brain::senses::{Evidence, GroundPulse, LandmarkKind, Observer, Perception, Visual};
use spider_core::{
    biomechanics::{solve_leg, Frame3D},
    vec3::Vec3,
    Vec2,
};
use spider_eco::ground::{Event, Kind, Prey, PreyState};
use spider_world::{arena::Arena, Rect};
use std::{f64::consts::PI, path::Path};

const STALK_TIME: f64 = 0.18;
const LUNGE_ACCELERATION: f64 = 0.045;
const LAND_TIME: f64 = 0.085;

fn smooth(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HuntPhase {
    Observe,
    Rest,
    Orient,
    Approach,
    Pursue,
    Intercept,
    Stalk,
    Prepare,
    Impulse,
    Flight,
    Lunge,
    Land,
    Recover,
    Feed,
    Done,
}

#[derive(Clone)]
struct Leap {
    base: Frame3D,
    offset: Vec2,
    duration: f64,
    gravity: f64,
}

pub struct Hunt {
    species: Species,
    motor: ProceduralGait,
    arena: Arena,
    prey: Vec<Prey>,
    events: Vec<Event>,
    phase: HuntPhase,
    phase_time: f64,
    tick: u64,
    frame: Frame3D,
    leap: Option<Leap>,
    perception: Perception,
    physiology: Physiology,
    brain: Brain,
    inspected_prey: bool,
    lunge_direction: Vec2,
    ground_trim: Vec2,
}

impl Hunt {
    pub fn load(root: &Path, species: Species, kind: Kind) -> Result<Self, String> {
        if species == Species::Latrodectus {
            return Err("the active hunt lab supports Phidippus and Trochosa".into());
        }
        let motor = ProceduralGait::load(root, species)?;
        let l = motor.rig().body_length_u;
        let arena = Arena::new(
            Rect::new(Vec2::new(-8.0 * l, -6.0 * l), Vec2::new(12.0 * l, 6.0 * l))?,
            vec![Rect::new(
                Vec2::new(2.1 * l, -3.0 * l),
                Vec2::new(2.65 * l, -1.85 * l),
            )?],
            vec![Vec2::new(2.3 * l, 0.65 * l), Vec2::new(5.0 * l, 2.0 * l)],
        )?;
        let position = arena.interests()[0];
        let prey = vec![Prey::new(kind, position, Vec2::new(1.0, 0.12), l)];
        Ok(Self {
            species,
            frame: motor.frame().clone(),
            motor,
            arena,
            prey,
            events: Vec::new(),
            phase: HuntPhase::Observe,
            phase_time: 0.0,
            tick: 0,
            leap: None,
            perception: Perception::new(procedural_senses::profile(species), l)?,
            physiology: Physiology::new(procedural_senses::profile(species), None)?,
            brain: Brain::new(procedural_senses::profile(species), Experience::default()),
            inspected_prey: false,
            lunge_direction: Vec2::ZERO,
            ground_trim: Vec2::ZERO,
        })
    }

    pub fn with_initial_needs(mut self, initial: Needs) -> Result<Self, String> {
        self.physiology.restore(initial)?;
        Ok(self)
    }

    pub fn needs(&self) -> Needs {
        self.physiology.state()
    }

    pub fn with_experience(mut self, experience: Experience) -> Self {
        self.brain = Brain::new(procedural_senses::profile(self.species), experience);
        self
    }

    pub fn brain(&self) -> &Brain {
        &self.brain
    }

    fn selected(&self) -> Option<Strategy> {
        self.brain.decision().map(|decision| decision.strategy)
    }

    pub fn frame(&self) -> &Frame3D {
        &self.frame
    }
    pub fn phase(&self) -> HuntPhase {
        self.phase
    }
    pub fn prey(&self) -> &[Prey] {
        &self.prey
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    pub fn arena(&self) -> &Arena {
        &self.arena
    }
    pub fn perception(&self) -> &Perception {
        &self.perception
    }
    pub fn motor(&self) -> &ProceduralGait {
        &self.motor
    }

    fn enter(&mut self, phase: HuntPhase) {
        self.phase = phase;
        self.phase_time = 0.0;
    }

    fn grasp(&self) -> Vec3 {
        let body = self.frame.body;
        let xy = body.origin.xy() + self.motor.rig().mouth.rotate(body.yaw);
        Vec3::from_xy(
            xy,
            (body.origin.z - self.motor.rig().height).max(0.0)
                + 0.055 * self.motor.rig().body_length_u,
        )
    }

    fn settled(&self) -> bool {
        self.motor.actual().velocity.len() < 1e-7
            && self.motor.actual().yaw_rate.abs() < 1e-7
            && self.motor.frame().legs.iter().all(|leg| leg.stance)
    }

    fn drive(&mut self, goal: Vec2, throttle: f64, stop_radius: f64) -> Result<(), String> {
        let body = self.motor.frame().body;
        let origin = body.origin.xy();
        let l = self.motor.rig().body_length_u;
        let clearance = self.motor.rig().r_max;
        let route = self.arena.waypoint(origin, goal, clearance);
        let delta = route.unwrap_or(goal) - origin;
        let forward = Vec2::from_angle(body.yaw);
        let direction = delta.normalized_or_zero();
        let error = forward.cross(direction).atan2(forward.dot(direction));
        let profile = self.motor.profile();
        let speed = if route.is_some() && origin.dist(goal) > stop_radius {
            (origin.dist(goal) - stop_radius).min(0.5 * l) / (0.5 * l)
        } else {
            0.0
        };
        let command = GroundCommand {
            velocity: direction * (profile.max_speed * throttle * speed),
            yaw_rate: if error.abs() < 0.04 {
                0.0
            } else {
                (error * 4.0).clamp(-profile.max_yaw, profile.max_yaw)
            },
        };
        self.ground(command)
    }

    fn ground(&mut self, command: GroundCommand) -> Result<(), String> {
        let clearance = self.motor.rig().r_max;
        let arena = &self.arena;
        self.frame = self
            .motor
            .step_lab_in(command, |a, b| arena.clear(a, b, clearance))?
            .clone();
        Ok(())
    }

    fn solve_posture(&self, mut frame: Frame3D) -> Result<Frame3D, String> {
        let body = frame.body;
        let rig = self.motor.rig();
        let mut poses = Vec::with_capacity(rig.legs.len());
        for (leg, model) in frame.legs.iter_mut().zip(&rig.legs) {
            let root = body.transform(model.root);
            let outward = Vec3::from_xy(model.home - model.root.xy(), 0.0)
                .rotate(body.roll, body.pitch, body.yaw);
            let geometry = solve_leg(root, leg.target, outward, Vec3::UP, model.anatomy)
                .map_err(|error| format!("hunt geometry {}: {error:?}", model.name))?;
            if geometry.joints.iter().any(|p| p.z < -1e-8) {
                return Err("hunt geometry below ground".into());
            }
            leg.geometry = Ok(geometry);
            poses.push(geometry);
        }
        frame.min_reach_margin = poses.iter().map(|g| g.reach_margin).reduce(f64::min);
        frame.min_capsule_clearance = Some(
            self.motor
                .clearance(&poses, |joint| {
                    (joint - body.origin)
                        .rotate(0.0, 0.0, -body.yaw)
                        .rotate(0.0, -body.pitch, 0.0)
                        .rotate(-body.roll, 0.0, 0.0)
                })
                .ok_or("overlapping capsules in hunt pose")?,
        );
        Ok(frame)
    }

    fn leap_pose(
        &mut self,
        offset: Vec2,
        height: f64,
        pitch: f64,
        flight: Option<f64>,
    ) -> Result<(), String> {
        let base = &self.leap.as_ref().ok_or("missing leap")?.base;
        let mut frame = base.clone();
        frame.body.origin = frame.body.origin + Vec3::from_xy(offset, height);
        frame.body.pitch += pitch;
        let rig = self.motor.rig();
        for (leg, model) in frame.legs.iter_mut().zip(&rig.legs) {
            let folded = flight.map_or(0.0, |t| {
                let phase = (PI * t).sin().powi(2);
                let emphasis = if model.root.x > 0.0 {
                    1.0 - 0.25 * t
                } else {
                    0.65 + 0.4 * t
                };
                phase * emphasis * rig.body_length_u
            });
            let outward = (model.home - model.root.xy())
                .rotate(frame.body.yaw)
                .normalized_or_zero();
            leg.target = leg.target
                + Vec3::from_xy(
                    offset - outward * (folded * 0.065),
                    height.max(0.0) + folded * 0.037,
                );
            leg.stance = flight.is_none();
        }
        self.frame = self.solve_posture(frame)?;
        Ok(())
    }

    fn present_ground_pose(&mut self, l: f64) {
        let (drop, pitch) = match self.phase {
            HuntPhase::Stalk => {
                let load = smooth(self.phase_time / STALK_TIME);
                (0.026 * load, 0.044 * load)
            }
            HuntPhase::Lunge => {
                let release = 1.0 - smooth(self.phase_time / 0.055);
                (0.026 * release, 0.044 * release - 0.07 * (1.0 - release))
            }
            HuntPhase::Land => {
                let absorb = (PI * (self.phase_time / LAND_TIME).clamp(0.0, 1.0)).sin();
                (0.028 * absorb, 0.055 * absorb)
            }
            HuntPhase::Feed => {
                let dip = (PI * self.phase_time / 0.23).sin().powi(2);
                (0.014 * dip, 0.06 * dip)
            }
            HuntPhase::Prepare | HuntPhase::Impulse | HuntPhase::Flight => return,
            _ => (0.0, 0.0),
        };
        let blend = 1.0 - (-self.motor.lab_tick_seconds() / 0.012).exp();
        let trim = self.ground_trim.lerp(Vec2::new(drop, pitch), blend);
        if trim.len() < 1e-5 {
            self.ground_trim = Vec2::ZERO;
            return;
        }
        let mut pose = self.frame.clone();
        pose.body.origin.z -= trim.x * l;
        pose.body.pitch += trim.y;
        if let Ok(checked) = self.solve_posture(pose) {
            self.ground_trim = trim;
            self.frame = checked;
        }
    }

    fn begin_leap(&mut self, l: f64, target: Evidence) -> Result<bool, String> {
        let base = self.motor.frame().clone();
        let from = base.body.origin.xy();
        // Gravity is physical. The rig's mm-to-u conversion keeps all
        // trajectory samples in the same canonical coordinates as the feet.
        let gravity = self.motor.rig().units.mm_to_u(9806.65)?;
        let duration = 0.075;
        let goal = target.position + target.velocity.unwrap_or_default() * (duration + 0.06);
        let heading = Vec2::from_angle(base.body.yaw);
        let offset = goal - from - heading * self.motor.rig().mouth.x;
        if offset.len() > 2.5 * l
            || !self
                .arena
                .clear(from, from + offset, self.motor.rig().r_max)
        {
            return Ok(false);
        }
        self.leap = Some(Leap {
            base,
            offset,
            duration,
            gravity,
        });
        self.events.extend(self.prey[0].attack());
        self.enter(HuntPhase::Prepare);
        Ok(true)
    }

    pub fn step(&mut self) -> Result<(), String> {
        if self.phase == HuntPhase::Done {
            return Ok(());
        }
        let dt = self.motor.lab_tick_seconds();
        self.tick += 1;
        self.phase_time += dt;
        self.events.clear();
        let body = self.frame.body;
        let hunter = body.origin.xy();
        let mut pulses = Vec::new();
        let mut visual = Vec::new();
        for (id, prey) in self.prey.iter_mut().enumerate() {
            let margin = prey.radius();
            let event = prey.advance(dt, hunter, |a, b| self.arena.clear(a, b, margin));
            if event == Some(Event::Vibration) {
                pulses.push(GroundPulse {
                    id: id as u64,
                    position: prey.position.xy(),
                    amplitude: 1.0,
                });
            }
            self.events.extend(event);
            if matches!(
                prey.state,
                PreyState::Free | PreyState::Detected | PreyState::Attacked | PreyState::Escaped
            ) {
                visual.push(Visual {
                    id: id as u64,
                    position: prey.position,
                    velocity: prey.velocity,
                    class: procedural_senses::prey_class(prey.kind),
                });
            }
        }
        let observer = Observer {
            center: hunter,
            heading: body.yaw,
        };
        self.perception
            .sample(self.tick as f64 * dt, observer, &visual, &pulses, |a, b| {
                self.arena.clear(a, b, 0.0)
            })?;

        let l = self.motor.rig().body_length_u;
        for (id, &place) in self.arena.interests().iter().enumerate() {
            if hunter.dist(place) < 0.75 * l && self.arena.clear(hunter, place, 0.0) {
                self.perception
                    .remember_place(LandmarkKind::Interest, id, place);
            }
        }
        let halted = GroundCommand::default();
        let live = self.perception.live(0);
        if let Some(estimate) = live {
            if !self.inspected_prey && estimate.class.is_some() {
                self.physiology.inspected();
                self.inspected_prey = true;
            }
            if !pulses.is_empty() && estimate.channel == spider_brain::senses::Channel::Ground {
                self.physiology.alarm(0.17)?;
            }
        }
        let target = self.perception.track(0);
        let observed = target.map_or(hunter, |estimate| estimate.position);
        let velocity = target
            .and_then(|estimate| estimate.velocity)
            .unwrap_or_default();
        let distance = target.map_or(f64::INFINITY, |estimate| estimate.position.dist(hunter));
        if target.is_none()
            && matches!(
                self.phase,
                HuntPhase::Orient
                    | HuntPhase::Approach
                    | HuntPhase::Pursue
                    | HuntPhase::Intercept
                    | HuntPhase::Stalk
            )
        {
            self.brain.finish(false, 0.0);
            self.enter(HuntPhase::Observe);
        }
        let reach = 0.32 * l;
        if self.physiology.needs_rest()
            && matches!(
                self.phase,
                HuntPhase::Observe
                    | HuntPhase::Orient
                    | HuntPhase::Approach
                    | HuntPhase::Pursue
                    | HuntPhase::Intercept
                    | HuntPhase::Stalk
            )
        {
            self.brain.finish(false, 0.0);
            self.enter(HuntPhase::Rest);
        }
        let action = self.phase;
        let food_before = self.prey[0].nutrition;
        match action {
            HuntPhase::Rest => {
                self.ground(halted)?;
                if self.physiology.rested() && self.settled() {
                    self.enter(HuntPhase::Observe);
                }
            }
            HuntPhase::Observe => {
                self.ground(halted)?;
                if let Some(live) = live.filter(|_| {
                    self.physiology.wants_food()
                        && self.physiology.can_strike()
                        && self.phase_time >= self.physiology.observation_seconds()
                }) {
                    let class = live.class.or_else(|| self.perception.remembered_class(0));
                    self.brain
                        .choose(Opportunity::Prey(class), self.needs(), live.confidence);
                    self.brain.begin();
                    self.events.extend(self.prey[0].detect());
                    self.enter(if self.species == Species::Phidippus {
                        HuntPhase::Orient
                    } else {
                        HuntPhase::Pursue
                    });
                }
            }
            HuntPhase::Orient => {
                self.drive(observed, 0.0, 0.0)?;
                let heading = Vec2::from_angle(self.frame.body.yaw);
                if heading.dot((observed - hunter).normalized_or_zero()) > 0.97 {
                    self.enter(HuntPhase::Approach);
                }
            }
            HuntPhase::Approach => {
                let (trigger, stand_off) = if self.selected() == Some(Strategy::CloseLeap) {
                    (1.64, 1.35)
                } else {
                    (1.95, 1.65)
                };
                let ready = live.filter(|estimate| {
                    self.physiology.can_strike()
                        && distance < trigger * l
                        && estimate.height.is_some_and(|z| z < 0.08 * l)
                });
                self.drive(
                    observed,
                    if ready.is_some() { 0.0 } else { 0.32 },
                    stand_off * l,
                )?;
                if self.settled() {
                    if let Some(estimate) = ready {
                        self.begin_leap(l, estimate)?;
                    }
                }
            }
            HuntPhase::Pursue => {
                self.drive(observed, 0.52, 0.78 * l)?;
                if live.is_some() && distance < 1.8 * l {
                    self.enter(HuntPhase::Intercept);
                }
            }
            HuntPhase::Intercept => {
                let lead = if self.selected() == Some(Strategy::CloseLunge) {
                    0.035
                } else {
                    0.12
                };
                let predicted = observed + velocity * lead;
                self.drive(predicted, 0.29, 1.07 * l)?;
                if live.is_some() && distance < 1.34 * l {
                    self.enter(HuntPhase::Stalk);
                }
            }
            HuntPhase::Stalk => {
                let (lead, stand_off, trigger) = if self.selected() == Some(Strategy::CloseLunge) {
                    (0.025, 0.77, 1.05)
                } else {
                    (0.07, 0.96, 1.24)
                };
                let predicted = observed + velocity * lead;
                self.drive(predicted, 0.13, stand_off * l)?;
                if distance > 1.52 * l {
                    self.enter(HuntPhase::Intercept);
                } else if live
                    .and_then(|estimate| estimate.height)
                    .is_some_and(|z| z <= 0.08 * l)
                    && distance < trigger * l
                    && self.phase_time >= STALK_TIME
                    && self.physiology.can_strike()
                {
                    self.lunge_direction = (predicted - hunter).normalized_or_zero();
                    self.events.extend(self.prey[0].attack());
                    self.enter(HuntPhase::Lunge);
                }
            }
            HuntPhase::Prepare => {
                let t = smooth(self.phase_time / 0.082);
                self.leap_pose(Vec2::ZERO, -0.030 * l * t, 0.035 * t, None)?;
                if t == 1.0 {
                    self.enter(HuntPhase::Impulse);
                }
            }
            HuntPhase::Impulse => {
                let t = smooth(self.phase_time / 0.018);
                self.leap_pose(Vec2::ZERO, -0.030 * l * (1.0 - t), 0.035 * (1.0 - t), None)?;
                if t == 1.0 {
                    self.enter(HuntPhase::Flight);
                }
            }
            HuntPhase::Flight => {
                let leap = self.leap.as_ref().ok_or("missing flight plan")?;
                let t = self.phase_time.min(leap.duration);
                let height = 0.5 * leap.gravity * t * (leap.duration - t);
                let offset = leap.offset * (t / leap.duration);
                let landed = t >= leap.duration;
                let progress = t / leap.duration;
                let pitch = -0.098 * (2.0 * PI * progress).sin();
                self.leap_pose(offset, height, pitch, (!landed).then_some(progress))?;
                if landed {
                    self.motor.translate_ground(offset);
                    self.enter(HuntPhase::Land);
                }
                let grasp = self.grasp();
                self.events.extend(self.prey[0].contact(grasp, reach));
            }
            HuntPhase::Lunge => {
                let arena = &self.arena;
                let clearance = self.motor.rig().r_max;
                let burst = GroundCommand {
                    velocity: self.lunge_direction * (self.motor.profile().max_speed * 0.90),
                    yaw_rate: 0.0,
                };
                self.frame = self
                    .motor
                    .step_skill_in(burst, LUNGE_ACCELERATION, |a, b| {
                        arena.clear(a, b, clearance)
                    })?
                    .clone();
                let grasp = self.grasp();
                let front = Vec2::from_angle(self.frame.body.yaw);
                if (self.prey[0].position.xy() - self.frame.body.origin.xy()).dot(front) > 0.0 {
                    self.events.extend(self.prey[0].contact(grasp, reach));
                }
                if self.prey[0].state == PreyState::Held || self.phase_time > 0.095 {
                    self.enter(HuntPhase::Recover);
                }
            }
            HuntPhase::Land => {
                self.ground(halted)?;
                self.leap = None;
                if self.phase_time >= LAND_TIME {
                    self.enter(HuntPhase::Recover);
                }
            }
            HuntPhase::Recover => {
                self.ground(halted)?;
                if self.phase_time > 0.1 && self.settled() {
                    match self.prey[0].state {
                        PreyState::Held | PreyState::Immobilized => self.enter(HuntPhase::Feed),
                        _ => {
                            self.events.extend(self.prey[0].escape());
                            self.enter(HuntPhase::Observe);
                        }
                    }
                }
            }
            HuntPhase::Feed => {
                self.ground(halted)?;
                if self.prey[0].state == PreyState::Consumed {
                    self.enter(HuntPhase::Done);
                } else if self.prey[0].state == PreyState::Escaped {
                    self.enter(HuntPhase::Observe);
                }
            }
            HuntPhase::Done => {}
        }
        let grasp = self.grasp();
        self.events.extend(self.prey[0].handle(
            dt,
            grasp,
            reach * 1.5,
            self.phase == HuntPhase::Feed,
        ));
        let measured = procedural_needs::effort(&self.motor, body, self.frame.body);
        let skill_load: f64 = match action {
            HuntPhase::Impulse | HuntPhase::Lunge => 0.88,
            HuntPhase::Flight => 0.32,
            HuntPhase::Prepare | HuntPhase::Feed => 0.14,
            _ => 0.0,
        };
        let rest = matches!(
            action,
            HuntPhase::Rest | HuntPhase::Observe | HuntPhase::Recover
        ) && measured < 0.06;
        self.physiology
            .advance(dt, measured.max(skill_load), rest)?;
        self.physiology.meal(self.prey[0].nutrition - food_before)?;
        if self.events.contains(&Event::Escaped) {
            self.physiology.alarm(0.27)?;
        }
        self.brain.advance(dt, measured.max(skill_load));
        if self.prey[0].state == PreyState::Consumed {
            self.brain.finish(true, self.prey[0].nutrition);
        } else if self.events.contains(&Event::Escaped) {
            self.brain.finish(false, 0.0);
        }
        self.present_ground_pose(l);
        self.frame.tick = self.tick;
        Ok(())
    }
}
