//! H1.2: spatial objectives -> motor requests, without rails or window state.
use crate::{continuous::ContinuousWorld, geometry::wrap_pi, motor::MotorIntent, NavConfig};
use spider_core::{Body, Vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FreeCommand {
    Hold,
    GoTo {
        target: Vec2,
        tolerance: f64,
    },
    Face {
        heading: f64,
    },
    /// Diagnostic curved motion; speed is a request, not a body assignment.
    Steer {
        speed: f64,
        omega: f64,
    },
}

impl FreeCommand {
    pub fn validate(self, world: ContinuousWorld) -> Result<(), String> {
        match self {
            Self::Hold => Ok(()),
            Self::GoTo { target, tolerance }
                if world.contains_center(target) && tolerance.is_finite() && tolerance > 0.0 =>
            {
                Ok(())
            }
            Self::Face { heading } if heading.is_finite() => Ok(()),
            Self::Steer { speed, omega }
                if speed.is_finite() && speed >= 0.0 && omega.is_finite() =>
            {
                Ok(())
            }
            _ => Err("invalid free navigation command".into()),
        }
    }

    /// Goal completion is evaluated against the committed, settled motor state.
    pub fn arrived(self, body: Body, settled: bool, config: &NavConfig) -> bool {
        if !settled {
            return false;
        }
        match self {
            Self::Hold => true,
            Self::GoTo { target, tolerance } => body.pos.dist(target) <= tolerance,
            Self::Face { heading } => config.motor.as_ref().is_some_and(|motor| {
                wrap_pi(heading - body.heading).abs() <= motor.alignment_tolerance_rad
            }),
            Self::Steer { .. } => false,
        }
    }
}

/// Pure controller. No navigation command modifies body or foot positions.
/// Large bearing changes use the persistent rotational motor. Small errors
/// use the measured directional yaw table and the host's 0.12 rad/s governor.
/// The velocity cap anticipates braking; actual Stop tails are checked by the
/// runtime, not by this approximate geometric controller.
pub fn free_intent(
    command: FreeCommand,
    body: Body,
    dt: f64,
    config: &NavConfig,
    turning: bool,
) -> Result<MotorIntent, String> {
    let motor = config
        .motor
        .as_ref()
        .ok_or("free navigation requires motor")?;
    let yaw = config
        .yaw_table
        .as_ref()
        .ok_or("free navigation requires yaw table")?;
    if !body.pos.is_finite()
        || !body.heading.is_finite()
        || !body.vel.is_finite()
        || !dt.is_finite()
        || dt <= 0.0
    {
        return Err("invalid free navigation state".into());
    }
    let turn = |error: f64| {
        if error.abs() <= motor.alignment_tolerance_rad {
            MotorIntent::Stop
        } else {
            MotorIntent::Turn {
                omega: (error / dt).clamp(-motor.max_stationary_omega, motor.max_stationary_omega),
            }
        }
    };
    let walk = |speed: f64, omega: f64| {
        let limit = yaw.moving_limit(body.vel.abs(), omega).min(0.12);
        MotorIntent::Walk {
            v: speed.clamp(0.0, config.v_cruise),
            omega: omega.clamp(-limit, limit),
        }
    };
    Ok(match command {
        FreeCommand::Hold => MotorIntent::Stop,
        FreeCommand::Face { heading } => turn(wrap_pi(heading - body.heading)),
        FreeCommand::Steer { speed, omega } => {
            if speed == 0.0 {
                MotorIntent::Stop
            } else {
                walk(speed, omega)
            }
        }
        FreeCommand::GoTo { target, tolerance } => {
            let delta = target - body.pos;
            let distance = delta.len();
            if distance <= tolerance {
                MotorIntent::Stop
            } else {
                let error = wrap_pi(delta.angle() - body.heading);
                // Retain rotational intent until aligned, including preparation.
                // Starting from rest never relies on a tiny moving-yaw cell.
                if turning || error.abs() > 0.25 || (body.vel.abs() < 1e-8 && error.abs() > 0.02) {
                    turn(error)
                } else {
                    // Reserve half the tolerance and one tick of travel. The
                    // subsequent mechanical Stop preflight is authoritative.
                    let remaining = (distance - tolerance * 0.5).max(0.0);
                    let a = config.max_accel;
                    let braking_cap = (2.0 * a * remaining).sqrt() - a * dt;
                    let speed = braking_cap.max(0.0).min(config.v_cruise) * error.cos().max(0.0);
                    // For tiny nonzero tolerances the conservative cap can
                    // vanish. Request a bounded crawl to avoid a dead zone.
                    let speed = speed.max((remaining / dt).min(a * dt));
                    walk(speed, 2.0 * error)
                }
            }
        }
    })
}
