//! Deterministic skill controller for the flat-world hunt laboratory.
use crate::procedural_gait::{GroundCommand, ProceduralGait, Species};
use spider_core::{
    biomechanics::{solve_leg, Frame3D},
    vec3::Vec3,
    Vec2,
};
use spider_eco::ground::{Event, Kind, Prey, PreyState};
use spider_world::{arena::Arena, Rect};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HuntPhase {
    Observe,
    Orient,
    Approach,
    Pursue,
    Intercept,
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
    vibration_age: f64,
    observed: Vec2,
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
            vibration_age: f64::INFINITY,
            observed: position,
        })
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

    fn leap_pose(
        &mut self,
        offset: Vec2,
        height: f64,
        airborne: bool,
        tuck: f64,
    ) -> Result<(), String> {
        let base = &self.leap.as_ref().ok_or("missing leap")?.base;
        let mut frame = base.clone();
        frame.body.origin = frame.body.origin + Vec3::from_xy(offset, height);
        let origin = frame.body.origin;
        let yaw = frame.body.yaw;
        let rig = self.motor.rig();
        let folded = tuck * rig.body_length_u;
        let mut poses = Vec::with_capacity(rig.legs.len());
        for (leg, model) in frame.legs.iter_mut().zip(&rig.legs) {
            let root = origin + model.root.rotate(0.0, 0.0, yaw);
            let outward = (model.home - model.root.xy())
                .rotate(yaw)
                .normalized_or_zero();
            leg.target = leg.target
                + Vec3::from_xy(
                    offset - outward * (folded * 0.045),
                    height.max(0.0) + folded * 0.025,
                );
            leg.stance = !airborne;
            let geometry = solve_leg(
                root,
                leg.target,
                Vec3::from_xy(outward, 0.0),
                Vec3::UP,
                model.anatomy,
            )
            .map_err(|e| format!("jump geometry {}: {e:?}", model.name))?;
            if geometry.joints.iter().any(|p| p.z < -1e-8) {
                return Err("jump geometry below ground".into());
            }
            leg.geometry = Ok(geometry);
            poses.push(geometry);
        }
        frame.min_reach_margin = poses
            .iter()
            .map(|geometry| geometry.reach_margin)
            .reduce(f64::min);
        frame.min_capsule_clearance = Some(
            self.motor
                .clearance(&poses, origin, yaw)
                .ok_or("overlapping capsules in jump pose")?,
        );
        self.frame = frame;
        Ok(())
    }

    fn begin_leap(&mut self, l: f64) -> Result<bool, String> {
        let base = self.motor.frame().clone();
        let from = base.body.origin.xy();
        let prey = &self.prey[0];
        // Gravity is physical. The rig's mm-to-u conversion keeps all
        // trajectory samples in the same canonical coordinates as the feet.
        let gravity = self.motor.rig().units.mm_to_u(9806.65)?;
        let duration = 0.072;
        let goal = prey.position.xy() + prey.velocity * (duration + 0.06);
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
        self.vibration_age += dt;
        let hunter = self.frame.body.origin.xy();
        for prey in &mut self.prey {
            let margin = prey.radius();
            let event = prey.advance(dt, hunter, |a, b| self.arena.clear(a, b, margin));
            if event == Some(Event::Vibration) {
                self.vibration_age = 0.0;
            }
            self.events.extend(event);
        }
        let l = self.motor.rig().body_length_u;
        let prey = &self.prey[0];
        let distance = prey.position.xy().dist(hunter);
        let visible = self.arena.clear(hunter, prey.position.xy(), 0.0);
        let sensed = visible && distance <= l * 4.8
            || self.species == Species::Trochosa && self.vibration_age < 0.22 && distance < 4.0 * l;
        if sensed {
            self.observed = prey.position.xy();
        }
        let halted = GroundCommand::default();
        let reach = 0.32 * l;

        match self.phase {
            HuntPhase::Observe => {
                self.ground(halted)?;
                if sensed && self.phase_time >= 0.08 {
                    self.events.extend(self.prey[0].detect());
                    self.enter(if self.species == Species::Phidippus {
                        HuntPhase::Orient
                    } else {
                        HuntPhase::Pursue
                    });
                }
            }
            HuntPhase::Orient => {
                self.drive(self.observed, 0.0, 0.0)?;
                let heading = Vec2::from_angle(self.frame.body.yaw);
                if heading.dot((self.observed - hunter).normalized_or_zero()) > 0.97 {
                    self.enter(HuntPhase::Approach);
                }
            }
            HuntPhase::Approach => {
                let ready = sensed && distance < 1.77 * l && self.prey[0].position.z < 0.08 * l;
                self.drive(self.observed, if ready { 0.0 } else { 0.32 }, 1.48 * l)?;
                if ready && self.settled() {
                    self.begin_leap(l)?;
                }
            }
            HuntPhase::Pursue => {
                self.drive(self.observed, 0.52, 0.78 * l)?;
                if sensed && distance < 1.8 * l {
                    self.enter(HuntPhase::Intercept);
                }
            }
            HuntPhase::Intercept => {
                let predicted = self.observed + self.prey[0].velocity * 0.12;
                self.drive(predicted, 0.38, 0.57 * l)?;
                if sensed && distance < 0.95 * l && self.prey[0].position.z <= 0.08 * l {
                    self.events.extend(self.prey[0].attack());
                    self.enter(HuntPhase::Lunge);
                }
            }
            HuntPhase::Prepare => {
                let t = (self.phase_time / 0.053).min(1.0);
                self.leap_pose(Vec2::ZERO, -0.022 * l * t, false, 0.0)?;
                if t == 1.0 {
                    self.enter(HuntPhase::Impulse);
                }
            }
            HuntPhase::Impulse => {
                let t = (self.phase_time / 0.015).min(1.0);
                self.leap_pose(Vec2::ZERO, -0.022 * l * (1.0 - t), false, 0.0)?;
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
                let tuck = if landed {
                    0.0
                } else {
                    (std::f64::consts::PI * t / leap.duration).sin().powi(2)
                };
                self.leap_pose(offset, height, !landed, tuck)?;
                if landed {
                    self.motor.translate_ground(offset);
                    self.enter(HuntPhase::Land);
                }
                let grasp = self.grasp();
                self.events.extend(self.prey[0].contact(grasp, reach));
            }
            HuntPhase::Lunge => {
                self.drive(self.observed, 0.52, 0.35 * l)?;
                let grasp = self.grasp();
                let front = Vec2::from_angle(self.frame.body.yaw);
                if (self.prey[0].position.xy() - self.frame.body.origin.xy()).dot(front) > 0.0 {
                    self.events.extend(self.prey[0].contact(grasp, reach));
                }
                if self.prey[0].state == PreyState::Held || self.phase_time > 0.24 {
                    self.enter(HuntPhase::Recover);
                }
            }
            HuntPhase::Land => {
                self.ground(halted)?;
                self.leap = None;
                self.enter(HuntPhase::Recover);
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
        self.frame.tick = self.tick;
        Ok(())
    }
}
