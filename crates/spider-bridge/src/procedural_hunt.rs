//! Deterministic skill controller for the flat-world hunt laboratory.
use crate::{
    procedural_gait::{GroundCommand, ProceduralGait, Species},
    procedural_habitat::{Water, WaterMemory},
    procedural_needs, procedural_senses,
};
use spider_brain::experience::{Brain, Experience, Opportunity, Strategy};
use spider_brain::physiology::{Needs, Physiology};
use spider_brain::senses::{
    Evidence, GroundPulse, LandmarkKind, Observer, Perception, PreyClass, Visual,
};
use spider_core::{
    biomechanics::{solve_leg, Frame3D},
    vec3::Vec3,
    Vec2,
};
use spider_eco::ground::{Event, Kind, Prey, PreyState};
use spider_world::{arena::Arena, Rect};
use std::{f64::consts::PI, path::Path};

// Real-time skills are unchanged. Only the reduced metabolic clock is scaled.
pub(crate) const SHARED_METABOLISM: f64 = 0.12;
const STALK_TIME: f64 = 0.18;
const LUNGE_ACCELERATION: f64 = 0.045;
const LAND_TIME: f64 = 0.085;

fn smooth(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HuntPhase {
    Observe,
    Explore,
    Drink,
    Rest,
    Orient,
    Approach,
    Pursue,
    Intercept,
    Search,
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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Leap {
    base: Frame3D,
    offset: Vec2,
    duration: f64,
    gravity: f64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SharedContext {
    traits: crate::cognition::Personality,
    preferences: Vec<f64>,
    shelter: Option<Vec2>,
    rest_goal: Option<Vec2>,
    routine: crate::cognition::Routine,
    routine_since: f64,
    next_routine: f64,
    routine_cycle: u64,
    approach_bias: f64,
    event: Option<Event>,
    visits: Vec<f64>,
    goal: Option<usize>,
    peers: Vec<(Vec2, Vec2, f64)>,
    social_air: Option<f64>,
    social_display: f64,
}

pub struct Hunt {
    species: Species,
    taxon: crate::biology::Taxon,
    refined_gestures: bool,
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
    last_sighting: Option<Evidence>,
    last_class: Option<PreyClass>,
    search_point: Vec2,
    search_direction: Vec2,
    search_index: usize,
    lunge_direction: Vec2,
    ground_trim: Vec2,
    continuous: bool,
    water: Option<Water>,
    explore_index: usize,
    travel_time: f64,
    prey_age: f64,
    meals: u64,
    shared: Option<SharedContext>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct HuntSnapshot {
    motor: crate::procedural_gait::GaitSnapshot,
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
    last_sighting: Option<Evidence>,
    last_class: Option<PreyClass>,
    search_point: Vec2,
    search_direction: Vec2,
    search_index: usize,
    lunge_direction: Vec2,
    ground_trim: Vec2,
    continuous: bool,
    water: Option<Water>,
    explore_index: usize,
    travel_time: f64,
    prey_age: f64,
    meals: u64,
    shared: Option<SharedContext>,
}

impl Hunt {
    pub(crate) fn snapshot(&self) -> HuntSnapshot {
        HuntSnapshot {
            motor: self.motor.snapshot(),
            prey: self.prey.clone(),
            events: self.events.clone(),
            phase: self.phase,
            phase_time: self.phase_time,
            tick: self.tick,
            frame: self.frame.clone(),
            leap: self.leap.clone(),
            perception: self.perception.clone(),
            physiology: self.physiology.clone(),
            brain: self.brain.clone(),
            inspected_prey: self.inspected_prey,
            last_sighting: self.last_sighting,
            last_class: self.last_class,
            search_point: self.search_point,
            search_direction: self.search_direction,
            search_index: self.search_index,
            lunge_direction: self.lunge_direction,
            ground_trim: self.ground_trim,
            continuous: self.continuous,
            water: self.water.clone(),
            explore_index: self.explore_index,
            travel_time: self.travel_time,
            prey_age: self.prey_age,
            meals: self.meals,
            shared: self.shared.clone(),
        }
    }

    pub(crate) fn restore_snapshot(&mut self, state: HuntSnapshot) -> Result<(), String> {
        let Some(shared) = &state.shared else {
            return Err("missing shared hunter context".into());
        };
        if !state.continuous
            || !self.motor.snapshot_frame_valid(&state.frame)
            || shared.visits.len() != self.arena.interests().len()
            || shared.preferences.len() != self.arena.interests().len()
            || shared.goal.is_some_and(|id| id >= shared.visits.len())
            || state.prey.len() > 1
            || state.search_index >= 3
            || !state.phase_time.is_finite()
            || state.phase_time < 0.0
            || !state.brain.experience().valid()
            || state.leap.as_ref().is_some_and(|l| {
                !self.motor.snapshot_frame_valid(&l.base)
                    || !l.offset.is_finite()
                    || !l.duration.is_finite()
                    || l.duration <= 0.0
                    || !l.gravity.is_finite()
                    || l.gravity <= 0.0
            })
        {
            return Err("invalid saved hunt state".into());
        }
        let needs = state.physiology.state();
        if ![
            needs.hunger,
            needs.energy,
            needs.fatigue,
            needs.hydration,
            needs.curiosity,
            needs.fear,
        ]
        .into_iter()
        .all(|v| (0.0..=1.0).contains(&v))
            || needs.silk.is_some()
        {
            return Err("invalid saved physiology".into());
        }
        self.motor.restore_snapshot(state.motor)?;
        self.prey = state.prey;
        self.events = state.events;
        self.phase = state.phase;
        self.phase_time = state.phase_time;
        self.tick = state.tick;
        self.frame = state.frame;
        self.leap = state.leap;
        self.perception = state.perception;
        self.physiology = state.physiology;
        self.brain = state.brain;
        self.inspected_prey = state.inspected_prey;
        self.last_sighting = state.last_sighting;
        self.last_class = state.last_class;
        self.search_point = state.search_point;
        self.search_direction = state.search_direction;
        self.search_index = state.search_index;
        self.lunge_direction = state.lunge_direction;
        self.ground_trim = state.ground_trim;
        self.continuous = state.continuous;
        self.water = state.water;
        self.explore_index = state.explore_index;
        self.travel_time = state.travel_time;
        self.prey_age = state.prey_age;
        self.meals = state.meals;
        self.shared = state.shared;
        Ok(())
    }
}

impl Hunt {
    pub fn load(root: &Path, species: Species, kind: Kind) -> Result<Self, String> {
        Self::load_taxon(root, crate::biology::Taxon::legacy(species), kind)
    }
    pub(crate) fn load_taxon(
        root: &Path,
        taxon: crate::biology::Taxon,
        kind: Kind,
    ) -> Result<Self, String> {
        let species = taxon.controller();
        if species == Species::Latrodectus {
            return Err("the active hunt lab supports Phidippus and Trochosa".into());
        }
        let motor = ProceduralGait::load_taxon(root, taxon)?;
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
        let mut perception = Perception::new(procedural_senses::profile(species), l)?;
        taxon.tune_senses(&mut perception);
        Ok(Self {
            species,
            taxon,
            refined_gestures: taxon.novel(),
            frame: motor.frame().clone(),
            motor,
            arena,
            prey,
            events: Vec::new(),
            phase: HuntPhase::Observe,
            phase_time: 0.0,
            tick: 0,
            leap: None,
            perception,
            physiology: Physiology::new(procedural_senses::profile(species), None)?,
            brain: Brain::new(procedural_senses::profile(species), Experience::default()),
            inspected_prey: false,
            last_sighting: None,
            last_class: None,
            search_point: Vec2::ZERO,
            search_direction: Vec2::ZERO,
            search_index: 0,
            lunge_direction: Vec2::ZERO,
            ground_trim: Vec2::ZERO,
            continuous: false,
            water: None,
            explore_index: 0,
            travel_time: 0.0,
            prey_age: 0.0,
            meals: 0,
            shared: None,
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
        let peers = self.shared.as_ref().map_or(&[][..], |s| s.peers.as_slice());
        self.frame = self
            .motor
            .step_lab_in(command, |a, b| {
                arena.clear(a, b, clearance) && Self::peers_clear(peers, a, b)
            })?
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

    // Level-ground ballistic plan. 0.97 m/s is an engineering ceiling
    // informed by the supplied P. regius single-individual reference, not a
    // universal species limit. Prefer a low trajectory, then 45 degrees.
    fn leap_duration(&self, distance: f64) -> Option<f64> {
        let units = &self.motor.rig().units;
        let gravity = units.mm_to_u(9806.65).ok()?;
        let limit = units
            .mm_to_u(if self.taxon.maratus() { 480.0 } else { 970.0 })
            .ok()?;
        if !distance.is_finite() || distance <= 0.0 {
            return None;
        }
        [25.0_f64, 45.0].into_iter().find_map(|degrees| {
            let angle = degrees.to_radians();
            let duration = (2.0 * distance * angle.tan() / gravity).sqrt();
            let speed = (distance / duration).hypot(0.5 * gravity * duration);
            (speed <= limit).then_some(duration)
        })
    }

    fn leap_offset(&self, l: f64, target: Evidence) -> Option<Vec2> {
        let base = self.motor.frame().body;
        let from = base.origin.xy();
        let mouth = self.motor.rig().mouth.rotate(base.yaw);
        let velocity = target.velocity.unwrap_or_default();
        let mut offset = target.position - from - mouth;
        // Estimate flight time from distance and include preparation/impulse.
        for _ in 0..2 {
            let duration = self.leap_duration(offset.len())?;
            offset = target.position + velocity * (0.100 + duration) - from - mouth;
        }
        (offset.len()
            <= if self.taxon.maratus() {
                2.0 * l
            } else {
                2.5 * l
            }
            && self.leap_duration(offset.len()).is_some()
            && self
                .arena
                .clear(from, from + offset, self.motor.rig().r_max)
            && Self::peers_clear(
                self.shared.as_ref().map_or(&[][..], |s| s.peers.as_slice()),
                from,
                from + offset,
            ))
        .then_some(offset)
    }

    fn begin_leap(&mut self, offset: Vec2) -> Result<(), String> {
        let base = self.motor.frame().clone();
        // Gravity uses the same canonical units as the feet.
        let gravity = self.motor.rig().units.mm_to_u(9806.65)?;
        let duration = self
            .leap_duration(offset.len())
            .ok_or("unreachable ballistic target")?;
        self.leap = Some(Leap {
            base,
            offset,
            duration,
            gravity,
        });
        self.events.extend(self.prey[0].attack());
        self.enter(HuntPhase::Prepare);
        Ok(())
    }

    fn start_pursuit(&mut self, cue: Evidence) {
        let class = cue.class.or_else(|| self.perception.remembered_class(0));
        self.brain
            .choose(Opportunity::Prey(class), self.needs(), cue.confidence);
        self.brain.begin();
        self.events.extend(self.prey[0].detect());
        self.enter(if self.taxon == crate::biology::Taxon::Misumena {
            HuntPhase::Stalk
        } else if self.species == Species::Phidippus {
            HuntPhase::Orient
        } else {
            HuntPhase::Pursue
        });
    }

    fn start_search(&mut self, hunter: Vec2, l: f64) {
        let Some(last) = self.last_sighting else {
            self.enter(HuntPhase::Observe);
            return;
        };
        let margin = self.motor.rig().r_max;
        let landmark = self
            .perception
            .places()
            .filter(|place| {
                place.position.dist(last.position) < 2.5 * l
                    && self
                        .arena
                        .waypoint(hunter, place.position, margin)
                        .is_some()
            })
            .min_by(|a, b| {
                a.position
                    .dist(last.position)
                    .total_cmp(&b.position.dist(last.position))
            })
            .map(|place| place.position);
        self.brain.choose(
            Opportunity::LostPrey(self.last_class, landmark.is_some()),
            self.needs(),
            last.confidence * 0.5,
        );
        self.brain.begin();
        let toward = (last.position - hunter).normalized_or_zero();
        self.search_direction =
            Vec2::new(-toward.y, toward.x) * (last.uncertainty + 0.45 * l).min(l);
        self.search_point = if self.selected() == Some(Strategy::CheckLandmark) {
            landmark.unwrap_or(hunter + (last.position - hunter) * 0.55)
        } else {
            last.position
        };
        self.search_index = 0;
        self.enter(HuntPhase::Search);
    }

    fn search(&mut self, hunter: Vec2, l: f64) -> Result<(), String> {
        let cautious = self.selected() == Some(Strategy::CheckLandmark);
        if self.phase_time >= if cautious { 1.2 } else { 2.0 } {
            self.brain.finish(false, 0.0);
            self.enter(HuntPhase::Observe);
            return Ok(());
        }
        let wide = if cautious { 0.5 } else { 1.0 };
        let offsets = [
            Vec2::ZERO,
            self.search_direction * wide,
            self.search_direction * -wide,
        ];
        let goal = self.search_point + offsets[self.search_index];
        if hunter.dist(goal) < 0.36 * l
            || self
                .arena
                .waypoint(hunter, goal, self.motor.rig().r_max)
                .is_none()
        {
            self.search_index = (self.search_index + 1) % offsets.len();
        }
        self.drive(
            self.search_point + offsets[self.search_index],
            if cautious { 0.24 } else { 0.42 },
            0.20 * l,
        )
    }

    pub(crate) fn restore_interests(&mut self, places: &[(usize, [f64; 2])]) -> Result<(), String> {
        if places.len() > 64 {
            return Err("too many habitat landmarks".into());
        }
        for &(id, [x, y]) in places {
            let point = Vec2::new(x, y);
            if !point.is_finite() || !self.arena.clear(point, point, 0.0) {
                return Err("invalid habitat landmark".into());
            }
            self.perception
                .remember_place(LandmarkKind::Interest, id, point);
        }
        Ok(())
    }

    pub(crate) fn water_memory(&self) -> Option<WaterMemory> {
        self.water
            .as_ref()
            .map(|water| water.snapshot(self.tick as f64 * self.motor.lab_tick_seconds()))
    }

    pub(crate) fn restore_water(&mut self, memory: Option<WaterMemory>) -> Result<(), String> {
        match (&mut self.water, memory) {
            (Some(water), Some(memory)) => water.restore(memory),
            (None, None) => Ok(()),
            _ => Err("water source does not match saved habitat".into()),
        }
    }

    pub(crate) fn continuous(mut self, water: bool) -> Self {
        self.continuous = true;
        self.prey.clear();
        let l = self.motor.rig().body_length_u;
        self.water = water.then(|| Water::new(Vec2::new(-1.4 * l, -1.5 * l)));
        self
    }

    /// Attach to a common arena expressed in this rig's canonical coordinates.
    /// The shared population owns free prey movement; this controller owns skills.
    pub(crate) fn in_shared_world(
        mut self,
        arena: Arena,
        origin: Vec2,
        water: Option<Vec2>,
    ) -> Result<Self, String> {
        if !arena.clear(origin, origin, self.motor.rig().r_max) {
            return Err("shared hunter spawn outside usable arena".into());
        }
        self.arena = arena;
        self.motor
            .translate_ground(origin - self.motor.frame().body.origin.xy());
        self.frame = self.motor.frame().clone();
        self.prey.clear();
        self.continuous = true;
        self.water = water.map(Water::new);
        self.shared = Some(SharedContext {
            traits: crate::cognition::Personality::default(),
            preferences: vec![0.0; self.arena.interests().len()],
            shelter: None,
            rest_goal: None,
            routine: crate::cognition::Routine::None,
            routine_since: 0.0,
            next_routine: 5.0,
            routine_cycle: 0,
            approach_bias: 0.0,
            event: None,
            visits: vec![-100.0; self.arena.interests().len()],
            goal: None,
            peers: Vec::new(),
            social_air: None,
            social_display: 0.0,
        });
        Ok(self)
    }

    pub(crate) fn shared_target(&mut self, source: Option<Prey>, event: Option<Event>) {
        if let Some(shared) = &mut self.shared {
            shared.event = event;
            if source.is_some() {
                shared.routine = crate::cognition::Routine::None;
                shared.rest_goal = None;
            }
        }
        if let Some(mut prey) = source {
            if let Some(local) = self.prey.first() {
                // Detection and attack intent are individual, never global.
                if matches!(prey.state, PreyState::Free | PreyState::Escaped)
                    && matches!(local.state, PreyState::Detected | PreyState::Attacked)
                {
                    prey.state = local.state;
                }
            } else {
                self.prey_age = 0.0;
                self.perception.forget_target(0);
            }
            self.prey.clear();
            self.prey.push(prey);
        } else if !self.prey.is_empty() {
            let phase = self.phase;
            self.clear_prey();
            if matches!(phase, HuntPhase::Rest | HuntPhase::Drink) {
                self.enter(phase);
            }
        }
    }

    pub(crate) fn shared_peers(&mut self, peers: Vec<(Vec2, Vec2, f64)>) {
        if let Some(shared) = &mut self.shared {
            shared.peers = peers;
        }
    }

    pub(crate) fn shared_corridor(&self) -> (Vec2, Vec2) {
        self.leap.as_ref().map_or_else(
            || {
                let p = self.frame.body.origin.xy();
                (p, p)
            },
            |leap| {
                (
                    leap.base.body.origin.xy(),
                    leap.base.body.origin.xy() + leap.offset,
                )
            },
        )
    }

    fn peers_clear(peers: &[(Vec2, Vec2, f64)], a: Vec2, b: Vec2) -> bool {
        peers
            .iter()
            .all(|&(p, q, radius)| Self::peer_clear(p, q, radius, a, b))
    }

    fn peer_clear(p: Vec2, q: Vec2, radius: f64, a: Vec2, b: Vec2) -> bool {
        let point = |v| Vec3::from_xy(v, 0.0);
        let gap =
            spider_core::biomechanics::segment_distance(point(a), point(b), point(p), point(q));
        // A stationary command must always be legal. Permit retreat if a
        // conservative moving corridor newly surrounds the body.
        if a.dist(b) < 1e-9 {
            return true;
        }
        let before = spider_core::geometry::point_segment_distance(a, p, q);
        let after = spider_core::geometry::point_segment_distance(b, p, q);
        gap >= radius || (before < radius && after > before + 1e-9 && gap >= before - 1e-8)
    }

    /// Social skills use the same gait, IK and leap trajectory as insect hunting.
    pub(crate) fn social_available(&self) -> bool {
        self.shared.as_ref().is_some_and(|s| s.social_air.is_some())
            || (self.leap.is_none()
                && !matches!(
                    self.phase,
                    HuntPhase::Prepare
                        | HuntPhase::Impulse
                        | HuntPhase::Flight
                        | HuntPhase::Land
                        | HuntPhase::Lunge
                ))
    }

    pub(crate) fn social_airborne(&self) -> bool {
        self.shared.as_ref().is_some_and(|s| s.social_air.is_some())
    }

    pub(crate) fn social_begin(&mut self, alarm: f64) -> Result<(), String> {
        self.brain.finish(false, 0.0);
        self.enter(HuntPhase::Observe);
        self.physiology.alarm(alarm)?;
        if let Some(s) = &mut self.shared {
            s.routine = crate::cognition::Routine::None;
            s.rest_goal = None;
            if let Some(goal) = s.goal.take() {
                s.visits[goal] = self.tick as f64 * self.motor.lab_tick_seconds();
            }
        }
        self.travel_time = 0.0;
        Ok(())
    }

    pub(crate) fn social_meal(&mut self, portion: f64) -> Result<(), String> {
        self.physiology.meal(portion)
    }

    pub(crate) fn shared_initial_pose(&mut self, yaw: f64, hunger: f64) -> Result<(), String> {
        self.motor.rotate_settled_ground(yaw);
        self.frame = self.motor.frame().clone();
        let mut needs = self.needs();
        needs.hunger = hunger;
        self.physiology.restore(needs)
    }

    /// Raise anterior legs or reach toward a real contact point. The other
    /// feet are anchored. Reject a display if IK, clearance or support fails.
    fn social_posture(&mut self, level: f64, contact: Option<Vec3>) -> bool {
        if level <= 1e-4 || !self.settled() {
            return false;
        }
        let rig = self.motor.rig();
        let base = self.frame.clone();
        let body = base.body;
        let l = rig.body_length_u;
        // If a two-leg reach conflicts with anatomy, try either leg singly.
        // All nonparticipating feet remain on their actual support points.
        for (pair, mask) in [(0, 3_u8), (0, 1), (0, 2), (1, 3), (1, 1), (1, 2)] {
            if pair == 1 && self.taxon != crate::biology::Taxon::Misumena {
                continue;
            }
            let mut pose = base.clone();
            for (leg, model) in pose.legs.iter_mut().zip(&rig.legs) {
                let bit = if model.home.y < 0.0 { 1 } else { 2 };
                if model.pair != pair || mask & bit == 0 {
                    continue;
                }
                let target = if let Some(at) = contact {
                    let side = model.home.y.signum();
                    at + Vec3::from_xy(Vec2::new(0.0, side * 0.018 * l).rotate(body.yaw), 0.0)
                } else {
                    leg.target + Vec3::new(0.0, 0.0, 0.14 * l)
                };
                leg.target = leg.target + (target - leg.target) * level;
                leg.stance = false;
            }
            let feet = pose
                .legs
                .iter()
                .filter(|p| p.stance)
                .map(|p| p.target.xy())
                .collect::<Vec<_>>();
            let hull = spider_core::geometry::convex_hull(&feet);
            let com = body.origin.xy() + rig.com.rotate(body.yaw);
            if !spider_core::geometry::point_in_convex_polygon(com, &hull, 1e-8) {
                continue;
            }
            let Ok(checked) = self.solve_posture(pose) else {
                continue;
            };
            let touched = contact.is_some_and(|at| {
                checked.legs.iter().zip(&rig.legs).any(|(leg, model)| {
                    model.pair == pair
                        && !leg.stance
                        && leg
                            .geometry
                            .as_ref()
                            .is_ok_and(|g| g.joints[7].dist(at) <= 0.035 * l)
                })
            });
            if self.taxon == crate::biology::Taxon::Misumena && contact.is_some() && !touched {
                continue;
            }
            self.frame = checked;
            return touched;
        }
        false
    }

    /// One social tick; returns (contact verified, jump launched).
    pub(crate) fn social_tick(
        &mut self,
        command: GroundCommand,
        display: bool,
        contact: Option<Vec3>,
        jump: Option<Vec2>,
        burst: bool,
    ) -> Result<(bool, bool), String> {
        let dt = self.motor.lab_tick_seconds();
        self.tick += 1;
        self.phase_time += dt;
        self.events.clear();
        let before = self.frame.body;
        let mut launched = false;
        let mut touched = false;
        let air = self.shared.as_ref().and_then(|s| s.social_air);
        if let Some(elapsed) = air {
            let leap = self.leap.as_ref().ok_or("missing social jump")?;
            let time = (elapsed + dt).min(leap.duration);
            let progress = time / leap.duration;
            let offset = leap.offset * progress;
            let height = 0.5 * leap.gravity * time * (leap.duration - time);
            let landed = progress >= 1.0;
            // The rigid translated base is a conservative fallback if folding
            // the legs is not feasible in this particular launch posture.
            if self
                .leap_pose(offset, height, 0.0, (!landed).then_some(progress))
                .is_err()
            {
                let mut frame = self
                    .leap
                    .as_ref()
                    .ok_or("missing social jump base")?
                    .base
                    .clone();
                let delta = Vec3::from_xy(offset, height);
                frame.body.origin = frame.body.origin + delta;
                for leg in &mut frame.legs {
                    leg.target = leg.target + delta;
                    leg.stance = landed;
                    if let Ok(g) = &mut leg.geometry {
                        g.joints = g.joints.map(|p| p + delta);
                    }
                }
                self.frame = frame;
            }
            if landed {
                self.motor.translate_ground(offset);
                self.frame = self.motor.frame().clone();
                self.leap = None;
                self.shared
                    .as_mut()
                    .ok_or("missing social context")?
                    .social_air = None;
                self.enter(HuntPhase::Recover);
            } else {
                self.shared
                    .as_mut()
                    .ok_or("missing social context")?
                    .social_air = Some(time);
            }
        } else {
            let may_jump = jump.filter(|offset| {
                self.species == Species::Phidippus
                    && self.settled()
                    && offset.len() >= 0.35 * self.motor.rig().body_length_u
                    && offset.len() <= 2.5 * self.motor.rig().body_length_u
                    && self.leap_duration(offset.len()).is_some()
                    && self.arena.clear(
                        before.origin.xy(),
                        before.origin.xy() + *offset,
                        self.motor.rig().r_max,
                    )
                    && Self::peers_clear(
                        self.shared.as_ref().map_or(&[][..], |s| s.peers.as_slice()),
                        before.origin.xy(),
                        before.origin.xy() + *offset,
                    )
            });
            if let Some(offset) = may_jump {
                self.leap = Some(Leap {
                    base: self.motor.frame().clone(),
                    offset,
                    duration: self
                        .leap_duration(offset.len())
                        .ok_or("invalid social jump")?,
                    gravity: self.motor.rig().units.mm_to_u(9806.65)?,
                });
                self.shared
                    .as_mut()
                    .ok_or("missing social context")?
                    .social_air = Some(0.0);
                self.enter(HuntPhase::Flight);
                launched = true;
            } else {
                if burst {
                    let clearance = self.motor.rig().r_max;
                    let arena = &self.arena;
                    let peers = self.shared.as_ref().map_or(&[][..], |s| s.peers.as_slice());
                    self.frame = self
                        .motor
                        .step_skill_in(command, LUNGE_ACCELERATION, |a, b| {
                            arena.clear(a, b, clearance) && Self::peers_clear(peers, a, b)
                        })?
                        .clone();
                } else {
                    self.ground(command)?;
                }
                self.enter(HuntPhase::Observe);
                let level = {
                    let s = self.shared.as_mut().ok_or("missing social context")?;
                    let target = if display || contact.is_some() {
                        1.0
                    } else {
                        0.0
                    };
                    s.social_display += (target - s.social_display) * (1.0 - (-dt / 0.055).exp());
                    s.social_display
                };
                if display || contact.is_some() || level > 0.01 {
                    touched = self.social_posture(level, contact);
                }
            }
        }
        let effort = procedural_needs::effort(&self.motor, before, self.frame.body).max(
            if launched || air.is_some() {
                0.5
            } else if contact.is_some() || display {
                0.12
            } else {
                0.0
            },
        );
        self.physiology
            .advance(dt * SHARED_METABOLISM, effort, false)?;
        self.frame.tick = self.tick;
        Ok((touched, launched))
    }

    #[cfg(test)]
    pub(crate) fn social_test_shift(&mut self, offset: Vec2) {
        self.motor.translate_ground(offset);
        self.frame = self.motor.frame().clone();
    }

    pub(crate) fn shared_water(&mut self, ready_at: f64) {
        if let Some(water) = &mut self.water {
            water.synchronize(ready_at);
        }
    }

    pub(crate) fn shared_water_ready(&self) -> Option<f64> {
        self.water.as_ref().map(Water::ready_at)
    }

    fn metabolic_dt(&self, dt: f64) -> f64 {
        if self.shared.is_some() {
            dt * SHARED_METABOLISM
        } else {
            dt
        }
    }

    fn food_value(&self, prey: &Prey) -> f64 {
        if self.shared.is_none() {
            return 1.0;
        }
        // A fraction of an adult meal; explicit engineering hypothesis.
        let ratio = prey.radius() / (0.09 * self.motor.rig().body_length_u);
        let quality = match prey.kind {
            Kind::Ant => 0.72,
            Kind::Fly => 0.95,
            Kind::Cricket => 1.0,
            Kind::Caterpillar => 0.83,
        };
        (quality * ratio.powi(2)).clamp(0.12, 1.0)
    }

    pub(crate) fn hunt_motivation(&self, cue: Evidence) -> bool {
        if self.taxon.maratus()
            && matches!(cue.class, Some(PreyClass::Cricket | PreyClass::Caterpillar))
        {
            return false;
        }
        let n = self.needs();
        let hunt = n.hunger * (0.5 + 0.5 * cue.confidence) * (0.5 + 0.5 * n.energy) - 0.35 * n.fear;
        let rest = 0.65 * n.fatigue + 0.35 * (1.0 - n.energy);
        self.physiology.wants_food()
            && self.physiology.can_strike()
            && (self.shared.is_none() || (hunt > rest && n.hydration > 0.30))
    }

    pub(crate) fn admit_prey(&mut self, kind: Kind, lane: usize) {
        if !self.prey.is_empty() {
            return;
        }
        let l = self.motor.rig().body_length_u;
        let (point, direction) = match lane % 3 {
            0 => (Vec2::new(2.3, 0.65), Vec2::new(1.0, 0.12)),
            1 => (Vec2::new(4.2, -0.8), Vec2::new(-1.0, 0.35)),
            _ => (Vec2::new(0.8, 2.8), Vec2::new(0.8, -0.6)),
        };
        self.prey.push(Prey::new(kind, point * l, direction, l));
        self.prey_age = 0.0;
    }

    pub(crate) fn meals(&self) -> u64 {
        self.meals
    }

    fn clear_prey(&mut self) {
        self.brain.finish(false, 0.0);
        self.prey.clear();
        self.perception.forget_target(0);
        self.last_sighting = None;
        self.last_class = None;
        self.inspected_prey = false;
        self.enter(HuntPhase::Observe);
    }

    fn idle_in_habitat(&mut self, now: f64, dt: f64, hunter: Vec2, l: f64) -> Result<(), String> {
        if self.shared.is_some() {
            return self.idle_shared(now, dt, hunter, l);
        }
        let before = self.frame.body;
        let drinking = self
            .water
            .as_ref()
            .filter(|water| self.needs().hydration < 0.51 && water.available(now))
            .map(|water| water.point);
        if self.physiology.needs_rest()
            || self.phase == HuntPhase::Rest && !self.physiology.rested()
        {
            self.phase = HuntPhase::Rest;
            self.ground(GroundCommand::default())?;
        } else if let Some(point) = drinking {
            self.phase = HuntPhase::Drink;
            self.drive(point, 0.53, 0.10 * l)?;
            if hunter.dist(point) < 0.23 * l {
                let portion = self.water.as_mut().expect("active water source").take(now);
                self.physiology.drink(portion)?;
                self.enter(HuntPhase::Observe);
            }
        } else if self.physiology.wants_food() && self.needs().curiosity > 0.35 {
            const ROUTE: [Vec2; 4] = [
                Vec2::new(0.2, 0.0),
                Vec2::new(2.8, 0.55),
                Vec2::new(4.4, 1.7),
                Vec2::new(0.0, 1.45),
            ];
            let point = ROUTE[self.explore_index] * l;
            self.phase = HuntPhase::Explore;
            self.travel_time += dt;
            if hunter.dist(point) < 0.45 * l || self.travel_time > 5.0 {
                self.explore_index = (self.explore_index + 1) % ROUTE.len();
                self.travel_time = 0.0;
                if hunter.dist(point) < 0.45 * l {
                    self.perception.remember_place(
                        LandmarkKind::Interest,
                        self.explore_index + 100,
                        point,
                    );
                }
            }
            let destination = ROUTE[self.explore_index] * l;
            let forward = Vec2::from_angle(before.yaw);
            let facing = forward.dot((destination - hunter).normalized_or_zero()) >= 0.96;
            self.drive(destination, if facing { 0.20 } else { 0.0 }, 0.25 * l)?;
        } else {
            self.phase = HuntPhase::Observe;
            self.ground(GroundCommand::default())?;
        }
        let effort = procedural_needs::effort(&self.motor, before, self.frame.body);
        self.physiology.advance(
            dt,
            effort,
            matches!(self.phase, HuntPhase::Rest | HuntPhase::Observe),
        )?;
        self.frame.tick = self.tick;
        Ok(())
    }

    /// The world owns spatial evidence. The skill controller only receives
    /// preferences for known waypoints, not the true position of unseen prey.
    pub(crate) fn shared_cognition(
        &mut self,
        traits: crate::cognition::Personality,
        scores: Vec<f64>,
        shelter: Option<Vec2>,
        approach_bias: f64,
    ) {
        if let Some(s) = &mut self.shared {
            s.traits = traits;
            if s.preferences.len() == scores.len() {
                // Abandon a newly dangerous destination, without resetting
                // already-running motor or attack skills.
                if s.goal
                    .is_some_and(|id| scores[id] < -0.60 && scores[id] < s.preferences[id] - 0.15)
                {
                    s.goal = None;
                    self.travel_time = 0.0;
                }
                s.preferences = scores;
            }
            s.shelter = shelter;
            s.approach_bias = approach_bias;
        }
    }

    pub fn routine(&self) -> crate::cognition::Routine {
        self.shared
            .as_ref()
            .map_or(crate::cognition::Routine::None, |s| s.routine)
    }
    pub(crate) fn shared_digest(&self) -> String {
        format!("{:?}", self.shared)
    }
    fn approach_bias(&self) -> f64 {
        self.shared.as_ref().map_or(0.0, |s| s.approach_bias)
    }

    /// A small, reversible single-leg cleaning gesture with seven anchors.
    /// The scientific rig, body clearance and support checks remain active.
    // Move only the selected feet. The locomotor anchors remain authoritative;
    // the other feet cannot slide during a stationary gesture. Rate-limit from
    // the last accepted pose so a smaller feasible amplitude cannot pop a foot.
    fn gesture_pose(
        &mut self,
        previous: &Frame3D,
        offsets: [Vec3; 8],
        max_lifted: usize,
        speed_bl: f64,
    ) {
        if !self.settled() {
            return;
        }
        let base = self.frame.clone();
        let rig = self.motor.rig();
        let l = rig.body_length_u;
        let carry = previous.legs.len() == 8
            && previous.legs.iter().filter(|leg| !leg.stance).count() <= max_lifted
            && previous.body.origin.dist(base.body.origin) < 0.025 * l
            && (previous.body.yaw - base.body.yaw).abs() < 0.035;
        let step = speed_bl * l * self.motor.lab_tick_seconds();
        for gain in [1.0, 0.75, 0.5, 0.25, 0.0] {
            let mut pose = base.clone();
            // Finish returning an old grooming foot before lifting the next.
            let returning = max_lifted == 1
                && carry
                && previous
                    .legs
                    .iter()
                    .zip(&offsets)
                    .any(|(leg, offset)| !leg.stance && offset.len() < 1e-8);
            for (i, (leg, offset)) in pose.legs.iter_mut().zip(&offsets).enumerate() {
                let anchor = leg.target;
                let from = if carry && !previous.legs[i].stance {
                    previous.legs[i].target
                } else {
                    anchor
                };
                let wanted = if returning {
                    anchor
                } else {
                    anchor + *offset * gain
                };
                let delta = wanted - from;
                leg.target = if delta.len() <= step {
                    wanted
                } else {
                    from + delta * (step / delta.len())
                };
                leg.stance = leg.target.dist(anchor) < 1e-7;
                if leg.stance {
                    leg.target = anchor;
                }
            }
            let lifted = pose.legs.iter().filter(|leg| !leg.stance).count();
            if lifted > max_lifted {
                continue;
            }
            if lifted == 0 {
                return;
            }
            let feet = pose
                .legs
                .iter()
                .filter(|leg| leg.stance)
                .map(|leg| leg.target.xy())
                .collect::<Vec<_>>();
            let hull = spider_core::geometry::convex_hull(&feet);
            let com = base.body.origin.xy() + rig.com.rotate(base.body.yaw);
            if !spider_core::geometry::point_in_convex_polygon(com, &hull, 1e-8) {
                continue;
            }
            if let Ok(mut checked) = self.solve_posture(pose) {
                // The same dynamic reach reserve used by the gait motor.
                if checked.min_reach_margin.is_none_or(|m| m < 2.0) {
                    continue;
                }
                checked.max_foot_speed = checked
                    .legs
                    .iter()
                    .zip(&previous.legs)
                    .map(|(a, b)| a.target.dist(b.target) / self.motor.lab_tick_seconds())
                    .fold(0.0, f64::max);
                self.frame = checked;
                return;
            }
        }
        // Never present a geometrically invalid pose. The motor's checked
        // anchor frame remains the fallback if no continuation is admissible.
    }

    fn groom_pose_refined(&mut self, elapsed: f64, length: f64, previous: &Frame3D) {
        let rig = self.motor.rig();
        let body = self.frame.body;
        let side = if elapsed < 1.40 { -1.0 } else { 1.0 };
        let t = (elapsed.rem_euclid(1.40) / 1.40).clamp(0.0, 1.0);
        // Reach, manipulate near the mouth, then return to the same anchor.
        let envelope = smooth(t / 0.24) * smooth((1.0 - t) / 0.24);
        let scrub = (PI * 2.0 * 3.0 * ((t - 0.24) / 0.52).clamp(0.0, 1.0)).sin();
        let mut offsets = [Vec3::ZERO; 8];
        for (i, model) in rig.legs.iter().enumerate() {
            if model.pair != 0 || model.home.y.signum() != side {
                continue;
            }
            let anchor = self.frame.legs[i].target;
            let toward =
                (body.origin.xy() + rig.mouth.rotate(body.yaw) - anchor.xy()).normalized_or_zero();
            let motion = toward * (length * envelope * (0.145 + 0.025 * scrub));
            offsets[i] = Vec3::from_xy(motion, length * envelope * (0.175 + 0.020 * scrub));
        }
        self.gesture_pose(previous, offsets, 1, 1.8);
    }

    fn groom_pose(&mut self, elapsed: f64, length: f64) {
        if !self.settled() {
            return;
        }
        let rig = self.motor.rig();
        let base = self.frame.clone();
        let body = base.body;
        let side = if elapsed < 0.75 { -1.0 } else { 1.0 };
        let t = (elapsed.rem_euclid(0.75) / 0.75).clamp(0.0, 1.0);
        let lift = (PI * t).sin().powi(2);
        if lift < 1e-5 {
            return;
        }
        for amplitude in [1.0, 0.5, 0.25] {
            let mut pose = base.clone();
            if let Some((leg, _)) = pose
                .legs
                .iter_mut()
                .zip(&rig.legs)
                .find(|(_, m)| m.pair == 0 && m.home.y.signum() == side)
            {
                let toward = (body.origin.xy() + rig.mouth.rotate(body.yaw) - leg.target.xy())
                    .normalized_or_zero();
                leg.target = leg.target
                    + Vec3::from_xy(
                        toward * (length * 0.075 * lift * amplitude),
                        length * 0.12 * lift * amplitude,
                    );
                leg.stance = false;
            } else {
                return;
            }
            let feet = pose
                .legs
                .iter()
                .filter(|leg| leg.stance)
                .map(|leg| leg.target.xy())
                .collect::<Vec<_>>();
            let hull = spider_core::geometry::convex_hull(&feet);
            if !spider_core::geometry::point_in_convex_polygon(
                body.origin.xy() + rig.com.rotate(body.yaw),
                &hull,
                1e-8,
            ) {
                continue;
            }
            if let Ok(checked) = self.solve_posture(pose) {
                self.frame = checked;
                return;
            }
        }
    }

    /// Low-priority routine. Threats, thirst, exhaustion and real prey
    /// take precedence; no food/health bonus is assigned to a gesture.
    fn maintenance_refined(&mut self, now: f64, hunter: Vec2, l: f64) -> Result<bool, String> {
        use crate::cognition::Routine;
        let n = self.needs();
        let s = self.shared.as_mut().ok_or("missing shared routine")?;
        if n.hunger > 0.81 || n.fear > 0.38 || n.hydration < 0.40 || !self.prey.is_empty() {
            s.routine = Routine::None;
            return Ok(false);
        }
        if s.routine == Routine::None && now >= s.next_routine {
            s.routine = if s.routine_cycle.is_multiple_of(3) {
                Routine::Inspect
            } else {
                Routine::Groom
            };
            s.routine_cycle += 1;
            s.routine_since = now;
            s.next_routine = now + 9.0 + 9.0 * (1.0 - s.traits.activity);
        }
        let mode = s.routine;
        let age = now - s.routine_since;
        if matches!(mode, Routine::Shelter | Routine::None) {
            return Ok(false);
        }
        let previous = self.frame.clone();
        self.phase = HuntPhase::Observe;
        let sign = if (hunter.x / l).sin() > 0.0 {
            1.0
        } else {
            -1.0
        };
        let yaw_rate = if mode == Routine::Inspect {
            // Survey, pause, then look back. Smooth acceleration envelopes
            // stop small scans from becoming a constant mechanical pivot.
            if (0.15..0.70).contains(&age) {
                0.85 * sign * (PI * (age - 0.15) / 0.55).sin()
            } else if (0.92..1.65).contains(&age) {
                -0.95 * sign * (PI * (age - 0.92) / 0.73).sin()
            } else {
                0.0
            }
        } else {
            0.0
        };
        self.ground(GroundCommand {
            velocity: Vec2::ZERO,
            yaw_rate,
        })?;
        if mode == Routine::Groom {
            // Preparation does not eat the active gesture clock while a
            // previous locomotor swing is still returning to the ground.
            if age >= 0.65 && !self.settled() {
                self.shared
                    .as_mut()
                    .ok_or("missing shared routine")?
                    .routine_since = now - 0.65;
            } else if age >= 0.65 {
                if age < 3.45 {
                    self.groom_pose_refined(age - 0.65, l, &previous);
                } else {
                    self.gesture_pose(&previous, [Vec3::ZERO; 8], 1, 1.8);
                }
            }
        }
        let finished = (mode == Routine::Groom && age >= 3.65
            || mode == Routine::Inspect && age >= 1.95)
            && self.frame.legs.iter().all(|leg| leg.stance)
            && self.settled();
        if finished {
            self.shared
                .as_mut()
                .ok_or("missing shared routine")?
                .routine = Routine::None;
        }
        Ok(true)
    }

    fn maintenance(&mut self, now: f64, hunter: Vec2, l: f64) -> Result<bool, String> {
        if self.refined_gestures {
            return self.maintenance_refined(now, hunter, l);
        }
        use crate::cognition::Routine;
        let n = self.needs();
        let s = self.shared.as_mut().ok_or("missing shared routine")?;
        if n.hunger > 0.81 || n.fear > 0.38 || n.hydration < 0.40 || !self.prey.is_empty() {
            s.routine = Routine::None;
            return Ok(false);
        }
        if s.routine == Routine::None && now >= s.next_routine {
            s.routine = if s.routine_cycle.is_multiple_of(3) {
                Routine::Inspect
            } else {
                Routine::Groom
            };
            s.routine_cycle += 1;
            s.routine_since = now;
            s.next_routine = now + 9.0 + 9.0 * (1.0 - s.traits.activity);
        }
        let mode = s.routine;
        let age = now - s.routine_since;
        if mode == Routine::Shelter {
            return Ok(false);
        }
        if (mode == Routine::Groom && age >= 2.15) || (mode == Routine::Inspect && age >= 0.85) {
            s.routine = Routine::None;
            return Ok(false);
        }
        if mode == Routine::None {
            return Ok(false);
        }
        self.phase = HuntPhase::Observe;
        let yaw_rate = if mode == Routine::Inspect {
            0.70 * if (hunter.x / l).sin() > 0.0 {
                1.0
            } else {
                -1.0
            }
        } else {
            0.0
        };
        self.ground(GroundCommand {
            velocity: Vec2::ZERO,
            yaw_rate,
        })?;
        if mode == Routine::Groom && (0.50..2.0).contains(&age) {
            self.groom_pose(age - 0.50, l);
        }
        Ok(true)
    }

    fn idle_shared(&mut self, now: f64, dt: f64, hunter: Vec2, l: f64) -> Result<(), String> {
        let before = self.frame.body;
        let n = self.needs();
        let drinking = self
            .water
            .as_ref()
            .filter(|w| n.hydration < 0.55 && w.available(now))
            .map(|w| w.point);
        use crate::cognition::Routine;
        let traits = self.shared.as_ref().ok_or("missing shared context")?.traits;
        let rest = 0.65 * n.fatigue + 0.35 * (1.0 - n.energy);
        let explore = (0.30 * n.curiosity + 0.50 * n.hunger + 0.12 * n.energy)
            * (1.0 - 0.6 * n.fear)
            * (0.90 + 0.20 * traits.curiosity + 0.16 * (traits.activity - 0.5));
        if self.physiology.needs_rest()
            || (self.phase == HuntPhase::Rest && !self.physiology.rested())
        {
            let s = self.shared.as_mut().expect("shared context");
            s.routine = Routine::None;
            s.rest_goal = None;
            self.phase = HuntPhase::Rest;
            self.ground(GroundCommand::default())?;
        } else if let Some(point) = drinking {
            let s = self.shared.as_mut().expect("shared context");
            s.routine = Routine::None;
            s.rest_goal = None;
            self.phase = HuntPhase::Drink;
            self.drive(point, 0.48, 0.10 * l)?;
            if self.frame.body.origin.xy().dist(point) < 0.23 * l {
                let portion = self.water.as_mut().ok_or("missing shared water")?.take(now);
                self.physiology.drink(portion)?;
                self.enter(HuntPhase::Observe);
            }
        } else if let Some(point) = self
            .shared
            .as_ref()
            .and_then(|s| s.rest_goal.or(s.shelter))
            .filter(|p| {
                n.fatigue > 0.43
                    && n.hunger < 0.72
                    && n.fear < 0.45
                    && self
                        .arena
                        .waypoint(hunter, *p, self.motor.rig().r_max)
                        .is_some()
            })
        {
            let s = self.shared.as_mut().expect("shared context");
            s.routine = Routine::Shelter;
            s.rest_goal = Some(point);
            self.phase = HuntPhase::Explore;
            if hunter.dist(point) < 0.45 * l {
                self.phase = HuntPhase::Rest;
                self.ground(GroundCommand::default())?;
            } else {
                self.drive(point, 0.18, 0.30 * l)?;
            }
        } else if self.maintenance(now, hunter, l)? {
            // The routine already executed one checked motor tick.
        } else if self.taxon == crate::biology::Taxon::Misumena && n.hunger > 0.30 {
            self.ambush_idle(now, dt, hunter, l)?;
        } else if explore > rest.max(0.22) {
            let shared = self.shared.as_mut().ok_or("missing shared exploration")?;
            shared.routine = Routine::None;
            shared.rest_goal = None;
            if let Some(id) = shared.goal {
                let goal = self.arena.interests()[id];
                if hunter.dist(goal) < 0.38 * l
                    || self.travel_time > if self.taxon.maratus() { 24.0 } else { 9.0 }
                {
                    shared.visits[id] = now;
                    if hunter.dist(goal) < 0.38 * l {
                        self.perception
                            .remember_place(LandmarkKind::Interest, id, goal);
                    }
                    shared.goal = None;
                    self.travel_time = 0.0;
                }
            }
            if shared.goal.is_none() {
                let margin = self.motor.rig().r_max;
                shared.goal = self
                    .arena
                    .interests()
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        hunter.dist(**p) > 0.5 * l
                            && self.arena.waypoint(hunter, **p, margin).is_some()
                    })
                    .max_by(|(a, pa), (b, pb)| {
                        let score = |id: usize, p: Vec2| {
                            ((now - shared.visits[id]) / 25.0).min(2.0) - 0.10 * hunter.dist(p) / l
                                + shared.preferences[id]
                        };
                        score(*a, **pa).total_cmp(&score(*b, **pb))
                    })
                    .map(|(id, _)| id);
                self.travel_time = 0.0;
            }
            if let Some(id) = shared.goal {
                let goal = self.arena.interests()[id];
                self.phase = HuntPhase::Explore;
                self.travel_time += dt;
                let waypoint = self
                    .arena
                    .waypoint(hunter, goal, self.motor.rig().r_max)
                    .unwrap_or(goal);
                let facing = Vec2::from_angle(before.yaw)
                    .dot((waypoint - hunter).normalized_or_zero())
                    > 0.90;
                self.drive(goal, if facing { 0.24 } else { 0.0 }, 0.25 * l)?;
            } else {
                self.phase = HuntPhase::Observe;
                self.ground(GroundCommand::default())?;
            }
        } else {
            let s = self.shared.as_mut().expect("shared context");
            s.routine = Routine::None;
            s.rest_goal = None;
            self.phase = HuntPhase::Observe;
            self.ground(GroundCommand::default())?;
        }
        let effort = procedural_needs::effort(&self.motor, before, self.frame.body).max(
            if self.routine() == Routine::Groom {
                0.08
            } else {
                0.0
            },
        );
        self.physiology.advance(
            dt * SHARED_METABOLISM,
            effort,
            matches!(self.phase, HuntPhase::Rest | HuntPhase::Observe),
        )?;
        self.frame.tick = self.tick;
        Ok(())
    }

    pub fn step(&mut self) -> Result<(), String> {
        if self.phase == HuntPhase::Done && !self.continuous {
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
            let event = if let Some(shared) = &mut self.shared {
                shared.event.take()
            } else {
                prey.advance(dt, hunter, |a, b| self.arena.clear(a, b, margin))
            };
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
        if self.continuous {
            // Abort oversized prey on remembered detailed evidence, before
            // launch, not by looking at an unseen prey's actual size.
            if self.taxon.maratus()
                && matches!(
                    self.phase,
                    HuntPhase::Observe
                        | HuntPhase::Explore
                        | HuntPhase::Orient
                        | HuntPhase::Approach
                        | HuntPhase::Search
                )
                && matches!(
                    self.perception.remembered_class(0),
                    Some(PreyClass::Cricket | PreyClass::Caterpillar)
                )
            {
                self.clear_prey();
            }
            if let Some(water) = &mut self.water {
                if hunter.dist(water.point) < 3.0 * l && self.arena.clear(hunter, water.point, 0.0)
                {
                    water.observe();
                    self.perception
                        .remember_place(LandmarkKind::Interest, 200, water.point);
                }
            }
            self.prey_age += dt;
            if self.phase == HuntPhase::Done
                || !self.prey.is_empty()
                    && self.prey_age > 13.0
                    && matches!(
                        self.phase,
                        HuntPhase::Observe
                            | HuntPhase::Explore
                            | HuntPhase::Drink
                            | HuntPhase::Rest
                            | HuntPhase::Orient
                            | HuntPhase::Approach
                            | HuntPhase::Pursue
                            | HuntPhase::Intercept
                            | HuntPhase::Stalk
                            | HuntPhase::Search
                    )
            {
                self.clear_prey();
            }
            let at_liberty = matches!(
                self.phase,
                HuntPhase::Observe | HuntPhase::Explore | HuntPhase::Drink | HuntPhase::Rest
            );
            if self.prey.is_empty()
                || at_liberty
                    && (self
                        .perception
                        .live(0)
                        .is_none_or(|cue| !self.hunt_motivation(cue))
                        || (self.shared.is_some()
                            && self.phase == HuntPhase::Rest
                            && !self.physiology.rested())
                        || self.needs().hydration < 0.46
                            && self
                                .water
                                .as_ref()
                                .is_some_and(|w| w.available(self.tick as f64 * dt)))
            {
                return self.idle_in_habitat(self.tick as f64 * dt, dt, hunter, l);
            }
            if matches!(self.phase, HuntPhase::Explore | HuntPhase::Drink) {
                self.enter(HuntPhase::Observe);
            }
        }
        let halted = GroundCommand::default();
        let live = self.perception.live(0);
        if self.taxon.maratus()
            && matches!(self.phase, HuntPhase::Orient | HuntPhase::Approach)
            && live.is_some_and(|e| {
                matches!(e.class, Some(PreyClass::Cricket | PreyClass::Caterpillar))
            })
        {
            self.brain.finish(false, 0.0);
            self.prey_age = 14.0;
            self.enter(HuntPhase::Observe);
            return self.idle_in_habitat(self.tick as f64 * dt, dt, hunter, l);
        }
        if let Some(estimate) = live {
            self.last_sighting = Some(estimate);
            if let Some(class) = estimate.class {
                self.last_class = Some(class);
                if matches!(
                    self.phase,
                    HuntPhase::Orient
                        | HuntPhase::Approach
                        | HuntPhase::Pursue
                        | HuntPhase::Intercept
                        | HuntPhase::Stalk
                ) {
                    self.brain
                        .resolve_prey_class(class, self.needs(), estimate.confidence);
                }
            }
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
            if self.species == Species::Trochosa && !self.physiology.needs_rest() {
                self.start_search(hunter, l);
            } else {
                self.enter(HuntPhase::Observe);
            }
        }
        let reach = if self.taxon == crate::biology::Taxon::Misumena {
            0.49 * l
        } else {
            0.32 * l
        };
        if self.physiology.needs_rest()
            && matches!(
                self.phase,
                HuntPhase::Observe
                    | HuntPhase::Search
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
                if let Some(live) = live.filter(|cue| {
                    self.hunt_motivation(*cue)
                        && self.phase_time >= self.physiology.observation_seconds()
                }) {
                    self.start_pursuit(live);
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
                let (trigger, stand_off, precision) =
                    if self.selected() == Some(Strategy::CloseLeap) {
                        (1.64, 1.35, 0.18)
                    } else {
                        (1.95, 1.65, 0.25)
                    };
                let bias = self.approach_bias();
                let trigger = trigger - bias;
                let stand_off = stand_off - bias;
                let offset = live
                    .filter(|estimate| {
                        let moving_away = (estimate
                            .velocity
                            .unwrap_or_default()
                            .dot((estimate.position - hunter).normalized_or_zero())
                            * 0.135
                            / l)
                            .clamp(0.0, 0.12);
                        self.physiology.can_strike()
                            && distance < (trigger - moving_away) * l
                            && estimate.uncertainty <= precision * l
                            && estimate.height.is_some_and(|z| z < 0.08 * l)
                    })
                    .and_then(|estimate| self.leap_offset(l, estimate));
                let obstructed = !self.arena.clear(hunter, observed, self.motor.rig().r_max);
                self.drive(
                    observed,
                    if offset.is_some() { 0.0 } else { 0.32 },
                    if obstructed { 0.55 } else { stand_off } * l,
                )?;
                if self.settled() {
                    if let Some(offset) = offset {
                        self.begin_leap(offset)?;
                    }
                }
            }
            HuntPhase::Search => {
                if let Some(cue) = live {
                    self.ground(halted)?;
                    self.brain.finish(true, 0.70);
                    self.start_pursuit(cue);
                } else {
                    self.search(hunter, l)?;
                }
            }
            HuntPhase::Pursue => {
                let throttle = if self.selected() == Some(Strategy::CloseLunge) {
                    0.44
                } else {
                    0.52
                };
                self.drive(observed, throttle, 0.78 * l)?;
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
            HuntPhase::Stalk if self.taxon == crate::biology::Taxon::Misumena => {
                self.drive(observed, 0.0, 0.0)?;
                let facing = Vec2::from_angle(self.frame.body.yaw)
                    .dot((observed - hunter).normalized_or_zero())
                    > 0.55;
                if distance > 1.6 * l || self.phase_time > 3.0 {
                    self.brain.finish(false, 0.0);
                    self.prey_age = 14.0;
                    self.enter(HuntPhase::Observe);
                } else if facing
                    && self.settled()
                    && self.physiology.can_strike()
                    && live.is_some_and(|e| e.height.is_some_and(|z| z < 0.18 * l))
                    && distance < 1.00 * l
                {
                    self.events.extend(self.prey[0].attack());
                    self.enter(HuntPhase::Lunge);
                }
            }
            HuntPhase::Stalk => {
                let (lead, stand_off, trigger) = if self.selected() == Some(Strategy::CloseLunge) {
                    (0.025, 0.77, 1.05)
                } else {
                    (0.07, 0.96, 1.24)
                };
                let bias = self.approach_bias();
                let predicted = observed + velocity * lead;
                self.drive(predicted, 0.13, (stand_off - bias) * l)?;
                let trigger = trigger - bias;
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
                if !self.taxon.maratus() || self.prey[0].radius() <= 0.24 * l {
                    self.events.extend(self.prey[0].contact(grasp, reach));
                }
            }
            HuntPhase::Lunge if self.taxon == crate::biology::Taxon::Misumena => {
                self.ground(halted)?;
                let prey = &self.prey[0];
                let point = prey.position;
                let dir = (point.xy() - self.frame.body.origin.xy()).normalized_or_zero();
                let front = Vec2::from_angle(self.frame.body.yaw);
                // Only close, forward physical contact may use true prey pose.
                if front.dot(dir) > 0.38
                    && point.xy().dist(self.frame.body.origin.xy()) < 1.2 * l
                    && point.z < 0.25 * l
                {
                    let at =
                        Vec3::from_xy(point.xy() - dir * prey.radius() * 0.6, point.z + 0.025 * l);
                    let level = (self.phase_time / 0.065).clamp(0.0, 1.0);
                    if self.social_posture(level, Some(at)) {
                        self.events.extend(self.prey[0].contact(at, 0.035 * l));
                    }
                }
                if self.prey[0].state == PreyState::Held || self.phase_time > 0.27 {
                    self.enter(HuntPhase::Recover);
                }
            }
            HuntPhase::Lunge => {
                let arena = &self.arena;
                let clearance = self.motor.rig().r_max;
                let peers = self.shared.as_ref().map_or(&[][..], |s| s.peers.as_slice());
                let burst = GroundCommand {
                    velocity: self.lunge_direction * (self.motor.profile().max_speed * 0.90),
                    yaw_rate: 0.0,
                };
                self.frame = self
                    .motor
                    .step_skill_in(burst, LUNGE_ACCELERATION, |a, b| {
                        arena.clear(a, b, clearance) && Self::peers_clear(peers, a, b)
                    })?
                    .clone();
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
                            self.brain.finish(false, 0.0);
                            if self.species == Species::Trochosa
                                && live.is_none()
                                && !self.physiology.needs_rest()
                            {
                                self.start_search(hunter, l);
                            } else {
                                self.enter(HuntPhase::Observe);
                            }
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
            HuntPhase::Done | HuntPhase::Explore | HuntPhase::Drink => {}
        }
        let grasp = self.grasp();
        let food_value = self.food_value(&self.prey[0]);
        let feeding_seconds = if self.shared.is_some() {
            1.0 + 3.0 * food_value
        } else {
            0.6
        };
        self.events.extend(self.prey[0].handle_for(
            dt,
            grasp,
            reach * 1.5,
            self.phase == HuntPhase::Feed,
            feeding_seconds,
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
        let metabolic_dt = self.metabolic_dt(dt);
        self.physiology
            .advance(metabolic_dt, measured.max(skill_load), rest)?;
        self.physiology
            .meal((self.prey[0].nutrition - food_before) * food_value)?;
        if self.events.contains(&Event::Escaped) {
            self.physiology.alarm(0.27)?;
        }
        self.brain.advance(dt, measured.max(skill_load));
        if self.prey[0].state == PreyState::Consumed {
            if self
                .brain
                .finish(true, self.prey[0].nutrition * food_value)
                .is_some()
            {
                self.meals += 1;
            }
        } else if self.phase != HuntPhase::Search && self.events.contains(&Event::Escaped) {
            self.brain.finish(false, 0.0);
        }
        self.present_ground_pose(l);
        self.frame.tick = self.tick;
        Ok(())
    }
}

impl Hunt {
    // Immutable presentation policy derived from the habitat configuration.
    // Preserve the I4 deterministic replay for old two-species habitats.
    pub(crate) fn with_refined_gestures(mut self, enabled: bool) -> Self {
        self.refined_gestures = enabled;
        self
    }

    pub fn taxon(&self) -> crate::biology::Taxon {
        self.taxon
    }

    // Flower positions are the last four exploration landmarks in an I6
    // habitat. Travel is lateral-capable, but waiting is real stationary time.
    fn ambush_idle(&mut self, now: f64, dt: f64, hunter: Vec2, l: f64) -> Result<(), String> {
        let count = self.arena.interests().len();
        let start = count.saturating_sub(4);
        let hunger = self.needs().hunger;
        let s = self.shared.as_mut().ok_or("missing ambush context")?;
        s.routine = crate::cognition::Routine::None;
        s.rest_goal = None;
        if let Some(id) = s.goal {
            // Travel and stationary waiting have different budgets. The
            // arrival timestamp uses the existing persistent landmark clock.
            let expired = id < count
                && hunter.dist(self.arena.interests()[id]) < 0.38 * l
                && self.travel_time == 0.0
                && now - s.visits[id] > if hunger > 0.80 { 24.0 } else { 42.0 };
            if id < start || id >= count || self.travel_time > 65.0 || expired {
                if id < count {
                    s.visits[id] = now;
                }
                s.goal = None;
                self.travel_time = 0.0;
            }
        }
        if s.goal.is_none() {
            let margin = self.motor.rig().r_max;
            s.goal = (start..count)
                .filter(|&i| {
                    self.arena
                        .waypoint(hunter, self.arena.interests()[i], margin)
                        .is_some()
                })
                .max_by(|&i, &j| {
                    let score = |k: usize| {
                        s.preferences[k] + ((now - s.visits[k]) / 45.0).min(2.0)
                            - 0.24 * hunter.dist(self.arena.interests()[k]) / l
                    };
                    score(i).total_cmp(&score(j))
                });
            self.travel_time = 0.0;
            if let Some(id) = s
                .goal
                .filter(|&id| hunter.dist(self.arena.interests()[id]) < 0.38 * l)
            {
                s.visits[id] = now;
            }
        }
        if let Some(id) = s.goal {
            let goal = self.arena.interests()[id];
            if hunter.dist(goal) < 0.38 * l {
                if self.travel_time > 0.0 {
                    s.visits[id] = now;
                }
                self.travel_time = 0.0;
                self.phase = HuntPhase::Observe;
                self.perception
                    .remember_place(LandmarkKind::Interest, id, goal);
                let scan = (now - s.visits[id]).rem_euclid(8.0);
                let yaw_rate = if (0.2..0.85).contains(&scan) {
                    0.42 * (PI * (scan - 0.2) / 0.65).sin()
                } else {
                    0.0
                };
                self.ground(GroundCommand {
                    velocity: Vec2::ZERO,
                    yaw_rate,
                })?;
            } else {
                self.travel_time += dt;
                self.phase = HuntPhase::Explore;
                let waypoint = self
                    .arena
                    .waypoint(hunter, goal, self.motor.rig().r_max)
                    .unwrap_or(hunter);
                let delta = waypoint - hunter;
                self.ground(GroundCommand {
                    velocity: delta.normalized_or_zero()
                        * self.motor.profile().max_speed
                        * 0.32
                        * (delta.len() / (0.6 * l)).min(1.0),
                    yaw_rate: 0.0,
                })?;
            }
        } else {
            self.phase = HuntPhase::Observe;
            self.ground(GroundCommand::default())?;
        }
        Ok(())
    }

    // Checked third-pair courtship display. No foot teleports in the motor's
    // stance state; the expressive pose is solved separately like grooming.
    // A display is an actual checked pose, not merely a requested amplitude.
    // Keep both third-pair feet moving through a continuous checked trajectory.
    pub(crate) fn courtship_tick(
        &mut self,
        command: GroundCommand,
        wave: f64,
        age: f64,
    ) -> Result<f64, String> {
        if let Some(shared) = &mut self.shared {
            shared.routine = crate::cognition::Routine::None;
            shared.rest_goal = None;
        }
        let previous = self.frame.clone();
        let male = self.taxon == crate::biology::Taxon::MaratusMale;
        let was_displaying = male
            && self.settled()
            && previous
                .legs
                .iter()
                .zip(&self.motor.rig().legs)
                .any(|(leg, model)| model.pair == 2 && !leg.stance);
        // Replant before a new lateral step or angular correction.
        let lower =
            was_displaying && (command.velocity.len() > 1e-7 || command.yaw_rate.abs() > 1e-7);
        let wave = if lower { 0.0 } else { wave };
        self.social_tick(
            if lower {
                GroundCommand::default()
            } else {
                command
            },
            false,
            None,
            None,
            false,
        )?;
        if !male || !self.settled() || (wave <= 0.0 && !was_displaying) {
            return Ok(0.0);
        }
        let rig = self.motor.rig();
        let l = rig.body_length_u;
        let yaw = self.frame.body.yaw;
        let mut offsets = [Vec3::ZERO; 8];
        for (i, model) in rig.legs.iter().enumerate() {
            if model.pair != 2 {
                continue;
            }
            let outward = (model.home - model.root.xy())
                .rotate(yaw)
                .normalized_or_zero();
            let oscillation =
                (std::f64::consts::TAU * 1.65 * age + model.home.y.signum() * 0.30).sin();
            let xy = outward * (-0.095 * l * wave)
                + Vec2::from_angle(yaw) * (0.045 * l * wave * oscillation);
            offsets[i] = Vec3::from_xy(xy, l * wave * (0.255 + 0.045 * oscillation));
        }
        self.gesture_pose(&previous, offsets, 2, 2.4);
        let height = self
            .frame
            .legs
            .iter()
            .zip(&self.motor.rig().legs)
            .filter(|(_, model)| model.pair == 2)
            .map(|(leg, _)| if leg.stance { 0.0 } else { leg.target.z })
            .fold(f64::INFINITY, f64::min);
        let actual = if height.is_finite() {
            (height / (0.25 * l)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Abdomen pitch is an expressive channel (not yet a separate rigid
        // collision body). Use achieved amplitude rather than requested wave.
        self.frame.body.abdomen_pitch = 0.68 * actual;
        Ok(actual)
    }

    pub(crate) fn pigment_cost(&mut self, delta: f64) -> Result<(), String> {
        // Extra physiological work only for actual pigment synthesis/removal.
        if delta > 0.0 {
            self.physiology.advance(delta * 1.5, 0.2, false)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lose_prey(experience: Experience) -> Hunt {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut hunt = Hunt::load(&root, Species::Trochosa, Kind::Caterpillar)
            .unwrap()
            .with_experience(experience);
        for _ in 0..400 {
            hunt.step().unwrap();
            if hunt.phase() == HuntPhase::Pursue {
                break;
            }
        }
        assert_eq!(hunt.phase(), HuntPhase::Pursue);
        // The laboratory removes the visible cue outside the sensing envelope.
        let l = hunt.motor.rig().body_length_u;
        hunt.prey[0].position = Vec3::new(-7.8 * l, -5.8 * l, 0.0);
        for _ in 0..1600 {
            hunt.step().unwrap();
            if hunt.phase() == HuntPhase::Search {
                return hunt;
            }
        }
        panic!("lost target did not trigger a search");
    }

    #[test]
    fn wolf_learns_from_failed_search_and_from_real_reacquisition() {
        let mut first = lose_prey(Experience::default());
        let choice = first.brain.decision().unwrap();
        for _ in 0..1500 {
            first.step().unwrap();
            if first.phase() != HuntPhase::Search {
                break;
            }
        }
        let failure = first.brain.outcome().unwrap();
        assert_eq!(failure.context, choice.context);
        assert!(!failure.success && failure.cost > 0.0);

        let mut second = lose_prey(first.brain.experience().clone());
        let next = second.brain.decision().unwrap();
        assert_eq!(next.context, choice.context);
        assert_ne!(next.strategy, choice.strategy);
        let body = second.frame.body;
        let target = body.origin.xy()
            + Vec2::from_angle(body.yaw) * (1.4 * second.motor.rig().body_length_u);
        assert!(second.arena.clear(body.origin.xy(), target, 0.0));
        second.prey[0].position = Vec3::from_xy(target, 0.0);
        for _ in 0..100 {
            second.step().unwrap();
            if second.phase() != HuntPhase::Search {
                break;
            }
        }
        assert_eq!(second.phase(), HuntPhase::Pursue);
        let reacquired = second.brain.outcome().unwrap();
        assert_eq!(reacquired.context, next.context);
        assert!(reacquired.success);
    }
}
