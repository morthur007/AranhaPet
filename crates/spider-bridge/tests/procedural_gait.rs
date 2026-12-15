use spider_bridge::procedural_gait::{GroundCommand, ProceduralGait, Species, DT};
use spider_core::Vec2;
use std::path::Path;

fn gait(species: Species) -> ProceduralGait {
    ProceduralGait::load(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
        species,
    )
    .expect("existing anatomical rig")
}

#[test]
fn ground_maneuvers_for_every_rig() {
    for species in Species::ALL {
        let mut motor = gait(species);
        let speed = motor.profile().max_speed;
        let turn = motor.profile().max_yaw;
        let groups = motor
            .rig()
            .legs
            .iter()
            .map(|leg| leg.planar.group.clone())
            .collect::<Vec<_>>();
        for (x, y, yaw, throttle) in [
            (1.0, 0.0, 0.0, 0.1),
            (-1.0, 0.0, 0.0, 0.6),
            (0.0, 1.0, 0.0, 0.7),
            (0.6, -0.8, 0.0, 0.7),
            (0.0, 0.0, 1.0, 1.0),
            (0.0, 0.0, -1.0, 1.0),
            (0.8, 0.6, 0.6, 0.8),
            (1.0, 0.0, 0.0, 1.0),
        ] {
            motor.reset();
            let command = GroundCommand {
                velocity: Vec2::new(x, y) * (speed * throttle),
                yaw_rate: yaw * turn,
            };
            let mut last = motor.frame().clone();
            for _ in 0..300 {
                let frame = motor.step(command).expect("valid locomotion");
                assert!(frame.issues.is_empty());
                let mut swing_group = None;
                for (i, (a, b)) in last.legs.iter().zip(&frame.legs).enumerate() {
                    if a.stance {
                        assert_eq!(a.target, b.target, "{species:?} sliding {}", a.name);
                    }
                    if !b.stance {
                        let current = &groups[i];
                        assert_eq!(*swing_group.get_or_insert(current), current);
                    }
                    let geometry = b.geometry.as_ref().expect("solved seven-segment chain");
                    assert!(geometry.joints[7].dist(b.target) < 1e-7);
                    assert!(geometry.joints.iter().all(|joint| joint.z >= -1e-8));
                    for (segment, length) in geometry.joints.windows(2).zip(b.anatomy.lengths) {
                        assert!((segment[0].dist(segment[1]) - length).abs() < 1e-6);
                    }
                }
                last = frame.clone();
            }
            let displacement = last.body.origin.xy();
            assert!(
                displacement.dist(command.velocity * (300.0 * DT))
                    <= command.velocity.len() * 300.0 * DT * 0.45 + 1e-8,
                "{species:?} command {command:?}, actual {displacement:?}"
            );
            assert!(
                (last.body.yaw - command.yaw_rate * 300.0 * DT).abs()
                    <= command.yaw_rate.abs() * 300.0 * DT * 0.45 + 1e-8
            );
            for _ in 0..240 {
                motor.step(GroundCommand::default()).expect("brake");
            }
            let stopped = motor.frame().clone();
            let after = motor.step(GroundCommand::default()).expect("hold");
            assert_eq!(after.body.origin.xy(), stopped.body.origin.xy());
            assert_eq!(after.body.yaw, stopped.body.yaw);
            for (old, new) in stopped.legs.iter().zip(&after.legs) {
                assert_eq!(old.target, new.target);
                assert!(new.stance);
            }
            for _ in 0..120 {
                motor.step(command).expect("restart");
            }
            assert!(
                motor
                    .frame()
                    .body
                    .origin
                    .xy()
                    .dist(stopped.body.origin.xy())
                    > 1e-6
                    || (motor.frame().body.yaw - stopped.body.yaw).abs() > 1e-6
            );
        }
    }
}

#[test]
fn abrupt_transitions_and_combined_commands_keep_valid_geometry() {
    for species in Species::ALL {
        let mut motor = gait(species);
        let profile = motor.profile();
        let mut seed = 23_u64;
        let mut signed = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            f64::from((seed >> 32) as u32) / f64::from(u32::MAX) * 2.0 - 1.0
        };
        let mut command = GroundCommand::default();
        for i in 0..10_000 {
            if i % 37 == 0 {
                command = if i % 5 == 0 {
                    GroundCommand::default()
                } else {
                    GroundCommand {
                        velocity: Vec2::new(signed(), signed()) * profile.max_speed,
                        yaw_rate: signed() * profile.max_yaw,
                    }
                };
            }
            let speed = motor.actual().velocity;
            let frame = motor
                .step(command)
                .unwrap_or_else(|e| panic!("{command:?}: {e}"));
            assert!(frame.min_reach_margin.is_some_and(|gap| gap > 0.0));
            assert!(frame.min_capsule_clearance.is_some_and(|gap| gap > 0.0));
            assert!(frame.max_segment_delta_rad < 0.6);
            assert!(speed.len() <= profile.max_speed + 1e-8);
        }
        let before = motor.frame().tick;
        assert!(motor
            .step(GroundCommand {
                velocity: Vec2::new(f64::NAN, 0.0),
                yaw_rate: 0.0
            })
            .is_err());
        assert_eq!(motor.frame().tick, before);
    }
}

