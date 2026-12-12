//! Application-facing behavioural adapter; the brain never sees the runtime.

pub mod jump_behavior;
use crate::{
    canonical_reach, invariants::check_envelope_frame, CanonVec2, CanonicalSpecies, Scale,
    ScaleError, ScreenVec2, ScreenWorldInput,
};
use spider_brain::{
    Brain, Candidate, Decision, Feedback, Goal, Kind, Pace, Percept, Point, Pose, Stimulus,
    Temperament,
};
use spider_core::{geometry::segment_distance, Body, BodyLimits, Simulation, Vec2};
use spider_runtime::{
    NavEvent, Pace as MotorPace, Runtime, RuntimeFrame, Source, WorldInput, RUN_CANDIDATE,
};
use spider_world::{
    invariants::{
        body_displacement_is_valid, body_is_in_safe_zone, check_no_support_flapping,
        cross_track_is_valid, foot_is_on_screen, foot_is_within_r_max, foot_step_is_valid,
        stance_anchor_is_valid, SupportHistory,
    },
    navigation::signed_heading_error,
    NavCommand, NavConfig, NavState, NavigationGraph, Navigator, World, WorldConfig,
};

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenStimulus {
    pub id: u64,
    pub kind: Kind,
    pub pos: ScreenVec2,
    pub vel: ScreenVec2,
    pub intensity: f64,
    pub novelty: f64,
    pub age: f64,
    pub size_px: f64,
    pub landed: bool,
}
impl ScreenStimulus {
    pub fn to_canon(&self, scale: Scale) -> Result<Stimulus, ScaleError> {
        Ok(Stimulus {
            id: self.id,
            kind: self.kind,
            pos: scale.to_canon(self.pos)?.into_core().into(),
            vel: scale.vector_to_canon(self.vel)?.into_core().into(),
            intensity: self.intensity,
            novelty: self.novelty,
            age: self.age,
            size: scale.linear_to_canon(self.size_px)?,
            landed: self.landed,
        })
    }
}
pub struct BrainTick {
    pub decision: Decision,
    pub runtime: RuntimeFrame,
    pub feedback: Feedback,
    pub min_clearance: f64,
}

pub struct BrainHost {
    species: CanonicalSpecies,
    brain: Brain,
    sim: Simulation,
    runtime: Runtime,
    world: World,
    graph: NavigationGraph,
    nav: Navigator,
    config: NavConfig,
    active: Goal,
    stopping: bool,
    feedback: Feedback,
    cached: Vec<Candidate>,
    support_history: SupportHistory,
    failed: bool,
    spatial: Option<crate::spatial_runtime::SpatialRuntime>,
}
impl BrainHost {
    pub fn new(
        species: CanonicalSpecies,
        world: WorldConfig,
        start: CanonVec2,
        heading: f64,
        temperament: Temperament,
        seed: u64,
    ) -> Result<Self, String> {
        let loaded = species.loaded();
        let config = loaded.nav.clone();
        if config.motor.is_none() {
            return Err("brain requires certified persistent motor".into());
        }
        let radius = canonical_reach();
        let world = World::build(world, radius.max(species.envelope().extent()))
            .map_err(|e| e.to_string())?;
        let graph = NavigationGraph::build(&world);
        let mut sim = Simulation::new(
            Body::new(start.into_core(), heading),
            BodyLimits {
                max_accel: config.max_accel,
                max_decel: config.max_decel,
                max_omega: config.max_omega,
            },
            loaded.gait.clone(),
            spider_brain::DT,
        )?;
        if !body_is_in_safe_zone(&world, sim.body.pos) {
            return Err("initial body outside safe zone".into());
        }
        check_envelope_frame(species.envelope(), &sim.initial_frame()?)?;
        let mut runtime = Runtime::new(&config, &sim)?;
        // Both legacy and spatial hosts must enforce the same planar reserve.
        runtime.enable_planar_margin_guard(&sim)?;
        // Explicitly require the certified profile before accepting a brain
        // that can request Run. Leave the initial pace at Walk.
        runtime.set_pace(MotorPace::Run)?;
        runtime.set_pace(MotorPace::Walk)?;
        runtime.request_source(Source::Hold)?;
        let brain = Brain::new(temperament, seed, radius)?;
        Ok(Self {
            species,
            brain,
            sim,
            runtime,
            world,
            graph,
            nav: Navigator::default(),
            config,
            active: Goal::Hold,
            stopping: false,
            feedback: Feedback {
                stopped: true,
                ..Feedback::default()
            },
            cached: vec![],
            support_history: SupportHistory::default(),
            failed: false,
            spatial: None,
        })
    }
    /// Install the selected compact rig only on a fresh host. No clock,
    /// envelope, or brain parameter is changed by this opt-in.
    pub fn with_spatial(
        mut self,
        anatomy: &std::path::Path,
        limits: crate::spatial_audit::AuditLimits,
    ) -> Result<Self, String> {
        if self.failed || self.sim.tick != 0 || self.spatial.is_some() {
            return Err("spatial mode requires a fresh host".into());
        }
        self.spatial = Some(crate::spatial_runtime::SpatialRuntime::new(
            &self.species,
            anatomy,
            limits,
        )?);
        Ok(self)
    }

