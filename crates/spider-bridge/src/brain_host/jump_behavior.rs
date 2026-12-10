//! Opt-in autonomous jump motor adapter. The ordinary B6 ground tick remains
//! the authority for navigation, stance, clearance and capture feedback.
use super::BrainHost;
use crate::{
    canonical_reach,
    jump_runtime::{GroundParts, JumpRuntime, JumpTick, Tick},
};
use spider_brain::{
    Action, Brain, Decision, Feedback, Goal, Kind, Pace, Percept, Phase, Point, Pose, Stimulus,
};
use spider_core::{
    biomechanics::{jump::dynamics::SpringEvidence, Frame3D},
    Vec2,
};
use spider_runtime::WorldInput;
use spider_world::{invariants::check_no_support_flapping, NavCommand, World};

const MIN_ENERGY: f64 = 0.25;
const RETRY_TICKS: u64 = 120;
const RANGE_TOL: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpCause {
    Hunt(u64),
    Flee,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpLaunch {
    pub cause: JumpCause,
    pub desired: f64,
    pub evidence: SpringEvidence,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BehaviorJumpStats {
    pub attempts: u64,
    pub rejected: u64,
    pub hunts: u64,
    pub escapes: u64,
    pub jump_ticks: u64,
    pub landings: u64,
}

pub struct BehaviorJumpTick {
    pub decision: Decision,
    pub motion: JumpTick,
    pub launch: Option<JumpLaunch>,
}

pub enum BehaviorTick {
    Ground(Box<super::BrainTick>),
    Jump(Box<BehaviorJumpTick>),
}

impl BehaviorTick {
    pub fn decision(&self) -> &Decision {
        match self {
            Self::Ground(t) => &t.decision,
            Self::Jump(t) => &t.decision,
        }
    }
    pub fn tick(&self) -> u64 {
        match self {
            Self::Ground(t) => t.runtime.frame.tick,
            Self::Jump(t) => t.motion.tick,
        }
    }
}

/// Own the B6 host so the application cannot tick its stale planar state
/// during a jump. Planning starts on a disposable snapshot; after the final
/// substep the landed states, not reconstructed fresh ones, return to B6.
pub struct JumpBrainHost {
    ground: BrainHost,
    active: Option<JumpRuntime>,
    pending: Vec<WorldInput>,
    retry_at: u64,
    refresh: bool,
    stats: BehaviorJumpStats,
    last_rejection: Option<String>,
    jump_energy_seconds: f64,
    jump_energy_spent: f64,
    last_gate: JumpGate,
}

/// First veto in the actual proposal path; not a speculative second planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpGate {
    NotEvaluated,
    Active,
    QuietOrWorld,
    CapturePending,
    LowEnergy,
    Cooldown,
    NotStopped,
    NotGoal,
    MissingRail,
    NotForward,
    NotAction,
    NoLandedFly,
    MovingOrRange,
    LandingRange,
    CaptureGeometry,
    FieldOfView,
    PreflightRejected,
    Launched,
}

impl JumpBrainHost {
    pub fn new(ground: BrainHost) -> Result<Self, String> {
        if ground.failed || ground.sim.tick != 0 || ground.spatial.is_none() {
            return Err("jump behaviour requires a fresh spatial BrainHost".into());
        }
        Ok(Self {
            ground,
            active: None,
            pending: Vec::new(),
            retry_at: 0,
            refresh: false,
            stats: BehaviorJumpStats::default(),
            last_rejection: None,
            jump_energy_seconds: 0.0,
            jump_energy_spent: 0.0,
            last_gate: JumpGate::NotEvaluated,
        })
    }

    /// Opt-in metabolic calibration: seconds at the run energy rate per
    /// unit of run kinetic energy. Zero preserves J2d exactly.
    pub fn with_jump_energy_cost(mut self, seconds: f64) -> Result<Self, String> {
        if self.clock() != 0 || !seconds.is_finite() || !(0.0..=10.0).contains(&seconds) {
            return Err("invalid jump energy calibration or nonfresh host".into());
        }
        self.jump_energy_seconds = seconds;
        Ok(self)
    }

    pub fn jump_energy_spent(&self) -> f64 {
        self.jump_energy_spent
    }

    pub fn last_gate(&self) -> JumpGate {
        self.last_gate
    }

    /// Latest ground planner cache; caller must exclude in-flight ticks.
    pub fn cached_prey_route(&self, id: u64) -> bool {
        self.ground.cached.iter().any(|c| c.stimulus == Some(id))
    }

    fn launch_debit(&self, evidence: SpringEvidence) -> f64 {
        let cfg = self.brain().temperament();
        self.jump_energy_seconds * cfg.rates.energy_move * evidence.preload_energy
            / (0.5 * cfg.motion.run * cfg.motion.run)
    }

    pub fn clock(&self) -> u64 {
        self.active
            .as_ref()
            .map_or(self.ground.sim.tick, JumpRuntime::clock)
    }
    pub fn jumping(&self) -> bool {
        self.active.is_some()
    }
    pub fn brain(&self) -> &Brain {
        &self.ground.brain
    }
    pub fn world(&self) -> &World {
        self.active
            .as_ref()
            .map_or(&self.ground.world, JumpRuntime::world)
    }
    pub fn stats(&self) -> BehaviorJumpStats {
        self.stats
    }
    pub fn last_rejection(&self) -> Option<&str> {
        self.last_rejection.as_deref()
    }
    pub fn pending_inputs(&self) -> &[WorldInput] {
        self.active
            .as_ref()
            .map_or(self.pending.as_slice(), JumpRuntime::pending_inputs)
    }
    pub fn ground_host(&self) -> Option<&BrainHost> {
        (!self.jumping()).then_some(&self.ground)
    }
    pub fn spatial_pose(&self) -> Option<&Frame3D> {
        if let Some(active) = &self.active {
            active.pose()
        } else {
            self.ground.spatial.as_ref()?.last_pose()
        }
    }
    /// Perception sees the actual pre-tick XY position and signed velocity
    /// even in flight. Altitude is intentionally not a capture shortcut.
    pub fn pose(&self) -> Pose {
        let Some(sample) = self.active.as_ref().and_then(JumpRuntime::current_sample) else {
            return self.ground.pose();
        };
        let body = sample.pose.body;
        let anchors = &self.ground.species.envelope().anchors;
        let transform =
            |p: (f64, f64)| Point::from(body.origin.xy() + Vec2::new(p.0, p.1).rotate(body.yaw));
        Pose {
            center: body.origin.xy().into(),
            heading: body.yaw,
            speed: sample.velocity.xy().dot(Vec2::from_angle(body.yaw)),
            eyes: transform(anchors.eyes),
            mouth: transform(anchors.mouth),
        }
    }

    /// Only refine a real brain-selected forward goal. No new target or rail
    /// is invented, no movement is forced when the brain chooses Freeze/Hold.
    fn proposal(
        &self,
        decision: &Decision,
        stimuli: &[Stimulus],
    ) -> Result<(JumpCause, String, f64), JumpGate> {
        if decision.capture.is_some() {
            return Err(JumpGate::CapturePending);
        }
        if self.ground.brain.drives.energy < MIN_ENERGY {
            return Err(JumpGate::LowEnergy);
        }
        if self.clock() < self.retry_at {
            return Err(JumpGate::Cooldown);
        }
        if !self.ground.runtime.body_status(&self.ground.sim).stopped {
            return Err(JumpGate::NotStopped);
        }
        let Goal::GoTo { rail, s, pace, .. } = &decision.goal else {
            return Err(JumpGate::NotGoal);
        };
        let pose = self.pose();
        let forward = Vec2::from_angle(pose.heading);
        let destination = self
            .world()
            .rail(rail)
            .ok_or(JumpGate::MissingRail)?
            .point_at(*s);
        let offset = destination - pose.center.vec();
        let ahead = offset.dot(forward);
        if ahead < 20.0 || (offset - forward * ahead).len() > 1e-7 {
            return Err(JumpGate::NotForward);
        }
        match decision.action {
            Action::Hunt if decision.phase == Phase::Strike && !decision.reflex => {
                let id = self.brain().target_id().ok_or(JumpGate::NoLandedFly)?;
                let prey = stimuli
                    .iter()
                    .find(|p| p.id == id && p.kind == Kind::Fly && p.landed)
                    .ok_or(JumpGate::NoLandedFly)?;
                // J2c only certifies a forward same-plane, same-rail landing.
                // Do not chase moving ants with an open-loop ballistic plan.
                if prey.vel.vec().len() > 1e-7 || !(20.0..=100.0).contains(&ahead) {
                    return Err(JumpGate::MovingOrRange);
                }
                let radius = self.brain().temperament().capture_radius * canonical_reach();

                // Keep the prey ahead of the eyes even at maximum range error.
                let eye_distance = (prey.pos.vec() - pose.eyes.vec()).dot(forward);
                let desired = ahead.min(eye_distance) - RANGE_TOL - 2.0;

                if !(20.0..=100.0).contains(&desired) {
                    return Err(JumpGate::LandingRange);
                }

                // The complete landing tolerance must remain within capture reach.
                if (pose.mouth.vec() + forward * desired).dist(prey.pos.vec()) + RANGE_TOL > radius
                {
                    return Err(JumpGate::CaptureGeometry);
                }

                // Check the worst-case forward landing against the visual field.
                let eye_offset =
                    prey.pos.vec() - (pose.eyes.vec() + forward * (desired + RANGE_TOL));

                let fov = self
                    .brain()
                    .temperament()
                    .senses
                    .half_fov_deg
                    .to_radians()
                    .cos();

                if eye_offset.normalized_or_zero().dot(forward) < fov {
                    return Err(JumpGate::FieldOfView);
                }

                Ok((JumpCause::Hunt(id), rail.clone(), desired))
            }
            Action::Flee if decision.reflex && *pace == Pace::Run => {
                Ok((JumpCause::Flee, rail.clone(), ahead.min(100.0)))
            }
            _ => Err(JumpGate::NotAction),
        }
    }

    fn try_launch(
        &mut self,
        cause: JumpCause,
        rail: &str,
        desired: f64,
    ) -> Result<JumpLaunch, String> {
        let h = &self.ground;
        let spatial = h.spatial.as_ref().ok_or("missing spatial host")?.clone();
        let mut motor = JumpRuntime::from_ground(
            GroundParts {
                sim: h.sim.clone(),
                spatial,
                runtime: h.runtime.clone(),
                nav: h.nav.clone(),
                world: h.world.clone(),
                graph: h.graph.clone(),
            },
            h.config.clone(),
            h.species.envelope().clone(),
        );
        // Stop on a copy only: a rejected preflight leaves the B6 command
        // and history intact, so the original ground goal is still usable.
        motor.issue(NavCommand::Stop)?;
        let (_, evidence) = motor.begin_jump(rail, desired, RANGE_TOL)?;
        let debit = self.launch_debit(evidence);
        if !debit.is_finite()
            || debit < 0.0
            || (debit > 0.0 && self.brain().drives.energy - debit < MIN_ENERGY)
        {
            return Err("jump metabolic reserve".into());
        }
        self.active = Some(motor);
        Ok(JumpLaunch {
            cause,
            desired,
            evidence,
        })
    }

    fn jump_tick(
        &mut self,
        decision: Decision,
        changes: &[WorldInput],
        launch: Option<JumpLaunch>,
    ) -> Result<BehaviorTick, String> {
        let active = self
            .active
            .as_mut()
            .ok_or("missing active behaviour jump")?;
        let Tick::Jump(motion) = active.tick(changes)? else {
            return Err("unexpected ground frame in active behaviour jump".into());
        };
        self.stats.jump_ticks += 1;
        if motion.landed {
            let motor = self.active.take().ok_or("missing completed jump")?;
            let (parts, pending) = motor.into_ground()?;
            let h = &mut self.ground;
            check_no_support_flapping(
                &mut h.support_history,
                &h.nav.support,
                &parts.nav.support,
                motion.tick,
                h.config.support_switch.min_dwell_ticks,
                motion.released_support,
            )?;
            h.sim = parts.sim;
            h.spatial = Some(parts.spatial);
            h.runtime = parts.runtime;
            h.nav = parts.nav;
            h.world = parts.world;
            h.graph = parts.graph;
            h.active = Goal::Hold;
            h.stopping = false;
            h.cached.clear();
            self.pending = pending;
            self.refresh = true;
            self.stats.landings += 1;
        }
        self.ground.feedback = Feedback {
            stopped: motion.landed,
            support_released: motion.released_support,
            ..Feedback::default()
        };
        Ok(BehaviorTick::Jump(Box::new(BehaviorJumpTick {
            decision,
            motion,
            launch,
        })))
    }

    pub fn tick_canonical(
        &mut self,
        stimuli: &[Stimulus],
        changes: &[WorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
        captured: Option<u64>,
    ) -> Result<BehaviorTick, String> {
        if self.ground.failed {
            return Err("jump behaviour host halted after failure".into());
        }
        let result = self.tick_inner(stimuli, changes, hour, quiet, urgent, captured);
        if result.is_err() {
            self.ground.failed = true;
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
    ) -> Result<BehaviorTick, String> {
        if self.jumping() {
            self.last_gate = JumpGate::Active;
            if captured.is_some() {
                return Err("capture acknowledgement during jump".into());
            }
            let percept = Percept {
                tick: self.clock(),
                hour,
                body: self.pose(),
                stimuli: stimuli.to_vec(),
                candidates: Vec::new(),
                feedback: self.ground.feedback.clone(),
                urgent,
                quiet,
            };
            // Decisions and drives keep their clock. No ground route or
            // pending capture is executed until the complete landing.
            let decision = self
                .ground
                .brain
                .tick_with_capture_permission(&percept, false)?;
            return self.jump_tick(decision, changes, None);
        }
        let mut batch = self.pending.clone();
        batch.extend_from_slice(changes);
        let held = self
            .ground
            .spatial
            .as_ref()
            .is_some_and(|g| g.policy().latched());
        let allow_capture = batch.is_empty() && !held;
        let decision = self.ground.decide_ground(
            stimuli,
            &batch,
            hour,
            quiet,
            urgent || self.refresh,
            captured,
            allow_capture,
        )?;
        self.refresh = false;
        self.last_gate = JumpGate::QuietOrWorld;
        if allow_capture && !quiet {
            match self.proposal(&decision, stimuli) {
                Ok((cause, rail, desired)) => {
                    self.stats.attempts += 1;
                    self.retry_at = self.clock().saturating_add(RETRY_TICKS);
                    match self.try_launch(cause, &rail, desired) {
                        Ok(launch) => {
                            match cause {
                                JumpCause::Hunt(_) => self.stats.hunts += 1,
                                JumpCause::Flee => self.stats.escapes += 1,
                            }
                            self.last_rejection = None;
                            self.last_gate = JumpGate::Launched;
                            let debit = self.launch_debit(launch.evidence);
                            let output = self.jump_tick(decision, &[], Some(launch))?;
                            // Charge once, only after the accepted first motor tick.
                            self.ground.brain.drives.energy -= debit;
                            self.jump_energy_spent += debit;
                            return Ok(output);
                        }
                        Err(e) => {
                            self.stats.rejected += 1;
                            self.last_rejection = Some(e);
                            self.last_gate = JumpGate::PreflightRejected;
                        }
                    }
                }
                Err(gate) => self.last_gate = gate,
            }
        }
        let ground = self.ground.finish_ground(decision, &batch)?;
        self.pending.clear();
        Ok(BehaviorTick::Ground(Box::new(ground)))
    }
}
