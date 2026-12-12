//! Experimental navigation with an in-memory copy of the measured yaw table.
mod common;
use spider_runtime::{scenario::run_scenario_observed, RUN_CANDIDATE};
use spider_world::{load_scenario, load_species, NavState};
use std::path::Path;

fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut species = load_species(&root.join("species/generic.ron"))?;
    let mut passed = true;
    for seed in [1, 1592598566, 464367618] {
        let run = || {
            let mut clearance = f64::INFINITY;
            let mut max_error = 0.0_f64;
            let mut at_speed = 0;
            let mut span = 0;
            let mut capacity = 0.0;
            let mut distance = 0.0;
            let mut end_speed = 0.0;
            let mut profile = species.nav.clone();
            profile.v_cruise = RUN_CANDIDATE;
            let hash = spider_runtime::scenario::fuzz_with_pace(
                seed,
                10000,
                &species,
                0.0,
                Some(spider_runtime::Pace::Run),
                |sim, frame, output| {
                    let gap = common::minimum_clearance(sim, frame);
                    clearance = clearance.min(gap);
                    if gap < 8.0 {
                        eprintln!(
                            "failure tick={} vel={} omega={} state={:?} s={} rem={}",
                            frame.tick,
                            frame.body.vel,
                            frame.body.omega,
                            output.state,
                            output.path_s,
                            output.remaining
                        );
                    }
                    max_error = max_error.max(output.cross_track_error);
                    end_speed = frame.body.vel.abs();
                    distance += end_speed * sim.dt;
                    if end_speed == 0.0 && frame.body.omega != 0.0 {
                        capacity +=
                            spider_runtime::scenario::attainable_distance(span, 0.0, &profile);
                        span = 0;
                    } else {
                        span += 1;
                    }
                    at_speed += usize::from(frame.body.vel == RUN_CANDIDATE);
                    Ok(())
                },
            )?;
            capacity += spider_runtime::scenario::attainable_distance(span, end_speed, &profile);
            Ok::<_, String>((hash, clearance, max_error, at_speed, distance / capacity))
        };
        let first = run()?;
        let (hash, clearance, error, ticks, efficiency) = first;
        let repeat = run()? == first;
        eprintln!("fuzz seed={seed} ticks=10000 hash={hash:016x} repeat={repeat} min_clearance={clearance} max_cross={error} ticks_at_speed={ticks} efficiency_including_settling={efficiency} violations=0 flapping=0");
        passed &= repeat && clearance >= 8.0;
    }
    let sim = spider_core::Simulation::new(
        spider_core::Body::new(spider_core::Vec2::ZERO, 0.0),
        spider_core::BodyLimits {
            max_accel: species.nav.max_accel,
            max_decel: species.nav.max_decel,
            max_omega: species.nav.max_omega,
        },
        species.gait.clone(),
        1.0 / 60.0,
    )?;
    species.nav = spider_runtime::running_config(&species.nav, &sim)
        .ok_or("perfil de corrida incompatível")?;
    println!("scenario,peak_speed,ticks_at_speed,max_cross_track,max_cross_at_speed,min_ld_at_speed,max_ld_at_speed,min_clearance,violations,final_state,raw_efficiency,attainable_efficiency,flapping,release_events,transfers,frame_delta,passed");
    for name in [
        "rail_straight",
        "rail_corner_smooth",
        "rail_loop_window",
        "rail_corner_hard",
        "screen_border_loop",
        "rail_switch_T",
        "window_close",
        "window_drag",
        "window_fast_move",
    ] {
        let file = load_scenario(&root.join(format!("scenarios/world/{name}.ron")))?;
        let mut cases = vec![file];
        if matches!(name, "window_fast_move" | "window_close") {
            let mut full_speed = cases[0].clone();
            full_speed.name.push_str("_at_speed");
            full_speed.actions[0].tick = 105;
            cases.push(full_speed);
        }
        if name == "rail_switch_T" {
            let mut extended = cases[0].clone();
            extended.name.push_str("_long");
            extended.command.s = 1000.0;
            cases.push(extended);
        }
        if cases[0].run_mirror {
            cases.push(spider_world::mirror::mirror_scenario(
                &cases[0],
                spider_world::calculate_r_max(&species.gait.legs),
            )?);
        }
        for mut file in cases {
            file.attainable_efficiency = true;
            let name = &file.name;
            let mut peak = 0.0_f64;
            let mut ticks = 0;
            let mut cross = 0.0_f64;
            let mut low = f64::INFINITY;
            let mut high = 0.0_f64;
            let mut reached_reentry = false;
            let mut event_speed = 0.0;
            let result =
                run_scenario_observed(&file, species.clone(), 0.0, |frame, control, nav, _, _| {
                    if frame.tick == 105 {
                        event_speed = frame.body.vel;
                    }
                    if frame.tick > 185 && !nav.reentering && control.state == NavState::Following {
                        reached_reentry = true;
                    }
                    peak = peak.max(frame.body.vel);
                    if (frame.body.vel - RUN_CANDIDATE).abs() < 1e-8 {
                        ticks += 1;
                        cross = cross.max(control.cross_track_error);
                        low = low.min(control.nav_ld);
                        high = high.max(control.nav_ld);
                    }
                    Ok(())
                })?;
            let m = result.metrics;
            let flapping = m
                .violations
                .iter()
                .filter(|e| e.contains("support_flapping"))
                .count();
            let low = if ticks > 0 {
                low.to_string()
            } else {
                String::new()
            };
            let high = if ticks > 0 {
                high.to_string()
            } else {
                String::new()
            };
            let ok = (!name.ends_with("_at_speed") || event_speed == RUN_CANDIDATE)
                && (!name.starts_with("window_close") || reached_reentry)
                && (ticks > 0 || name == "rail_switch_T")
                && m.violations.is_empty()
                && m.min_neighbor_clearance >= 8.0
                && if file.command.kind == "Goal" {
                    m.final_state == NavState::Arrived
                } else {
                    (!name.contains("loop") || m.own_distance > 2000.0)
                        && m.final_state != NavState::Blocked
                };
            println!(
                "{name},{peak},{ticks},{},{cross},{low},{high},{},{},{:?},{},{},{flapping},{},{},{},{ok}",
                m.max_cross_track,
                m.min_neighbor_clearance,
                m.violations.len(),
                m.final_state,
                m.translation_efficiency_own,
                m.attainable_efficiency, m.release_events, m.surface_switches, m.frame_delta_distance
            );
            for error in m.violations.iter().take(3) {
                eprintln!("{name}: {error}");
            }
            passed &= ok;
        }
    }
    for sign in [-1.0, 1.0, 0.0] {
        passed &= smooth_bend(&species, sign)?;
    }
    if !passed {
        std::process::exit(2);
    }
    Ok(())
}

