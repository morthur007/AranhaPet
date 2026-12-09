//! Experimental navigation with an in-memory copy of the measured yaw table.
mod common;
use spider_runtime::{scenario::run_scenario_observed, RUN_CANDIDATE};
use spider_world::{load_scenario, load_species, NavState};
use std::path::Path;

fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut species = load_species(&root.join("species/generic.ron"))?;
    let sim = spider_core::Simulation::new(
        spider_core::Body::new(spider_core::Vec2::ZERO, 0.0),
        spider_core::BodyLimits {
            max_accel: species.nav.max_accel,
            max_omega: species.nav.max_omega,
        },
        species.gait.clone(),
        1.0 / 60.0,
    )?;
    species.nav = spider_runtime::running_config(&species.nav, &sim)
        .ok_or("perfil de corrida incompatível")?;
    println!("scenario,peak_speed,ticks_at_speed,max_cross_track,max_cross_at_speed,min_ld_at_speed,max_ld_at_speed,min_clearance,violations,final_state,raw_efficiency,attainable_efficiency,passed");
    let mut passed = true;
    for name in ["rail_straight", "rail_corner_smooth", "rail_loop_window"] {
        let file = load_scenario(&root.join(format!("scenarios/world/{name}.ron")))?;
        let mut cases = vec![file];
        if cases[0].run_mirror {
            cases.push(spider_world::mirror::mirror_scenario(
                &cases[0],
                spider_world::calculate_r_max(&species.gait.legs),
            )?);
        }
        for file in cases {
            let name = &file.name;
            let mut peak = 0.0_f64;
            let mut ticks = 0;
            let mut cross = 0.0_f64;
            let mut low = f64::INFINITY;
            let mut high = 0.0_f64;
            let result =
                run_scenario_observed(&file, species.clone(), 0.0, |frame, control, _, _, _| {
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
            let ok = ticks > 0
                && m.violations.is_empty()
                && m.min_neighbor_clearance >= 8.0
                && if file.command.kind == "Goal" {
                    m.final_state == NavState::Arrived
                } else {
                    m.own_distance > 2000.0 && m.final_state != NavState::Blocked
                };
            println!(
                "{name},{peak},{ticks},{},{cross},{low},{high},{},{},{:?},{},{},{ok}",
                m.max_cross_track,
                m.min_neighbor_clearance,
                m.violations.len(),
                m.final_state,
                m.translation_efficiency_own,
                m.attainable_efficiency
            );
            for error in m.violations.iter().take(3) {
                eprintln!("{name}: {error}");
            }
            passed &= ok;
        }
    }
    for sign in [-1.0, 1.0] {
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
    for _ in 0..3000 {
        let report = runtime.tick(
            &mut sim,
            &mut nav,
            &mut world,
            &mut graph,
            &species.nav,
            &[],
        )?;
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
    let ok = clearance >= 8.0
        && errors == 0
        && ticks > 0
        && max_error <= 15.0
        && nav.state == NavState::Arrived;
    println!(
        "bend_{sign},{peak},{ticks},{max_error},{cross},{low},{high},{clearance},{errors},{:?},,,{ok}",
        nav.state
    );
    Ok(ok)
}
