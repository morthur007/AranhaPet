//! H1.2: spatial objectives -> motor requests, without rails or window state.
use crate::{continuous::ContinuousWorld, geometry::wrap_pi, motor::MotorIntent, NavConfig};
use spider_core::{Body, Vec2};

const GOTO_HEADING_BAND: f64 = 0.02;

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
                // GoTo is a positional task, not a precision Face. Finish the
                // real turn recovery within the same band used for launching
                // from rest; do not keep requesting tiny terminal yaw ticks.
                if turning && error.abs() <= GOTO_HEADING_BAND {
                    MotorIntent::Stop
                } else if turning
                    || error.abs() > 0.25
                    || (body.vel.abs() < 1e-8 && error.abs() > GOTO_HEADING_BAND)
                {
                    turn(error)
                } else {
                    // Reserve half the tolerance and one tick of travel. The
                    // subsequent mechanical Stop preflight is authoritative.
                    let remaining = (distance - tolerance * 0.5).max(0.0);
                    let a = config.deceleration();
                    let braking_cap = (2.0 * a * remaining).sqrt() - a * dt;
                    let speed = braking_cap.max(0.0).min(config.v_cruise) * error.cos().max(0.0);
                    // For tiny nonzero tolerances the conservative cap can
                    // vanish. Request a bounded crawl to avoid a dead zone.
                    let speed = speed.max((remaining / dt).min(config.max_accel * dt));
                    walk(speed, 2.0 * error)
                }
            }
        }
    })
}

// Conservative center-only preview of a walking tick followed by braking.
// Body::update translates using the OLD heading, then updates yaw. A Stop
// thereafter decelerates before translating, so v^2/(2a) bounds its discrete
// tail from above. Cover the guard's lower-yaw alternatives as well, since
// their stopping directions can differ from the requested direction.
fn walk_has_stop_room(
    world: ContinuousWorld,
    body: Body,
    dt: f64,
    config: &NavConfig,
    speed: f64,
    omega: f64,
) -> bool {
    let mut next = body;
    let limits = spider_core::BodyLimits {
        max_accel: config.max_accel,
        max_decel: config.max_decel,
        max_omega: config.max_omega,
    };
    if next.update(speed, 0.0, dt, limits).is_err() {
        return false;
    }
    let v = next.vel;
    let step = Vec2::from_angle(body.heading) * (v * dt);
    let tail_distance = v * v.abs() / (2.0 * config.deceleration());
    [0.0, omega * 0.5, omega].into_iter().all(|yaw| {
        let tail = Vec2::from_angle(body.heading + yaw * dt) * tail_distance;
        // Independent axis extrema also cover smaller nonnegative speed
        // alternatives (including a one-tick change of direction of an axis).
        let lo = Vec2::new(
            step.x.min(0.0) + tail.x.min(0.0),
            step.y.min(0.0) + tail.y.min(0.0),
        );
        let hi = Vec2::new(
            step.x.max(0.0) + tail.x.max(0.0),
            step.y.max(0.0) + tail.y.max(0.0),
        );
        world.contains_center(body.pos + lo) && world.contains_center(body.pos + hi)
    })
}