    pub fn spatial(&self) -> Option<&crate::spatial_runtime::SpatialRuntime> {
        self.spatial.as_ref()
    }

    /// Explicitly resume a latched spatial hold after the motor settles.
    /// No retry loop and no skipped or synthesized ticks.
    pub fn resume_spatial(&mut self) -> Result<(), String> {
        if self.failed {
            return Err("host halted after failed tick".into());
        }
        self.spatial
            .as_mut()
            .ok_or("spatial mode disabled")?
            .resume(
                &mut self.runtime,
                spider_runtime::transaction::TickContext {
                    sim: &mut self.sim,
                    nav: &mut self.nav,
                    world: &mut self.world,
                    graph: &mut self.graph,
                    config: &self.config,
                    changes: &[],
                },
            )?;
        self.cached.clear();
        self.feedback.blocked = false;
        Ok(())
    }

    pub fn brain(&self) -> &Brain {
        &self.brain
    }
    pub fn brain_mut(&mut self) -> &mut Brain {
        &mut self.brain
    }
    pub fn body(&self) -> Body {
        self.sim.body
    }
    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn clamped_events(&self) -> u64 {
        self.runtime.clamped_events()
    }
    pub fn margin_stats(&self) -> Option<spider_runtime::MarginStats> {
        self.runtime.margin_stats()
    }
    pub fn pose(&self) -> Pose {
        let b = self.sim.body;
        let anchors = &self.species.envelope().anchors;
        let transform = |p: (f64, f64)| Point::from(b.pos + Vec2::new(p.0, p.1).rotate(b.heading));
        Pose {
            center: b.pos.into(),
            heading: b.heading,
            speed: b.vel,
            eyes: transform(anchors.eyes),
            mouth: transform(anchors.mouth),
        }
    }
    fn route_candidate(
        &self,
        rail: &str,
        s: f64,
        stimulus: Option<u64>,
        refuge: bool,
    ) -> Option<Candidate> {
        let rail_data = self.world.rail(rail)?;
        let minimum = self.brain.temperament().min_walkable_len * canonical_reach();
        if !Runtime::walkable(
            &self.world,
            rail,
            canonical_reach(),
            self.brain.temperament().min_walkable_len,
        ) || !rail_data
            .visible_at(s)
            .is_some_and(|v| v.end - v.start >= minimum)
        {
            return None;
        }
        let point = rail_data.point_at(s);
        let cost = self.nav.plan_cost(
            &self.world,
            &self.graph,
            self.sim.body.pos,
            rail,
            s,
            &self.config,
        )?;
        // Query an independent copy for first route direction and the actual
        // connector. The live navigator is not mutated by perception.
        let mut preview = self.nav.clone();
        preview
            .issue_with_graph(
                &self.world,
                &self.graph,
                self.sim.body.pos,
                NavCommand::Goal {
                    rail: rail.into(),
                    s,
                },
                &self.config,
            )
            .ok()?;
        if preview.state == NavState::Blocked
            && !(stimulus.is_some() && point.dist(self.sim.body.pos) <= 1e-8)
        {
            return None;
        }
        let direction = preview
            .path
            .iter()
            .copied()
            .find(|p| p.dist(self.sim.body.pos) > 1e-8)
            .unwrap_or(point);
        let error = if direction == self.sim.body.pos {
            0.0
        } else {
            signed_heading_error(self.sim.body, direction)
        };
        Some(Candidate {
            stimulus,
            rail: rail.into(),
            s,
            point: point.into(),
            route_cost: cost + preview.reentry_connector_len(),
            heading_error: error,
            refuge,
        })
    }
    /// A perched fly is approached at the body's mouth standoff, not at
    /// the fly's own center. Intersect the reach circle with visible straight
    /// spans. The real graph planner supplies the cost of every candidate.
    fn fly_attack_candidates(&self, rail: &spider_world::Rail, prey: &Stimulus) -> Vec<Candidate> {
        if !prey.landed {
            return Vec::new();
        }
        let mouth = self.pose().mouth.distance(self.pose().center);
        let mut result = Vec::new();
        if mouth <= 1e-8 {
            return result;
        }
        for segment in rail.cumulative.windows(2) {
            let a = rail.point_at(segment[0]);
            let b = rail.point_at(segment[1]);
            let tangent = (b - a).normalized_or_zero();
            let offset = prey.pos.vec() - a;
            let along = offset.dot(tangent);
            let perpendicular = (offset - tangent * along).len();
            if perpendicular > mouth || tangent.len() <= 1e-8 {
                continue;
            }
            let delta = (mouth * mouth - perpendicular * perpendicular)
                .max(0.0)
                .sqrt();
            for local in [along - delta, along + delta] {
                let s = segment[0] + local;
                if !(segment[0]..=segment[1]).contains(&s)
                    || !rail.is_visible(s)
                    || result.iter().any(|c: &Candidate| (c.s - s).abs() <= 1e-8)
                {
                    continue;
                }
                if let Some(candidate) = self.route_candidate(&rail.id, s, Some(prey.id), false) {
                    result.push(candidate);
                }
            }
        }
        result
    }
    /// All costs come from the same immutable route planner used by the runtime.
    /// Corners and interval midpoints are exploration/refuge candidates.
    pub fn candidates(&self, stimuli: &[Stimulus]) -> Vec<Candidate> {
        let mut result = vec![];
        let mut stimulus = stimuli.iter().collect::<Vec<_>>();
        stimulus.sort_by_key(|s| s.id);
        for rail in &self.world.rails {
            if !Runtime::walkable(
                &self.world,
                &rail.id,
                canonical_reach(),
                self.brain.temperament().min_walkable_len,
            ) {
                continue;
            }
            for s in &stimulus {
                if s.kind == Kind::Fly {
                    result.extend(self.fly_attack_candidates(rail, s));
                    continue;
                }
                if let Some(projection) = self.world.project_visible(&rail.id, s.pos.vec()) {
                    let mouth_offset = self.pose().mouth.distance(self.pose().center);
                    if s.kind.prey()
                        && projection.distance
                            > mouth_offset
                                + self.brain.temperament().capture_radius * canonical_reach()
                    {
                        continue;
                    }
                    if !s.kind.prey() && projection.distance > 0.5 * canonical_reach() {
                        continue;
                    }
                    if let Some(c) = self.route_candidate(&rail.id, projection.s, Some(s.id), false)
                    {
                        result.push(c);
                    }
                }
            }
            let mut values = rail.vertex_s();
            values.extend(rail.visible.iter().map(|v| (v.start + v.end) * 0.5));
            // Split visible intervals at actual segment boundaries. Interior
            // destinations let exploration cross a junction rather than stop
            // within goal_tolerance on the incoming rail.
            for interval in &rail.visible {
                for segment in rail.cumulative.windows(2) {
                    let start = interval.start.max(segment[0]);
                    let end = interval.end.min(segment[1]);
                    if end > start {
                        values.push((start + end) * 0.5);
                    }
                }
            }
            values.sort_by(f64::total_cmp);
            values.dedup_by(|a, b| a.to_bits() == b.to_bits());
            for s in values {
                let point = rail.point_at(s);
                // A shared junction is a transit point, not evidence of a visit
                // to the other surface. Even the entire arrival tolerance must
                // be outside the attachment radius of competing walkable rails.
                let guard = self.config.attach_dist + self.config.goal_tolerance;
                let exclusive = self.world.rails.iter().all(|other| {
                    other.id == rail.id
                        || !Runtime::walkable(
                            &self.world,
                            &other.id,
                            canonical_reach(),
                            self.brain.temperament().min_walkable_len,
                        )
                        || self
                            .world
                            .project_visible(&other.id, point)
                            .is_none_or(|p| p.distance > guard)
                });
                if let Some(c) = self.route_candidate(&rail.id, s, None, exclusive) {
                    result.push(c);
                }
            }
            // Relative staging points provide shorter escape objectives. They
            // are not resting places or exploration destinations. Restrict to
            // the current contiguous visible interval and actual route cost.
            if let Some(projection) = self.world.project_visible(&rail.id, self.sim.body.pos) {
                if projection.distance <= self.config.attach_dist {
                    if let Some(interval) = rail.visible_at(projection.s) {
                        for fraction in [0.5, 1.0] {
                            for dir in [-1.0, 1.0] {
                                let s = projection.s + dir * fraction * canonical_reach();
                                if s > interval.start
                                    && s < interval.end
                                    && !result.iter().any(|c| {
                                        c.stimulus.is_none()
                                            && c.rail == rail.id
                                            && (c.s - s).abs() <= 1e-8
                                    })
                                {
                                    if let Some(c) = self.route_candidate(&rail.id, s, None, false)
                                    {
                                        result.push(c);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // Keep the committed escape waypoint queryable after the relative
        // staging grid moves. This never changes the active route.
        if let Goal::GoTo { rail, s, .. } = &self.active {
            if !result
                .iter()
                .any(|c| c.stimulus.is_none() && &c.rail == rail && (c.s - *s).abs() <= 1e-8)
            {
                if let Some(c) = self.route_candidate(rail, *s, None, false) {
                    result.push(c);
                }
            }
        }
        result
    }
    fn stop(&mut self) -> Result<(), String> {
        self.runtime.issue(
            &mut self.nav,
            &self.world,
            &self.graph,
            &self.sim,
            NavCommand::Stop,
            &self.config,
        )?;
        self.runtime.request_source(Source::Hold)
    }
    fn issue(&mut self, goal: &Goal) -> Result<(), String> {
        let pace = match goal {
            Goal::GoTo { pace, .. } | Goal::Follow { pace, .. } => Some(*pace),
            _ => None,
        };
        if let Some(pace) = pace {
            self.runtime.set_pace(match pace {
                Pace::Creep => MotorPace::Creep,
                Pace::Walk => MotorPace::Walk,
                Pace::Run => MotorPace::Run,
            })?;
        }
        match goal {
            Goal::GoToPoint { .. } => Err("spatial goal requires the continuous host".into()),
            Goal::Hold => self.stop(),
            Goal::Face { target } => {
                self.stop()?;
                self.runtime.request_source(Source::Face(target.vec()))
            }
            Goal::GoTo { rail, s, tol, .. } => {
                if tol.to_bits() != self.config.goal_tolerance.to_bits() {
                    return Err("per-goal tolerance not certified".into());
                }
                self.runtime.issue(
                    &mut self.nav,
                    &self.world,
                    &self.graph,
                    &self.sim,
                    NavCommand::Goal {
                        rail: rail.clone(),
                        s: *s,
                    },
                    &self.config,
                )
            }
            Goal::Follow { rail, dir, .. } => self.runtime.issue(
                &mut self.nav,
                &self.world,
                &self.graph,
                &self.sim,
                NavCommand::Follow {
                    rail: rail.clone(),
                    dir: *dir,
                },
                &self.config,
            ),
        }
    }
    fn dispatch(&mut self, goal: &Goal) -> Result<bool, String> {
        if *goal == self.active && !self.stopping {
            return Ok(false);
        }
        if !self.runtime.body_status(&self.sim).stopped {
            if !self.stopping {
                self.stop()?;
                self.stopping = true;
            }
            return Ok(false);
        }
        self.stopping = false;
        let before = self.nav.support.clone();
        let rejected = self.issue(goal).is_err();
        if rejected {
            self.stop()?;
            self.active = Goal::Hold;
        } else {
            self.active = goal.clone();
        }
        check_no_support_flapping(
            &mut self.support_history,
            &before,
            &self.nav.support,
            self.sim.tick + 1,
            self.config.support_switch.min_dwell_ticks,
            false,
        )?;
        Ok(rejected)
    }
    fn check_frame(
        &mut self,
        frame: &RuntimeFrame,
        previous: Vec2,
        feet: &[(String, Vec2, bool)],
    ) -> Result<f64, String> {
        let f = &frame.frame;
        let tick = f.tick;
        // Preserve all existing gates; report their individual results before
        // halting so a deterministic soak failure can be replayed surgically.
        let body_safe = body_is_in_safe_zone(&self.world, f.body.pos);
        let displacement_ok = body_displacement_is_valid(
            previous,
            f.body.pos,
            frame.world_update.delta,
            RUN_CANDIDATE,
            self.sim.dt,
        );
        let cross_ok = cross_track_is_valid(frame.control.cross_track_error, 10.0);
        if !f.violations.is_empty()
            || frame.invalid_path_edge.is_some()
            || frame.unsafe_path_point.is_some()
            || !body_safe
            || !displacement_ok
            || !cross_ok
        {
            let bad_edge = frame
                .invalid_path_edge
                .and_then(|i| self.nav.path.windows(2).nth(i).map(|p| (p[0], p[1])));
            let bad_point = frame.unsafe_path_point.and_then(|i| self.nav.path.get(i));
            let own_displacement = f.body.pos.dist(previous + frame.world_update.delta);
            return Err(format!(
                "brain host invariant at tick {tick}: violations={:?}\n\
                 invalid_path_edge={:?} edge={bad_edge:?}\n\
                 unsafe_path_point={:?} point={bad_point:?}\n\
                 body_safe={body_safe} displacement_ok={displacement_ok} cross_ok={cross_ok}\n\
                 own_displacement={own_displacement:.12} limit_without_tolerance={:.12} cross={:.12}\n\
                 previous={previous:?} body={:?} transport={:?} safe_zone={:?}\n\
                 control={:?} motor_phase={:?} active={:?} stopping={}\n\
                 support_before={:?} navigator={:?}",
                f.violations,
                frame.invalid_path_edge,
                frame.unsafe_path_point,
                RUN_CANDIDATE * self.sim.dt,
                frame.control.cross_track_error,
                f.body,
                frame.world_update.delta,
                self.world.safe_zone,
                frame.control,
                self.runtime.motor_phase(),
                self.active,
                self.stopping,
                frame.support_before_control,
                // Avoid dumping the navigator's unbounded sample history.
                (&self.nav.command, self.nav.state, &self.nav.support,
                    self.nav.reentering, self.nav.reentry_connector_len(), &self.nav.path),
            ));
        }
        check_envelope_frame(self.species.envelope(), f)?;
        for t in &frame.world_update.transitions {
            check_no_support_flapping(
                &mut self.support_history,
                &t.before,
                &t.after,
                tick,
                self.config.support_switch.min_dwell_ticks,
                t.released,
            )?;
        }
        check_no_support_flapping(
            &mut self.support_history,
            &frame.support_before_control,
            &self.nav.support,
            tick,
            self.config.support_switch.min_dwell_ticks,
            false,
        )?;
        for leg in &f.legs {
            let old = feet
                .iter()
                .find(|(name, _, _)| name == &leg.name)
                .ok_or("missing previous foot")?;
            if !foot_is_on_screen(&self.world, leg.foot_world)
                || !foot_is_within_r_max(f.body.pos, leg.foot_world, canonical_reach())
                || !stance_anchor_is_valid(
                    old.1,
                    old.2,
                    leg.foot_world,
                    leg.stance,
                    frame.world_update.delta,
                )
                || !foot_step_is_valid(
                    old.1,
                    leg.foot_world,
                    frame.world_update.delta,
                    self.sim.gait.max_foot_speed,
                    self.sim.dt,
                )
            {
                return Err(format!(
                    "brain host foot invariant {} at tick {tick}",
                    leg.name
                ));
            }
        }
        let mut minimum = f64::INFINITY;
        for (a, b) in &self.sim.neighbor_pairs {
            let x = f
                .legs
                .iter()
                .find(|l| &l.name == a)
                .ok_or("missing neighbor")?;
            let y = f
                .legs
                .iter()
                .find(|l| &l.name == b)
                .ok_or("missing neighbor")?;
            for (p, q) in [
                (x.hip_world, x.joint_world),
                (x.joint_world, x.ik_foot_world),
            ] {
                for (r, s) in [
                    (y.hip_world, y.joint_world),
                    (y.joint_world, y.ik_foot_world),
                ] {
                    minimum = minimum.min(segment_distance(p, q, r, s));
                }
            }
        }
        if !minimum.is_finite() || minimum < 8.0 {
            return Err(format!("brain host clearance {minimum} at tick {tick}"));
        }
        if self.runtime.clamped_events() != 0 {
            return Err(format!("brain host governor clamp at tick {tick}"));
        }
        Ok(minimum)
    }
    /// One successful call advances exactly one runtime tick. World events are
    /// observed at the following decision; on a mutation tick no fresh route
    /// is dispatched against the obsolete snapshot.
    pub fn tick_canonical(
        &mut self,
        stimuli: &[Stimulus],
        changes: &[WorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
        captured: Option<u64>,
    ) -> Result<BrainTick, String> {
        if self.failed {
            return Err("host halted after failed tick".into());
        }
        let result = self.tick_inner(stimuli, changes, hour, quiet, urgent, captured);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn tick_inner(
        &mut self,
        stimuli: &[Stimulus],
        changes: &[WorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
        captured: Option<u64>,
    ) -> Result<BrainTick, String> {
        let decision = self.decide_ground(stimuli, changes, hour, quiet, urgent, captured, true)?;
        self.finish_ground(decision, changes)
    }

    #[allow(clippy::too_many_arguments)]
    fn decide_ground(
        &mut self,
        stimuli: &[Stimulus],
        changes: &[WorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
        captured: Option<u64>,
        allow_capture: bool,
    ) -> Result<Decision, String> {
        let tick = self.sim.tick;
        let mut feedback = self.feedback.clone();
        feedback.captured = captured;
        if tick.is_multiple_of(spider_brain::DECISION_TICKS)
            || urgent
            || feedback.blocked
            || feedback.support_released
            || feedback.arrived
            || !changes.is_empty()
        {
            self.cached = self.candidates(stimuli);
        }
        let percept = Percept {
            tick,
            hour,
            body: self.pose(),
            stimuli: stimuli.to_vec(),
            candidates: self.cached.clone(),
            feedback,
            urgent,
            quiet,
        };
        self.brain
            .tick_with_capture_permission(&percept, allow_capture)
    }

    fn finish_ground(
        &mut self,
        mut decision: Decision,
        changes: &[WorldInput],
    ) -> Result<BrainTick, String> {
        // Capture is evaluated at the pre-tick mouth position. Do not hand
        // out a capture request against a changing world snapshot.
        let held = self.spatial.as_ref().is_some_and(|g| g.policy().latched());
        let rejected = if held {
            decision.capture = None;
            true
        } else if changes.is_empty() {
            self.dispatch(&decision.goal)?
        } else {
            decision.capture = None;
            false
        };
        let previous = self.sim.body.pos;
        let feet = self
            .sim
            .legs
            .iter()
            .map(|l| (l.config.name.clone(), l.foot_world(), l.mode.is_stance()))
            .collect::<Vec<_>>();
        let (frame, spatial_blocked) = if let Some(guard) = &mut self.spatial {
            let (frame, disposition) = guard.tick(
                &mut self.runtime,
                spider_runtime::transaction::TickContext {
                    sim: &mut self.sim,
                    nav: &mut self.nav,
                    world: &mut self.world,
                    graph: &mut self.graph,
                    config: &self.config,
                    changes,
                },
            )?;
            let blocked = disposition != spider_runtime::transaction::TickDisposition::Requested;
            (frame, blocked)
        } else {
            (
                self.runtime.tick(
                    &mut self.sim,
                    &mut self.nav,
                    &mut self.world,
                    &mut self.graph,
                    &self.config,
                    changes,
                )?,
                false,
            )
        };
        if spatial_blocked {
            decision.capture = None;
        }
        let min_clearance = self.check_frame(&frame, previous, &feet)?;
        let stopped = self.runtime.body_status(&self.sim).stopped;
        let active_matches = self.active == decision.goal && !self.stopping && !spatial_blocked;
        self.feedback = Feedback {
            stopped,
            arrived: active_matches && frame.control.state == NavState::Arrived,
            blocked: spatial_blocked
                || rejected
                || (active_matches && frame.control.state == NavState::Blocked),
            support_released: self.runtime.events().contains(&NavEvent::SupportReleased),
            captured: None,
        };
        if !changes.is_empty() {
            self.cached.clear();
        }
        Ok(BrainTick {
            decision,
            runtime: frame,
            feedback: self.feedback.clone(),
            min_clearance,
        })
    }
    // Same explicit per-tick inputs as tick_canonical, plus the boundary transform.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_screen(
        &mut self,
        scale: Scale,
        stimuli: &[ScreenStimulus],
        changes: &[ScreenWorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
        captured: Option<u64>,
    ) -> Result<BrainTick, String> {
        let stimuli = stimuli
            .iter()
            .map(|s| s.to_canon(scale))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let changes = changes
            .iter()
            .cloned()
            .map(|c| scale.world_input_to_canon(c))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        self.tick_canonical(&stimuli, &changes, hour, quiet, urgent, captured)
    }
}
