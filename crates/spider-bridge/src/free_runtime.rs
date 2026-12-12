//! H1.2: standalone continuous ground runtime. Legacy hosts stay unchanged.
use crate::{
    compact::{load_candidate, CANDIDATES},
    envelope::Envelope,
    invariants::check_envelope_frame,
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{check_body_clearance, Frame3D, Shadow3D},
    Body, BodyLimits, FrameReport, Simulation, Vec2,
};
use spider_runtime::{
    running_config, transaction::TickDisposition, MarginGuard, MarginStats, Pace,
};
use spider_world::{
    calculate_r_max,
    continuous::ContinuousWorld,
    free_navigation::{free_intent_in_world, FreeCommand},
    invariants::stance_anchor_is_valid,
    motor::{MotorController, MotorIntent, MotorPhase},
    NavConfig,
};
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FreeStats {
    pub requested: u64,
    pub brakes: u64,
    pub held: u64,
    pub rejected: u64,
}

pub struct FreeTick {
    pub frame: FrameReport,
    pub spatial: Frame3D,
    pub disposition: TickDisposition,
    pub requested: MotorIntent,
    pub applied: MotorIntent,
    pub arrived: bool,
}

/// Own all mutable mechanical state so rejected candidates cannot publish a
/// partial tick. No World, Navigator, graph, or desktop events are required.
#[derive(Clone)]
pub struct FreeRuntime {
    world: ContinuousWorld,
    sim: Simulation,
    motor: MotorController,
    guard: MarginGuard,
    shadow: Shadow3D,
    limits: AuditLimits,
    envelope: Envelope,
    audit: Audit,
    config: NavConfig,
    run_config: Option<NavConfig>,
    pace: Pace,
    command: FreeCommand,
    last: FrameReport,
    pose: Frame3D,
    latched: bool,
    stats: FreeStats,
}

impl FreeRuntime {
    pub fn new(
        world: ContinuousWorld,
        species: &CanonicalSpecies,
        body: Body,
        anatomy: &Path,
        limits: AuditLimits,
    ) -> Result<Self, String> {
        let loaded = species.loaded();
        let config = loaded.nav.clone();
        let extent = species.envelope().extent();
        if world.envelope().foot_reach() < calculate_r_max(&loaded.gait.legs)
            || world.envelope().margin() < extent
            || !world.contains_center(body.pos)
            || body.vel != 0.0
            || body.omega != 0.0
            || !body.heading.is_finite()
        {
            return Err("invalid initial continuous body or species envelope".into());
        }
        let sim = Simulation::new(
            body,
            BodyLimits {
                max_accel: config.max_accel,
                max_decel: config.max_decel,
                max_omega: config.max_omega,
            },
            loaded.gait.clone(),
            1.0 / 60.0,
        )?;
        let motor = MotorController::new(config.motor.clone().ok_or("missing motor")?, &sim)?;
        let run_config = running_config(&config, &sim);
        let mut shadow = load_candidate(species, anatomy, limits, Some(CANDIDATES[0]))?;
        let last = sim.clone().initial_frame()?;
        MarginGuard::validate_continuous(&sim, &last, &world)?;
        check_envelope_frame(species.envelope(), &last)?;
        let pose = shadow.observe(&last, sim.dt, Vec2::ZERO)?;
        validate_spatial(&pose, world, limits, sim.dt)?;
        // Match B6: initial posture is a separate gate, not an active tick.
        Ok(Self {
            world,
            sim,
            motor,
            guard: MarginGuard::default(),
            shadow,
            limits,
            envelope: species.envelope().clone(),
            audit: Audit::default(),
            config,
            run_config,
            pace: Pace::Walk,
            command: FreeCommand::Hold,
            last,
            pose,
            latched: false,
            stats: FreeStats::default(),
        })
    }

    pub fn simulation(&self) -> &Simulation {
        &self.sim
    }
    /// Canonical ground projection of the actual species mouth anchor.
    pub fn mouth_position(&self) -> Vec2 {
        let body = self.sim.body;
        let (x, y) = self.envelope.anchors.mouth;
        body.pos + Vec2::new(x, y).rotate(body.heading)
    }
    pub fn eyes_position(&self) -> Vec2 {
        let body = self.sim.body;
        let (x, y) = self.envelope.anchors.eyes;
        body.pos + Vec2::new(x, y).rotate(body.heading)
    }
    pub fn goal_tolerance(&self) -> f64 {
        self.config.goal_tolerance
    }
    pub fn world(&self) -> ContinuousWorld {
        self.world
    }
    pub fn pose(&self) -> &Frame3D {
        &self.pose
    }
    pub fn audit(&self) -> &Audit {
        &self.audit
    }
    pub fn stats(&self) -> FreeStats {
        self.stats
    }
    pub fn margin_stats(&self) -> MarginStats {
        self.guard.stats()
    }
    pub fn latched(&self) -> bool {
        self.latched
    }
    pub fn settled(&self) -> bool {
        self.motor.phase() == MotorPhase::Walking
            && self.sim.body.vel.abs() < 1e-8
            && self.sim.body.omega.abs() < 1e-8
            && self.sim.turn_entry().settled
    }

    pub fn set_pace(&mut self, pace: Pace) -> Result<(), String> {
        if pace == Pace::Run && self.run_config.is_none() {
            return Err("Run requires the existing generic 60 Hz profile".into());
        }
        self.pace = pace;
        Ok(())
    }

