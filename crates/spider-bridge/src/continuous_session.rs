//! H1.4: independent ecology and shared utility policy on the free runtime.
use crate::{
    brain_host::ScreenStimulus,
    canonical_reach,
    eco_host::{habitat_from_continuous, prey_stimulus, spider_from_free, CaptureEvidence},
    free_runtime::{FreeRuntime, FreeTick},
    Scale, ScreenWorldInput,
};
use spider_brain::{
    Action, Decision, Drives, Feedback, Goal, Kind, Pace, Percept, Pose, Region, SpatialBrain,
    SpatialCandidate, Stimulus, Temperament,
};
use spider_core::Vec2;
use spider_eco::{CaptureQuery, Eco, EcoEvent, FIRST_PREY_ID};
use spider_runtime::Pace as MotorPace;
use spider_world::{continuous::ContinuousWorld, free_navigation::FreeCommand, geometry::wrap_pi};

const CELLS: u8 = 5;

fn region(world: ContinuousWorld, point: Vec2) -> Region {
    let safe = world.safe_zone();
    let index = |v: f64, min: f64, width: f64| {
        ((v - min) / width * f64::from(CELLS))
            .floor()
            .clamp(0.0, f64::from(CELLS - 1)) as u8
    };
    Region {
        col: index(point.x, safe.min.x, safe.width()),
        row: index(point.y, safe.min.y, safe.height()),
    }
}

fn candidate(
    world: ContinuousWorld,
    pose: Pose,
    point: Vec2,
    stimulus: Option<u64>,
    rest_site: bool,
) -> Option<SpatialCandidate> {
    if !world.contains_center(point) {
        return None;
    }
    let delta = point - pose.center.vec();
    let distance = delta.len();
    Some(SpatialCandidate {
        stimulus,
        region: region(world, point),
        point: point.into(),
        route_cost: distance,
        heading_error: if distance > 1e-9 {
            wrap_pi(delta.angle() - pose.heading)
        } else {
            0.0
        },
        rest_site,
    })
}

/// Static memory sites plus local escape waypoints and mouth-standoff samples.
/// Cells are only memory labels: there is no snapping, graph or cell constraint.
/// Only currently perceived stimuli are supplied by the session.
pub fn spatial_candidates(
    world: ContinuousWorld,
    pose: Pose,
    visible: &[Stimulus],
    committed_escape: Option<Vec2>,
) -> Vec<SpatialCandidate> {
    let safe = world.safe_zone();
    let center = pose.center.vec();
    let mut out = Vec::new();
    for row in 0..CELLS {
        for col in 0..CELLS {
            let x = (f64::from(col) + 0.5) / f64::from(CELLS);
            let y = (f64::from(row) + 0.5) / f64::from(CELLS);
            let p = Vec2::new(
                safe.min.x + x * safe.width(),
                safe.min.y + y * safe.height(),
            );
            out.extend(candidate(world, pose, p, None, true));
        }
    }
    // Relative local escape endpoints are not declared as rest sites. Preserve
    // the previously committed endpoint across refreshes of the relative set.
    if let Some(p) = committed_escape {
        out.extend(candidate(world, pose, p, None, false));
    }
    for i in 0..8 {
        let unit = Vec2::from_angle(pose.heading + f64::from(i) * std::f64::consts::FRAC_PI_4);
        for fraction in [0.25, 0.5] {
            out.extend(candidate(
                world,
                pose,
                center + unit * (fraction * canonical_reach()),
                None,
                false,
            ));
        }
    }
    let mouth_local = (pose.mouth.vec() - center).rotate(-pose.heading);
    for s in visible.iter().filter(|s| s.kind != Kind::World) {
        let target = s.pos.vec();
        // Do not create a terrestrial approach to an airborne prey. A visual
        // Observe action may still turn toward it using the shared policy.
        if s.kind.prey() && !s.edible() {
            continue;
        }
        let delta = target - center;
        let bearing = if delta.len() > 1e-9 {
            delta.angle()
        } else {
            pose.heading
        };
        let direct = target - mouth_local.rotate(bearing);
        out.extend(candidate(world, pose, direct, Some(s.id), false));
        for i in 0..16 {
            let heading = f64::from(i) * std::f64::consts::TAU / 16.0;
            let p = target - mouth_local.rotate(heading);
            out.extend(candidate(world, pose, p, Some(s.id), false));
        }
    }
    out
}