/// Proactively brake a positional goal when its next walking tick would
/// consume the room needed for a Stop. This is navigation policy only:
/// MarginGuard still previews the actual motor and complete sampled Stop tail.
/// Diagnostic Steer, exact Face and explicit Hold retain their contracts.
pub fn free_intent_in_world(
    command: FreeCommand,
    body: Body,
    dt: f64,
    config: &NavConfig,
    turning: bool,
    world: ContinuousWorld,
) -> Result<MotorIntent, String> {
    let requested = free_intent(command, body, dt, config, turning)?;
    let FreeCommand::GoTo { target, tolerance } = command else {
        return Ok(requested);
    };
    let delta = target - body.pos;
    if delta.len() <= tolerance {
        return Ok(requested);
    }
    if !config.max_accel.is_finite() || config.max_accel <= 0.0 {
        return Err("invalid free navigation acceleration".into());
    }
    // When a turn is about to finish, check the prospective launch too.
    // If a small residual bearing points out of the domain, finish aligning
    // before leaving the turning mode; avoid Stop/Turn oscillation at a wall.
    let launch = if turning && requested == MotorIntent::Stop {
        free_intent(command, body, dt, config, false)?
    } else {
        requested
    };
    let MotorIntent::Walk { v, omega } = launch else {
        return Ok(requested);
    };
    if walk_has_stop_room(world, body, dt, config, v, omega) {
        return Ok(requested);
    }
    if body.vel.abs() >= 1e-8 {
        return Ok(MotorIntent::Stop);
    }
    // The valid target is inside the convex safe rectangle. At rest, turn
    // toward it instead of repeatedly issuing an outward walking request.
    // Reuse Face's exact angular controller only for this boundary case.
    free_intent(
        FreeCommand::Face {
            heading: delta.angle(),
        },
        body,
        dt,
        config,
        turning,
    )
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use crate::{calculate_r_max, continuous::ScreenEnvelope, load_species, yaw::YawCell, Rect};
    use std::path::Path;

    fn fixture() -> (ContinuousWorld, NavConfig) {
        let species =
            load_species(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron"))
                .unwrap();
        let world = ContinuousWorld::new(
            Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
            ScreenEnvelope::new(calculate_r_max(&species.gait.legs), 110.0, 10.0).unwrap(),
        )
        .unwrap();
        let mut cfg = species.nav;
        cfg.v_cruise = 200.0;
        cfg.motor.as_mut().unwrap().max_stationary_omega = 0.20;
        for speed in [60.0, 80.0, 100.0, 130.0, 160.0, 200.0] {
            cfg.yaw_table.as_mut().unwrap().moving.push(YawCell {
                speed,
                cw: 0.12,
                ccw: 0.12,
            });
        }
        cfg.validate().unwrap();
        (world, cfg)
    }

    #[test]
    fn h15_generic_brakes_before_consuming_boundary_reserve() {
        let (world, cfg) = fixture();
        // Last committed body before the rejected tick in the seed-17 soak.
        let mut body = Body::new(
            Vec2::new(713.4856029386146, 280.98897793619676),
            -0.16633016799453626,
        );
        body.vel = 46.74927431629024;
        let command = FreeCommand::GoTo {
            target: Vec2::new(802.6711266757394, 288.11880923781433),
            tolerance: 6.0,
        };
        assert!(matches!(
            free_intent(command, body, 1.0 / 60.0, &cfg, false).unwrap(),
            MotorIntent::Walk { .. }
        ));
        assert_eq!(
            free_intent_in_world(command, body, 1.0 / 60.0, &cfg, false, world).unwrap(),
            MotorIntent::Stop
        );
        // Interior analogue does not trigger the boundary policy.
        body.pos.y += 400.0;
        let command = FreeCommand::GoTo {
            target: Vec2::new(802.6711266757394, 688.1188092378143),
            tolerance: 6.0,
        };
        assert!(matches!(
            free_intent_in_world(command, body, 1.0 / 60.0, &cfg, false, world).unwrap(),
            MotorIntent::Walk { .. }
        ));
    }

    #[test]
    fn h15_shy_finishes_goto_turn_but_face_keeps_precision() {
        let (world, cfg) = fixture();
        let mut body = Body::new(
            Vec2::new(1920.2288331163422, 1282.163538891215),
            0.37883080317117573,
        );
        body.omega = -0.05;
        let target = Vec2::new(2102.890151806227, 1352.0161622505225);
        let command = FreeCommand::GoTo {
            target,
            tolerance: 6.0,
        };
        assert_eq!(
            free_intent_in_world(command, body, 1.0 / 60.0, &cfg, true, world).unwrap(),
            MotorIntent::Stop
        );
        let face = FreeCommand::Face {
            heading: (target - body.pos).angle(),
        };
        assert!(matches!(
            free_intent_in_world(face, body, 1.0 / 60.0, &cfg, true, world).unwrap(),
            MotorIntent::Turn { .. }
        ));
        assert!(!command.arrived(body, true, &cfg));
    }

    #[test]
    fn tangent_near_boundary_preserves_realignment_and_diagnostic_steer() {
        let (world, cfg) = fixture();
        let body = Body::new(Vec2::new(800.0, 280.0001), -0.01);
        let target = Vec2::new(950.0, 280.0);
        let command = FreeCommand::GoTo {
            target,
            tolerance: 6.0,
        };
        for turning in [false, true] {
            assert!(matches!(
                free_intent_in_world(command, body, 1.0 / 60.0, &cfg, turning, world).unwrap(),
                MotorIntent::Turn { omega } if omega > 0.0
            ));
        }
        let steer = FreeCommand::Steer {
            speed: 45.0,
            omega: 0.0,
        };
        assert_eq!(
            free_intent_in_world(steer, body, 1.0 / 60.0, &cfg, false, world).unwrap(),
            free_intent(steer, body, 1.0 / 60.0, &cfg, false).unwrap()
        );
    }
}