    /// Retarget without resetting gait, clock or motor phase.
    pub fn issue(&mut self, command: FreeCommand) -> Result<(), String> {
        if self.latched {
            return Err("free runtime held; settle and explicitly resume".into());
        }
        command.validate(self.world)?;
        self.command = command;
        Ok(())
    }

    /// Explicit replacement after a rejected command, from the actual stopped pose.
    pub fn resume(&mut self, command: FreeCommand) -> Result<(), String> {
        if !self.latched || !self.settled() {
            return Err("free runtime not in settled hold".into());
        }
        command.validate(self.world)?;
        self.command = command;
        self.latched = false;
        Ok(())
    }

    fn active_config(&self) -> NavConfig {
        let mut cfg = if self.pace == Pace::Run {
            self.run_config.as_ref().unwrap_or(&self.config).clone()
        } else {
            self.config.clone()
        };
        if self.pace == Pace::Creep {
            cfg.v_cruise = cfg.v_cruise.min(15.0);
        }
        cfg
    }

    fn preview(&self, intent: MotorIntent) -> Result<(Self, MotorIntent, Vec<String>), String> {
        let mut next = self.clone();
        let (frame, applied, rejections) = next.guard.step_continuous_detailed(
            &mut next.sim,
            &mut next.motor,
            intent,
            &next.world,
        )?;
        if frame.tick != self.sim.tick + 1 || frame.legs.len() != self.last.legs.len() {
            return Err("free tick clock or leg count mismatch".into());
        }
        for leg in &frame.legs {
            let old = self
                .last
                .legs
                .iter()
                .find(|old| old.name == leg.name)
                .ok_or("missing leg")?;
            if !stance_anchor_is_valid(
                old.foot_world,
                old.stance,
                leg.foot_world,
                leg.stance,
                Vec2::ZERO,
            ) {
                return Err(format!("free stance slip {}", leg.name));
            }
        }
        check_envelope_frame(&next.envelope, &frame)?;
        let pose = next.shadow.observe(&frame, next.sim.dt, Vec2::ZERO)?;
        validate_spatial(&pose, next.world, next.limits, next.sim.dt)?;
        next.audit
            .observe(&pose, next.limits, next.sim.dt, &mut std::io::sink())?;
        next.last = frame;
        next.pose = pose;
        Ok((next, applied, rejections))
    }

    pub fn tick(&mut self) -> Result<FreeTick, String> {
        let cfg = self.active_config();
        let requested = if self.latched {
            MotorIntent::Stop
        } else {
            free_intent_in_world(
                self.command,
                self.sim.body,
                self.sim.dt,
                &cfg,
                matches!(
                    self.motor.phase(),
                    MotorPhase::PrepareTurn | MotorPhase::Turning
                ),
                self.world,
            )?
        };
        let candidate = self.preview(requested);
        let (mut next, applied, disposition) = match candidate {
            Ok((next, applied, _)) if self.latched => (next, applied, TickDisposition::Held),
            Ok((next, applied, rejections))
                if applied == MotorIntent::Stop && requested != MotorIntent::Stop =>
            {
                (
                    next,
                    applied,
                    TickDisposition::Brake {
                        rejected: format!("planar reserve selected Stop: {rejections:?}"),
                    },
                )
            }
            Ok((next, applied, _)) => (next, applied, TickDisposition::Requested),
            Err(rejected) if !self.latched && requested != MotorIntent::Stop => {
                match self.preview(MotorIntent::Stop) {
                    Ok((next, applied, _)) => (next, applied, TickDisposition::Brake { rejected }),
                    Err(brake) => {
                        self.stats.rejected += 1;
                        return Err(format!("requested: {rejected}; brake: {brake}"));
                    }
                }
            }
            Err(error) => {
                self.stats.rejected += 1;
                return Err(error);
            }
        };
        match &disposition {
            TickDisposition::Requested => next.stats.requested += 1,
            TickDisposition::Brake { .. } => {
                next.latched = true;
                next.stats.brakes += 1;
            }
            TickDisposition::Held => next.stats.held += 1,
        }
        let arrived = !next.latched && next.command.arrived(next.sim.body, next.settled(), &cfg);
        let result = FreeTick {
            frame: next.last.clone(),
            spatial: next.pose.clone(),
            disposition,
            requested,
            applied,
            arrived,
        };
        *self = next;
        Ok(result)
    }
}

fn validate_spatial(
    pose: &Frame3D,
    world: ContinuousWorld,
    limits: AuditLimits,
    dt: f64,
) -> Result<(), String> {
    let mut audit = Audit::default();
    let mut evidence = Vec::new();
    audit.observe(pose, limits, dt, &mut evidence)?;
    if !audit.passed() {
        return Err(format!(
            "free spatial tick {}: {}",
            pose.tick,
            String::from_utf8_lossy(&evidence)
        ));
    }
    check_body_clearance(pose)?;
    // The B6 posture gate is retained; additionally require all actual
    // projected seven-segment capsules to fit the continuous physical screen.
    for leg in &pose.legs {
        let geometry = leg
            .geometry
            .as_ref()
            .map_err(|e| format!("free IK: {e:?}"))?;
        for (i, pair) in geometry.joints.windows(2).enumerate() {
            let a = Vec2::new(pair[0].x, pair[0].y);
            let b = Vec2::new(pair[1].x, pair[1].y);
            if !world.contains_capsule(a, b, leg.anatomy.radii[i]) {
                return Err(format!("free capsule outside screen {}:{i}", leg.name));
            }
        }
    }
    Ok(())
}