#[test]
fn forward_swing_length_only_shortens_in_creep() {
    for (species, (minimum_at_full_speed, minimum_relative)) in
        Species::ALL
            .into_iter()
            .zip([(33.0, 19.0), (50.0, 28.0), (65.0, 42.0)])
    {
        let mut motor = gait(species);
        let mut strides = Vec::new();
        let mut relative = 0.0;
        for throttle in [0.08, 0.25, 0.5, 0.75, 1.0] {
            motor.reset();
            let speed = motor.profile().max_speed * throttle;
            let command = GroundCommand {
                velocity: Vec2::new(speed, 0.0),
                yaw_rate: 0.0,
            };
            let mut distance = 0.0;
            let mut landings = 0;
            let mut start_x = 0.0;
            let mut lift_off = [0.0; 8];
            let mut body_at_lift_off = [0.0; 8];
            let mut relative_distance = 0.0;
            let mut was_planted = [true; 8];
            let mut completed = [0; 8];
            for tick in 0..1800 {
                let frame = motor.step(command).expect("forward locomotion");
                if tick == 119 {
                    start_x = frame.body.origin.x;
                }
                for (i, leg) in frame.legs.iter().enumerate() {
                    if was_planted[i] && !leg.stance {
                        lift_off[i] = leg.target.x;
                        body_at_lift_off[i] = frame.body.origin.x;
                    }
                    if !was_planted[i] && leg.stance {
                        completed[i] += 1;
                        if completed[i] > 2 {
                            let swing = leg.target.x - lift_off[i];
                            distance += swing;
                            relative_distance +=
                                swing - (frame.body.origin.x - body_at_lift_off[i]);
                            landings += 1;
                        }
                    }
                    was_planted[i] = leg.stance;
                }
            }
            let measured_speed = (motor.frame().body.origin.x - start_x) / (1680.0 * DT);
            assert!(
                measured_speed >= 0.95 * speed,
                "{species:?}: {measured_speed:.2} / {speed:.2} u/s"
            );
            assert!(landings > 0);
            let mean = distance / f64::from(landings);
            relative = relative_distance / f64::from(landings);
            eprintln!("{species:?} {throttle:.2}: world {mean:.2}, body {relative:.2}");
            strides.push(mean);
        }
        let maximum = strides[4];
        assert!(strides[0] < 0.65 * maximum, "{species:?}: {strides:?}");
        for stride in &strides[1..] {
            assert!(
                (stride - maximum).abs() < maximum * 0.14,
                "{species:?}: {strides:?}"
            );
        }
        assert!(
            maximum >= minimum_at_full_speed,
            "{species:?}: {maximum:.2}"
        );
        assert!(
            relative >= minimum_relative,
            "{species:?}: body-relative {relative:.2}"
        );
    }
}

#[test]
fn stationary_turns_only_shorten_in_creep() {
    for species in Species::ALL {
        let mut motor = gait(species);
        for direction in [-1.0, 1.0] {
            let mut strides = Vec::new();
            for throttle in [0.08, 0.4, 1.0] {
                motor.reset();
                let yaw_rate = motor.profile().max_yaw * direction * throttle;
                let mut at_lift = [0.0; 8];
                let mut planted = [true; 8];
                let mut arcs = 0.0;
                let mut count = 0;
                let mut start_yaw = 0.0;
                for i in 0..1800 {
                    let frame = motor
                        .step(GroundCommand {
                            velocity: Vec2::ZERO,
                            yaw_rate,
                        })
                        .expect("stationary turn");
                    if i == 119 {
                        start_yaw = frame.body.yaw;
                    }
                    assert_eq!(frame.body.origin.xy(), Vec2::ZERO);
                    for (leg_index, leg) in frame.legs.iter().enumerate() {
                        let angle = leg.target.xy().angle() - frame.body.yaw;
                        if planted[leg_index] && !leg.stance {
                            at_lift[leg_index] = angle;
                        }
                        if !planted[leg_index] && leg.stance && i >= 480 {
                            let delta = angle - at_lift[leg_index];
                            arcs += delta.sin().atan2(delta.cos()) * direction;
                            count += 1;
                        }
                        planted[leg_index] = leg.stance;
                    }
                }
                assert!(count > 0);
                let mean = (arcs / f64::from(count)).to_degrees();
                eprintln!(
                    "{species:?} {direction} {throttle}: {mean:.2} deg, {actual:.3} rad/s",
                    actual = (motor.frame().body.yaw - start_yaw).abs() / (1680.0 * DT)
                );
                assert!(
                    (motor.frame().body.yaw - start_yaw).abs()
                        >= yaw_rate.abs() * 1680.0 * DT * 0.85
                );
                strides.push(mean);
            }
            let [creep, regular, full] = strides[..] else {
                panic!("expected three speeds")
            };
            assert!(
                full >= 8.0 && creep < full * 0.65,
                "{species:?}: {strides:?}"
            );
            assert!(
                (regular - full).abs() < full * 0.18,
                "{species:?}: {strides:?}"
            );
        }
    }
}