pub struct ContinuousTick {
    pub decision: Decision,
    pub motor: FreeTick,
    pub feedback: Feedback,
    pub events: Vec<EcoEvent>,
    pub confirmed: Option<u64>,
    pub acknowledged: Option<u64>,
    pub rejected: Option<u64>,
    pub evidence: Option<CaptureEvidence>,
}

/// Sole authority for advancement of the three clocks and capture ACK. A
/// failed tick halts the session; no replay of partially advanced ecology.
pub struct ContinuousSession {
    runtime: FreeRuntime,
    brain: SpatialBrain,
    eco: Eco,
    scale: Scale,
    feedback: Feedback,
    active: Goal,
    failed: bool,
}
impl ContinuousSession {
    pub fn new(
        mut runtime: FreeRuntime,
        eco: Eco,
        scale: Scale,
        temperament: Temperament,
        seed: u64,
    ) -> Result<Self, String> {
        if runtime.simulation().tick != 0
            || eco.tick() != 0
            || !runtime.settled()
            || runtime.latched()
        {
            return Err("continuous session requires fresh settled clocks".into());
        }
        if temperament.goal_tolerance.to_bits() != runtime.goal_tolerance().to_bits() {
            return Err("per-goal tolerance not certified".into());
        }
        // Same certified profile contract as BrainHost.
        runtime.set_pace(MotorPace::Run)?;
        runtime.set_pace(MotorPace::Walk)?;
        runtime.issue(FreeCommand::Hold)?;
        habitat_from_continuous(runtime.world(), scale)?;
        let brain = SpatialBrain::new(temperament, seed, canonical_reach())?;
        Ok(Self {
            runtime,
            brain,
            eco,
            scale,
            feedback: Feedback {
                stopped: true,
                ..Feedback::default()
            },
            active: Goal::Hold,
            failed: false,
        })
    }
    pub fn runtime(&self) -> &FreeRuntime {
        &self.runtime
    }
    pub fn brain(&self) -> &SpatialBrain {
        &self.brain
    }
    pub fn ecology(&self) -> &Eco {
        &self.eco
    }
    /// Controlled setup of drives without exposing the brain's tick or ACK.
    pub fn drives_mut(&mut self) -> &mut Drives {
        &mut self.brain.drives
    }
    pub fn pose(&self) -> Pose {
        let body = self.runtime.simulation().body;
        Pose {
            center: body.pos.into(),
            heading: body.heading,
            speed: body.vel,
            eyes: self.runtime.eyes_position().into(),
            mouth: self.runtime.mouth_position().into(),
        }
    }
    pub fn resume_spatial(&mut self) -> Result<(), String> {
        if self.failed {
            return Err("continuous session halted after failure".into());
        }
        self.runtime.resume(FreeCommand::Hold)?;
        self.active = Goal::Hold;
        self.feedback.blocked = false;
        self.feedback.arrived = false;
        self.feedback.stopped = true;
        Ok(())
    }
    fn issue(&mut self, goal: &Goal, pose: Pose) -> Result<(), String> {
        if self.runtime.latched() {
            // Hold remains latched until explicit settled recovery.
            return Ok(());
        }
        let command = match goal {
            Goal::Hold => FreeCommand::Hold,
            Goal::Face { target } => {
                let delta = target.vec() - pose.center.vec();
                if delta.len() <= 1e-9 {
                    FreeCommand::Hold
                } else {
                    FreeCommand::Face {
                        heading: delta.angle(),
                    }
                }
            }
            Goal::GoToPoint { target, tol, pace } => {
                self.runtime.set_pace(match pace {
                    Pace::Creep => MotorPace::Creep,
                    Pace::Walk => MotorPace::Walk,
                    Pace::Run => MotorPace::Run,
                })?;
                FreeCommand::GoTo {
                    target: target.vec(),
                    tolerance: *tol,
                }
            }
            Goal::GoTo { .. } | Goal::Follow { .. } => {
                return Err("legacy rail goal in continuous session".into());
            }
        };
        self.runtime.issue(command)?;
        self.active = goal.clone();
        Ok(())
    }
    /// Desktop window changes are intentionally ignored. They are neither
    /// mechanical inputs nor sensory stimuli in this topology.
    pub fn tick(
        &mut self,
        external: &[ScreenStimulus],
        _changes: &[ScreenWorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
    ) -> Result<ContinuousTick, String> {
        if self.failed {
            return Err("continuous session halted after failure".into());
        }
        let result = self.tick_inner(external, hour, quiet, urgent);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn tick_inner(
        &mut self,
        external: &[ScreenStimulus],
        hour: u8,
        quiet: bool,
        urgent: bool,
    ) -> Result<ContinuousTick, String> {
        let tick = self.runtime.simulation().tick;
        if self.eco.tick() != tick
            || hour >= 24
            || external
                .iter()
                .any(|s| s.id >= FIRST_PREY_ID || s.kind.prey() || s.kind == Kind::World)
        {
            return Err("invalid continuous tick or external stimulus".into());
        }
        let habitat = habitat_from_continuous(self.runtime.world(), self.scale)?;
        let spider = spider_from_free(&self.runtime, self.scale)?;
        let pose = self.pose();
        let mut events = self.eco.advance(&habitat, spider)?;
        let mut stimuli = external.to_vec();
        stimuli.extend(self.eco.prey().iter().map(|p| prey_stimulus(&self.eco, p)));
        let stimuli = stimuli
            .iter()
            .map(|s| s.to_canon(self.scale).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let acknowledged = self.feedback.captured;
        let mut percept = Percept {
            tick,
            hour,
            body: pose,
            stimuli,
            candidates: Vec::new(),
            feedback: self.feedback.clone(),
            urgent,
            quiet,
        };
        let visible = self.brain.perceive(&percept);
        let committed_escape = if self.brain.action == Action::Flee {
            match &self.active {
                Goal::GoToPoint { target, .. } => Some(target.vec()),
                _ => None,
            }
        } else {
            None
        };
        percept.candidates =
            spatial_candidates(self.runtime.world(), pose, &visible, committed_escape);
        let decision = self
            .brain
            .tick_with_capture_permission(&percept, !self.runtime.latched())?;
        self.issue(&decision.goal, pose)?;
        let motor = self.runtime.tick()?;
        if motor.frame.tick != tick + 1 || self.eco.tick() != tick + 1 {
            return Err("continuous clocks diverged".into());
        }
        let mut confirmed = None;
        let mut rejected = None;
        let mut evidence = None;
        if let Some(id) = decision.capture {
            let cfg = self.brain.temperament();
            let radius_px = self
                .scale
                .linear_to_screen(cfg.capture_radius * canonical_reach())
                .map_err(|e| e.to_string())?;
            let max_size_px = self
                .scale
                .linear_to_screen(cfg.max_prey_ratio * canonical_reach())
                .map_err(|e| e.to_string())?;
            // Same pre-motor mouth and post-ecology prey used by perception.
            // The sole authority for removal is still Eco::capture.
            let proof = self
                .eco
                .prey()
                .iter()
                .find(|p| p.id == id)
                .map(|p| CaptureEvidence {
                    kind: p.kind,
                    distance_px: p.pos.distance(spider.mouth),
                    radius_px,
                    size_px: p.size_px,
                    max_size_px,
                    landed: p.landed(),
                });
            let event = if self.runtime.latched() {
                None
            } else {
                self.eco.capture(CaptureQuery {
                    id,
                    mouth: spider.mouth,
                    radius_px,
                    max_size_px,
                })
            };
            if let Some(event) = event {
                evidence = Some(proof.ok_or("capture without evidence")?);
                events.push(event);
                confirmed = Some(id);
            }
            if confirmed.is_none() {
                rejected = Some(id);
            }
        }
        self.feedback = Feedback {
            stopped: self.runtime.settled(),
            arrived: motor.arrived && !matches!(self.active, Goal::Hold),
            blocked: self.runtime.latched(),
            support_released: false,
            captured: confirmed,
        };
        Ok(ContinuousTick {
            decision,
            motor,
            feedback: self.feedback.clone(),
            events,
            confirmed,
            acknowledged,
            rejected,
            evidence,
        })
    }
}
