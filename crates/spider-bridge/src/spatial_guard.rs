//! Experimental one-tick preflight for the standalone motor. No navigation,
//! support transport, or automatic integration with Runtime at this stage.
use crate::spatial_audit::{Audit, AuditLimits};
use spider_core::{
    biomechanics::{Frame3D, Shadow3D},
    FrameReport, Simulation, Vec2,
};
use spider_world::motor::{MotorController, MotorIntent};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition {
    Requested,
    Brake { rejected: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct GuardedFrame {
    pub planar: FrameReport,
    pub spatial: Frame3D,
    pub disposition: Disposition,
}

struct Candidate {
    simulation: Simulation,
    motor: MotorController,
    observer: Shadow3D,
    planar: FrameReport,
    spatial: Frame3D,
}

fn preview(
    simulation: &Simulation,
    motor: &MotorController,
    observer: &Shadow3D,
    intent: MotorIntent,
    limits: AuditLimits,
) -> Result<Candidate, String> {
    let mut simulation = simulation.clone();
    let mut motor = motor.clone();
    let mut observer = observer.clone();
    let planar = motor.step(&mut simulation, intent)?;
    if !planar.violations.is_empty() {
        return Err(format!(
            "planar tick {}: {:?}",
            planar.tick, planar.violations
        ));
    }
    let spatial = observer.observe(&planar, simulation.dt, Vec2::ZERO)?;
    let mut audit = Audit::default();
    let mut evidence = Vec::new();
    audit.observe(&spatial, limits, simulation.dt, &mut evidence)?;
    if !audit.passed() {
        return Err(format!(
            "spatial tick {}: {}",
            planar.tick,
            String::from_utf8_lossy(&evidence)
        ));
    }
    Ok(Candidate {
        simulation,
        motor,
        observer,
        planar,
        spatial,
    })
}

/// Commit exactly one successful tick. On failure of the requested command,
/// test Stop from the ORIGINAL state. If both fail, leave all three states
/// unchanged. Stop is a braking request, not an instantaneous velocity reset.
/// Caller owns recovery/timeout policy. Use an already initialized observer.
pub fn guarded_step(
    simulation: &mut Simulation,
    motor: &mut MotorController,
    observer: &mut Shadow3D,
    intent: MotorIntent,
    limits: AuditLimits,
) -> Result<GuardedFrame, String> {
    let (chosen, disposition) = match preview(simulation, motor, observer, intent, limits) {
        Ok(candidate) => (candidate, Disposition::Requested),
        Err(rejected) => {
            if matches!(intent, MotorIntent::Stop) {
                return Err(rejected);
            }
            let brake = preview(simulation, motor, observer, MotorIntent::Stop, limits)
                .map_err(|error| format!("requested: {rejected}; brake: {error}"))?;
            (brake, Disposition::Brake { rejected })
        }
    };
    *simulation = chosen.simulation;
    *motor = chosen.motor;
    *observer = chosen.observer;
    Ok(GuardedFrame {
        planar: chosen.planar,
        spatial: chosen.spatial,
        disposition,
    })
}