#[test]
fn diagonal_step_uses_a_substantial_part_of_forward_step() {
    for species in Species::ALL {
        let mut motor = gait(species);
        let speed = motor.profile().max_speed * 0.75;
        let mut forward = 0.0;
        for direction in [
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0).normalized_or_zero(),
            Vec2::new(1.0, -1.0).normalized_or_zero(),
        ] {
            motor.reset();
            let mut lift_off = [0.0; 8];
            let mut planted = [true; 8];
            let mut length = 0.0;
            let mut count = 0;
            for i in 0..480 {
                let frame = motor
                    .step(GroundCommand {
                        velocity: direction * speed,
                        yaw_rate: 0.0,
                    })
                    .expect("uninterrupted diagonal locomotion");
                for (j, leg) in frame.legs.iter().enumerate() {
                    let relative = (leg.target.xy() - frame.body.origin.xy()).dot(direction);
                    if planted[j] && !leg.stance {
                        lift_off[j] = relative;
                    }
                    if !planted[j] && leg.stance && i >= 180 {
                        length += relative - lift_off[j];
                        count += 1;
                    }
                    planted[j] = leg.stance;
                }
            }
            assert!(count > 0);
            let mean = length / f64::from(count);
            eprintln!("{species:?} {direction:?}: {mean:.2} u");
            if direction.y == 0.0 {
                forward = mean;
            } else {
                assert!(
                    mean >= 0.70 * forward,
                    "{species:?}: forward {forward:.2}, diagonal {mean:.2}"
                );
            }
        }
    }
}

#[test]
fn physical_clock_directional_speed_and_acceleration() {
    use spider_bridge::procedural_gait::LAB_ACCELERATION_S;

    for (species, top_speed_bl_s) in Species::ALL.into_iter().zip([2.4, 5.8, 1.8]) {
        let mut motor = gait(species);
        let dt = motor.lab_tick_seconds();
        let ramp_ticks = (LAB_ACCELERATION_S / dt).ceil() as usize;
        assert_eq!(dt, 1.0 / 240.0);
        assert!(
            (motor.profile().max_speed - motor.rig().body_length_u * top_speed_bl_s).abs() < 1e-8
        );
        for direction in [
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0).normalized_or_zero(),
        ] {
            motor.reset();
            let expected = motor.velocity_limit(direction);
            let command = GroundCommand {
                velocity: direction * motor.profile().max_speed,
                yaw_rate: 0.0,
            };
            let mut past = Vec2::ZERO;
            let mut first_full_speed = None;
            let mut cruise_start = Vec2::ZERO;
            // Use measured displacement per real tick, not the commanded speed.
            for i in 1..=ramp_ticks * 6 {
                let position = motor
                    .step_lab(command)
                    .expect("timed locomotion")
                    .body
                    .origin
                    .xy();
                let measured = (position - past).dot(direction) / dt;
                assert!(measured <= expected + 1e-7);
                if measured >= expected - 1e-7 {
                    first_full_speed.get_or_insert(i);
                }
                if i == ramp_ticks {
                    cruise_start = position;
                }
                past = position;
            }
            let cruise = (past - cruise_start).dot(direction) / (5.0 * ramp_ticks as f64 * dt);
            eprintln!("{species:?} {direction:?}: first max at {first_full_speed:?}/{ramp_ticks}, cruise {cruise:.1} / {expected:.1}");
            if let Some(first) = first_full_speed {
                let earliest = (LAB_ACCELERATION_S * expected / motor.profile().max_speed / dt)
                    .ceil() as usize;
                assert!(first >= earliest.saturating_sub(1));
            }
            assert!(
                cruise >= 0.85 * expected,
                "{species:?} {cruise:.1} / {expected:.1}"
            );
        }
    }
}