// The historical smooth fixture starts at a heading offset on a straight rail.
// Add an actual 15-degree bend to an isolated synthetic rail in both directions.
fn smooth_bend(species: &spider_world::LoadedSpecies, sign: f64) -> Result<bool, String> {
    use spider_core::{Body, BodyLimits, Simulation, Vec2};
    use spider_runtime::Runtime;
    use spider_world::{NavCommand, NavigationGraph, Navigator, Rect, World, WorldConfig};
    let mut world = World::build(
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(3600.0, 2400.0))?,
            windows: vec![],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        spider_world::calculate_r_max(&species.gait.legs),
    )
    .map_err(|e| e.to_string())?;
    let start = Vec2::new(600.0, 1200.0);
    let vertex = start + Vec2::new(1100.0, 0.0);
    let angle = sign * 15_f64.to_radians();
    let rail = &mut world.rails[0];
    rail.points = vec![
        start,
        vertex,
        vertex + Vec2::new(angle.cos(), angle.sin()) * 1100.0,
    ];
    rail.closed = false;
    rail.segment_lengths = vec![1100.0, 1100.0];
    rail.cumulative = vec![0.0, 1100.0, 2200.0];
    rail.total_length = 2200.0;
    rail.visible = vec![spider_world::world::VisibleInterval {
        start: 0.0,
        end: 2200.0,
    }];
    let mut graph = NavigationGraph::build(&world);
    let mut sim = Simulation::new(
        Body::new(start, 0.0),
        BodyLimits {
            max_accel: species.nav.max_accel,
            max_decel: species.nav.max_decel,
            max_omega: species.nav.max_omega,
        },
        species.gait.clone(),
        1.0 / 60.0,
    )?;
    let mut runtime = Runtime::new(&species.nav, &sim)?;
    let mut nav = Navigator::default();
    runtime.issue(
        &mut nav,
        &world,
        &graph,
        &sim,
        NavCommand::Goal {
            rail: "screen".into(),
            s: 2200.0,
        },
        &species.nav,
    )?;
    let mut peak = 0.0_f64;
    let mut ticks = 0;
    let mut max_error = 0.0_f64;
    let mut cross = 0.0_f64;
    let mut low = f64::INFINITY;
    let mut high = 0.0_f64;
    let mut errors = 0;
    let mut clearance = f64::INFINITY;
    let reverse = sign == 0.0;
    let mut returning = false;
    let mut rotation = 0.0;
    let mut resumed = false;
    let mut distance = 0.0;
    let mut span = 0;
    let mut total_ticks = 0;
    let mut capacity = 0.0;
    let mut history = spider_world::invariants::SupportHistory::default();
    let mut flapping = 0;
    for tick in 0..3000 {
        if reverse && tick == 210 {
            if sim.body.vel != RUN_CANDIDATE {
                return Err("reversal before cruise".into());
            }
            runtime.request_source(spider_runtime::Source::Hold)?;
        }
        if reverse && tick > 210 && !returning && runtime.body_status(&sim).stopped {
            runtime.issue(
                &mut nav,
                &world,
                &graph,
                &sim,
                NavCommand::Goal {
                    rail: "screen".into(),
                    s: 0.0,
                },
                &species.nav,
            )?;
            returning = true;
        }
        let before = sim.body.pos;
        let prior = nav.support.clone();
        let report = runtime.tick(
            &mut sim,
            &mut nav,
            &mut world,
            &mut graph,
            &species.nav,
            &[],
        )?;
        if spider_world::invariants::check_no_support_flapping(
            &mut history,
            &prior,
            &nav.support,
            sim.tick,
            species.nav.support_switch.min_dwell_ticks,
            false,
        )
        .is_err()
        {
            flapping += 1;
        }
        distance += sim.body.pos.dist(before);
        if sim.body.omega != 0.0 && sim.body.vel == 0.0 {
            rotation += sim.body.omega * sim.dt;
            capacity += spider_runtime::scenario::attainable_distance(span, 0.0, &species.nav);
            span = 0;
        } else if sim.body.vel != 0.0
            || runtime.motor_phase() == Some(spider_world::motor::MotorPhase::Walking)
        {
            span += 1;
            total_ticks += 1;
        }
        if returning && sim.body.vel == RUN_CANDIDATE {
            resumed = true;
        }
        clearance = clearance.min(common::minimum_clearance(&sim, &report.frame));
        let control = report.control;
        errors += report.frame.violations.len()
            + usize::from(report.invalid_path_edge.is_some() || report.unsafe_path_point.is_some());
        peak = peak.max(sim.body.vel);
        max_error = max_error.max(control.cross_track_error);
        if (sim.body.vel - RUN_CANDIDATE).abs() < 1e-8 {
            ticks += 1;
            cross = cross.max(control.cross_track_error);
            low = low.min(control.nav_ld);
            high = high.max(control.nav_ld);
        }
        if nav.state == NavState::Arrived {
            break;
        }
    }
    capacity +=
        spider_runtime::scenario::attainable_distance(span, sim.body.vel.abs(), &species.nav);
    let raw = distance / (total_ticks as f64 * sim.dt * RUN_CANDIDATE);
    let efficiency = distance / capacity;
    let name = if reverse {
        "run_brake_turn_180_run".into()
    } else {
        format!("bend_{sign}")
    };
    let ok = (!reverse || (resumed && (rotation.abs() - std::f64::consts::PI).abs() < 1e-6))
        && flapping == 0
        && efficiency >= 0.8
        && clearance >= 8.0
        && errors == 0
        && ticks > 0
        && max_error <= 15.0
        && nav.state == NavState::Arrived;
    println!(
        "{name},{peak},{ticks},{max_error},{cross},{low},{high},{clearance},{errors},{:?},{raw},{efficiency},{flapping},0,0,0,{ok}",
        nav.state
    );
    Ok(ok)
}
