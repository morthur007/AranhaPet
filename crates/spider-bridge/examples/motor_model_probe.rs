//! Measure disjoint training and holdout primitives using the certified Runtime.
use spider_brain::Pace;
use spider_bridge::{
    invariants::check_envelope_frame,
    motor_model::{MotorModel, Primitive, TimingSample},
    CanonicalSpecies,
};
use spider_core::{geometry::segment_distance, Body, BodyLimits, Simulation, Vec2};
use spider_runtime::{Pace as RuntimePace, Runtime, Source};
use spider_world::{
    NavCommand, NavState, NavigationGraph, Navigator, Rect, Window, World, WorldConfig,
};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

fn measure(
    species: &CanonicalSpecies,
    primitive: Primitive,
    pace: Pace,
    extent: f64,
) -> Result<(TimingSample, f64), String> {
    let config = &species.loaded().nav;
    let mut world = World::build(
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0))?,
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1900.0, 1100.0))?,
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        spider_bridge::canonical_reach().max(species.envelope().extent()),
    )
    .map_err(|e| e.to_string())?;
    let mut graph = NavigationGraph::build(&world);
    let mut nav = Navigator::default();
    let mut sim = Simulation::new(
        Body::new(Vec2::new(1000.0, 700.0), 0.0),
        BodyLimits {
            max_accel: config.max_accel,
            max_decel: config.max_decel,
            max_omega: config.max_omega,
        },
        species.loaded().gait.clone(),
        spider_brain::DT,
    )?;
    let mut runtime = Runtime::new(config, &sim)?;
    runtime.set_pace(match pace {
        Pace::Creep => RuntimePace::Creep,
        Pace::Walk => RuntimePace::Walk,
        Pace::Run => RuntimePace::Run,
    })?;
    match primitive {
        Primitive::Straight => runtime.issue(
            &mut nav,
            &world,
            &graph,
            &sim,
            NavCommand::Goal {
                rail: "window:main".into(),
                s: 100.0 + extent,
            },
            config,
        )?,
        Primitive::FaceCw | Primitive::FaceCcw => {
            let sign = if primitive == Primitive::FaceCw {
                1.0
            } else {
                -1.0
            };
            runtime.request_source(Source::Face(
                sim.body.pos + Vec2::from_angle(sign * extent.to_radians()) * 100.0,
            ))?;
        }
    }
    let mut arrival = None;
    let mut minimum = f64::INFINITY;
    for tick in 1..=12_000 {
        let out = runtime.tick(&mut sim, &mut nav, &mut world, &mut graph, config, &[])?;
        let frame = &out.frame;
        if frame.tick != tick
            || !frame.violations.is_empty()
            || out.invalid_path_edge.is_some()
            || out.unsafe_path_point.is_some()
            || out.control.state == NavState::Blocked
            || !world.safe_zone.contains(frame.body.pos)
            || runtime.clamped_events() != 0
            || frame.legs.iter().filter(|l| l.stance).count() < 4
        {
            return Err(format!(
                "physical calibration failure at tick {tick}: {:?}",
                frame.violations
            ));
        }
        check_envelope_frame(species.envelope(), frame)?;
        for (a, b) in &sim.neighbor_pairs {
            let x = frame
                .legs
                .iter()
                .find(|l| &l.name == a)
                .ok_or("missing leg")?;
            let y = frame
                .legs
                .iter()
                .find(|l| &l.name == b)
                .ok_or("missing leg")?;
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
            return Err(format!("calibration clearance {minimum} at {tick}"));
        }
        if out.control.state == NavState::Arrived && arrival.is_none() {
            arrival = Some(tick);
        }
        if let Some(arrival_ticks) = arrival {
            if runtime.body_status(&sim).stopped {
                return Ok((
                    TimingSample {
                        primitive,
                        pace,
                        extent,
                        arrival_ticks,
                        settled_ticks: tick,
                    },
                    minimum,
                ));
            }
        }
    }
    Err("calibration primitive timeout".into())
}
fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: motor_model_probe OUTPUT.csv")?;
    let mut file = BufWriter::new(File::create(path).map_err(|e| e.to_string())?);
    writeln!(file,"partition,primitive,pace,extent,arrival_ticks,settled_ticks,clearance,predicted_arrival,predicted_settled,error_arrival,error_settled,status,error").map_err(|e|e.to_string())?;
    let mut calibration = Vec::new();
    let mut holdout = Vec::new();
    let mut failures = 0;
    for primitive in [Primitive::Straight, Primitive::FaceCw, Primitive::FaceCcw] {
        let train: Vec<f64> = if primitive == Primitive::Straight {
            (1..=16).map(|i| i as f64 * 50.0).collect()
        } else {
            (1..=11)
                .map(|i| i as f64 * 15.0)
                .chain(std::iter::once(179.0))
                .collect()
        };
        for pace in [Pace::Creep, Pace::Walk, Pace::Run] {
            for &extent in &train {
                match measure(&species, primitive, pace, extent) {
                    Ok((sample, clearance)) => {
                        writeln!(
                            file,
                            "train,{primitive:?},{pace:?},{extent},{},{},{clearance:.12},,,,,PASS,",
                            sample.arrival_ticks, sample.settled_ticks
                        )
                        .map_err(|e| e.to_string())?;
                        calibration.push(sample);
                    }
                    Err(e) => {
                        eprintln!("train {primitive:?}/{pace:?}/{extent}: {e}");
                        failures += 1;
                    }
                }
            }
            for pair in train.windows(2) {
                holdout.push((primitive, pace, (pair[0] + pair[1]) * 0.5));
            }
        }
    }
    let model = MotorModel::new(calibration)?;
    for (primitive, pace, extent) in holdout {
        let Some(pred) = model.predict(primitive, pace, extent) else {
            failures += 1;
            eprintln!("uncovered holdout {primitive:?}/{pace:?}/{extent}");
            continue;
        };
        match measure(&species, primitive, pace, extent) {
            Ok((sample, clearance)) => {
                let ea = (pred.arrival_ticks / sample.arrival_ticks as f64 - 1.0).abs();
                let es = (pred.settled_ticks / sample.settled_ticks as f64 - 1.0).abs();
                let ok = ea <= 0.05 && es <= 0.05;
                if !ok {
                    failures += 1;
                }
                writeln!(file,"holdout,{primitive:?},{pace:?},{extent},{},{},{clearance:.12},{:.9},{:.9},{ea:.12},{es:.12},{},",sample.arrival_ticks,sample.settled_ticks,pred.arrival_ticks,pred.settled_ticks,if ok{"PASS"}else{"FAIL"}).map_err(|e|e.to_string())?;
            }
            Err(e) => {
                eprintln!("holdout {primitive:?}/{pace:?}/{extent}: {e}");
                failures += 1;
            }
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    println!("primitive_timing_failures={failures}; not a 24h motor simulator");
    if failures > 0 {
        return Err(format!("{failures} primitive measurements/holdouts failed"));
    }
    Ok(())
}
