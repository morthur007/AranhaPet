//! Run the actual integrated world loop, not a reduced kinematics model.
use spider_bridge::envelope::Envelope;
use spider_bridge::fixture::ScreenScenario;
use spider_bridge::invariants::check_envelope_frame;
use spider_bridge::preview::render_body_preview;
use spider_bridge::{CanonicalSpecies, Scale, ScreenRect, ScreenVec2};
use spider_core::{Body, BodyLimits, FrameReport, Simulation, Vec2};
use spider_runtime::scenario::run_scenario_observed;
use spider_world::motor::{MotorController, MotorIntent, MotorPhase};
use spider_world::{
    calculate_r_max, load_scenario, load_species, ControlOutput, NavigationGraph, Rect,
    SupportFrame, Window, World, WorldConfig,
};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone)]
struct Trace {
    frame: FrameReport,
    control: ControlOutput,
    support: SupportFrame,
    phase: Option<MotorPhase>,
    delta: Vec2,
    path: Vec<Vec2>,
}
fn eq(a: f64, b: f64, exact: bool) -> bool {
    if exact {
        a.to_bits() == b.to_bits()
    } else {
        a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }
}
fn vec_eq(a: Vec2, b: Vec2, e: bool) -> bool {
    eq(a.x, b.x, e) && eq(a.y, b.y, e)
}
fn compare(a: &Trace, b: &Trace, e: bool) -> Result<(), String> {
    let x = &a.frame;
    let y = &b.frame;
    if x.tick != y.tick
        || x.active_group != y.active_group
        || a.control.state != b.control.state
        || a.phase != b.phase
        || a.support != b.support
        || x.legs.len() != y.legs.len()
        || x.violations != y.violations
    {
        return Err(format!("discrete divergence at tick {}", x.tick));
    }
    let numbers = [
        (x.body.heading, y.body.heading),
        (x.body.vel, y.body.vel),
        (x.body.omega, y.body.omega),
        (a.control.v_des, b.control.v_des),
        (a.control.omega_des, b.control.omega_des),
        (a.control.curvature, b.control.curvature),
        (a.control.nav_ld, b.control.nav_ld),
        (a.control.cross_track_error, b.control.cross_track_error),
        (a.control.path_s, b.control.path_s),
        (a.control.remaining, b.control.remaining),
    ];
    if numbers.into_iter().any(|(u, v)| !eq(u, v, e))
        || !vec_eq(x.body.pos, y.body.pos, e)
        || !vec_eq(a.delta, b.delta, e)
    {
        return Err(format!("body/control divergence at tick {}", x.tick));
    }
    match (a.control.target, b.control.target) {
        (Some(u), Some(v)) if vec_eq(u, v, e) => {}
        (None, None) => {}
        _ => return Err(format!("target divergence at tick {}", x.tick)),
    }
    for (u, v) in x.legs.iter().zip(&y.legs) {
        if u.name != v.name
            || u.group != v.group
            || u.stance != v.stance
            || u.bend != v.bend
            || !eq(u.swing_height, v.swing_height, e)
            || !vec_eq(u.hip_world, v.hip_world, e)
            || !vec_eq(u.joint_world, v.joint_world, e)
            || !vec_eq(u.foot_world, v.foot_world, e)
            || !vec_eq(u.ik_foot_world, v.ik_foot_world, e)
        {
            return Err(format!("leg {} divergence at tick {}", u.name, x.tick));
        }
    }
    if a.path.len() != b.path.len() || a.path.iter().zip(&b.path).any(|(u, v)| !vec_eq(*u, *v, e)) {
        return Err(format!("route divergence at tick {}", x.tick));
    }
    let cost = |p: &[Vec2]| p.windows(2).map(|q| q[0].dist(q[1])).sum::<f64>();
    if !eq(cost(&a.path), cost(&b.path), e) {
        return Err(format!("route length divergence at tick {}", x.tick));
    }
    Ok(())
}
// GraphPath.total_cost is distinct from the materialized navigator route.
// Compare actual A* results on every geometry snapshot, including mutations.
fn compare_graphs(a: &World, b: &World, exact: bool) -> Result<(), String> {
    let x = NavigationGraph::build(a);
    let y = NavigationGraph::build(b);
    if x.nodes.len() != y.nodes.len() || x.adjacency.len() != y.adjacency.len() {
        return Err("graph topology divergence".into());
    }
    for (u, v) in x.nodes.iter().zip(&y.nodes) {
        if u.id != v.id
            || !vec_eq(u.point, v.point, exact)
            || u.rail_positions.len() != v.rail_positions.len()
            || u.rail_positions
                .iter()
                .zip(&v.rail_positions)
                .any(|(p, q)| p.rail_id != q.rail_id || !eq(p.s, q.s, exact))
        {
            return Err("graph node divergence".into());
        }
    }
    for (u, v) in x.adjacency.iter().zip(&y.adjacency) {
        if u.len() != v.len()
            || u.iter()
                .zip(v)
                .any(|(p, q)| p.to != q.to || p.rail_id != q.rail_id || !eq(p.cost, q.cost, exact))
        {
            return Err("graph edge cost/topology divergence".into());
        }
    }
    for start in 0..x.nodes.len() {
        for goal in 0..x.nodes.len() {
            match (x.shortest_path(start, goal), y.shortest_path(start, goal)) {
                (Some(p), Some(q))
                    if p.node_ids == q.node_ids
                        && p.edge_rails == q.edge_rails
                        && eq(p.total_cost, q.total_cost, exact) => {}
                (None, None) => {}
                _ => return Err(format!("A* path/cost divergence {start}->{goal}")),
            }
        }
    }
    Ok(())
}
fn apply_action(
    world: &mut World,
    action: &spider_world::scenario::ActionFile,
) -> Result<(), String> {
    match action.kind.as_str() {
        "Move" => {
            let old = world
                .window_by_id(&action.id)
                .ok_or("missing window")?
                .clone();
            let delta = Vec2::new(action.dx, action.dy);
            world
                .replace_window(Window {
                    id: old.id,
                    z: old.z,
                    rect: Rect::new(old.rect.min + delta, old.rect.max + delta)?,
                })
                .map_err(|e| e.to_string())?;
        }
        "Resize" => {
            let old = world
                .window_by_id(&action.id)
                .ok_or("missing window")?
                .clone();
            let rect = action
                .rect
                .clone()
                .ok_or("missing resize rect")?
                .try_into()?;
            world
                .replace_window(Window {
                    id: old.id,
                    z: old.z,
                    rect,
                })
                .map_err(|e| e.to_string())?;
        }
        "Close" => {
            world.close_window(&action.id).map_err(|e| e.to_string())?;
        }
        _ => return Err("unknown action".into()),
    }
    Ok(())
}
fn compare_graph_snapshots(
    a: &spider_world::ScenarioFile,
    b: &spider_world::ScenarioFile,
    radius: f64,
    exact: bool,
) -> Result<(), String> {
    let mut x =
        World::build(WorldConfig::try_from(a.world.clone())?, radius).map_err(|e| e.to_string())?;
    let mut y =
        World::build(WorldConfig::try_from(b.world.clone())?, radius).map_err(|e| e.to_string())?;
    compare_graphs(&x, &y, exact)?;
    let mut aa = a.actions.clone();
    let mut bb = b.actions.clone();
    aa.sort_by_key(|a| a.tick);
    bb.sort_by_key(|a| a.tick);
    if aa.len() != bb.len() {
        return Err("action count divergence".into());
    }
    for (u, v) in aa.iter().zip(&bb) {
        if u.tick != v.tick || u.kind != v.kind || u.id != v.id {
            return Err("action identity divergence".into());
        }
        apply_action(&mut x, u)?;
        apply_action(&mut y, v)?;
        compare_graphs(&x, &y, exact).map_err(|e| format!("world action tick {}: {e}", u.tick))?;
    }
    Ok(())
}
fn screen_for(f: &spider_world::ScenarioFile, k: f64) -> ScreenRect {
    let r = &f.world.screen;
    ScreenRect {
        min: ScreenVec2::new(r.min.x * k, r.min.y * k),
        max: ScreenVec2::new(r.max.x * k, r.max.y * k),
    }
}
fn csv(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = PathBuf::from(std::env::args_os().nth(1).ok_or("usage: scale_probe OUT")?);
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut report = fs::File::create(out.join("scale_probe.csv")).map_err(|e| e.to_string())?;
    writeln!(
        report,
        "scenario,scale,exact,status,baseline_hash,actual_hash,detail"
    )
    .map_err(|e| e.to_string())?;
    let expected: BTreeMap<_, _> = include_str!("../../../golden/stage31_stage3_hashes.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once(' '))
        .collect();
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let legacy = load_species(&root.join("species/generic.ron"))?;
    let radius = calculate_r_max(&legacy.gait.legs);
    let mut cases = Vec::new();
    for p in fs::read_dir(root.join("scenarios/world")).map_err(|e| e.to_string())? {
        let p = p.map_err(|e| e.to_string())?.path();
        if p.extension().and_then(|x| x.to_str()) != Some("ron") {
            continue;
        }
        let f = load_scenario(&p)?;
        if f.name == "z_tie_rejected" {
            for k in [0.05, 0.1, 0.2, 0.25, 0.37, 0.5, 1.0, 1.7, 2.0, 3.1] {
                let s = Scale::new(
                    k,
                    ScreenVec2::new(0.0, 0.0),
                    1.0,
                    screen_for(&f, k),
                    f.world.margin_extra,
                    0.0,
                )
                .map_err(|e| e.to_string())?;
                let back = ScreenScenario::from_canonical_fixture(s, &f)
                    .map_err(|e| e.to_string())?
                    .to_canonical(s)
                    .map_err(|e| e.to_string())?;
                let err = World::build(WorldConfig::try_from(back.world)?, radius)
                    .expect_err("duplicate z must fail");
                if !err.to_string().contains("DuplicateZ") {
                    return Err(err.to_string());
                }
            }
            continue;
        }
        if f.run_mirror {
            cases.push(spider_world::mirror::mirror_scenario(&f, radius)?);
        }
        cases.push(f);
    }
    cases.sort_by(|a, b| a.name.cmp(&b.name));
    if cases.len() != 18 {
        return Err(format!("expected 18 cases, got {}", cases.len()));
    }
    let mut failures = 0;
    for f in &cases {
        let mut traces = Vec::new();
        let base = run_scenario_observed(
            f,
            legacy.clone(),
            0.0,
            |frame, control, nav, phase, delta| {
                traces.push(Trace {
                    frame: frame.clone(),
                    control: control.clone(),
                    support: nav.support.clone(),
                    phase,
                    delta,
                    path: nav.path.clone(),
                });
                Ok(())
            },
        )?;
        if f.name == "rail_corner_hard" {
            fs::write(out.join("legacy-route-strip.svg"), &base.frame_strip_svg)
                .map_err(|e| e.to_string())?;
        }
        let hash = format!("{:016x}", base.metrics.hash);
        if expected.get(f.name.as_str()).copied() != Some(hash.as_str())
            || !base.metrics.violations.is_empty()
        {
            return Err(format!("baseline regression {}: {hash}", f.name));
        }
        for k in [0.05, 0.1, 0.2, 0.25, 0.37, 0.5, 1.0, 1.7, 2.0, 3.1] {
            let exact = [0.25_f64, 0.5, 1.0, 2.0].contains(&k);
            let mut detail = String::new();
            let mut actual = String::new();
            let trial = (|| -> Result<(), String> {
                let scale = Scale::new(
                    k,
                    ScreenVec2::new(0.0, 0.0),
                    1.0,
                    screen_for(f, k),
                    f.world.margin_extra,
                    species.envelope().extent(),
                )
                .map_err(|e| e.to_string())?;
                let back = ScreenScenario::from_canonical_fixture(scale, f)
                    .map_err(|e| e.to_string())?
                    .to_canonical(scale)
                    .map_err(|e| e.to_string())?;
                if let Err(err) = compare_graph_snapshots(f, &back, radius, exact) {
                    detail = err;
                }
                let mut i = 0;
                let result = run_scenario_observed(
                    &back,
                    legacy.clone(),
                    species.envelope().extent(),
                    |frame, control, nav, phase, delta| {
                        let reference = traces.get(i).ok_or("extra tick")?;
                        let sample = Trace {
                            frame: frame.clone(),
                            control: control.clone(),
                            support: nav.support.clone(),
                            phase,
                            delta,
                            path: nav.path.clone(),
                        };
                        if detail.is_empty() {
                            if let Err(err) = compare(reference, &sample, exact) {
                                detail = err;
                            }
                        }
                        i += 1;
                        Ok(())
                    },
                )?;
                actual = format!("{:016x}", result.metrics.hash);
                let a = &base.metrics;
                let b = &result.metrics;
                if i != traces.len()
                    || !b.violations.is_empty()
                    || a.final_state != b.final_state
                    || a.surface_switches != b.surface_switches
                    || a.release_events != b.release_events
                    || a.frame_delta_ticks != b.frame_delta_ticks
                    || a.active_nav_ticks != b.active_nav_ticks
                    || a.turn_events.len() != b.turn_events.len()
                    || a.motor_prepare_ticks != b.motor_prepare_ticks
                    || a.motor_recover_ticks != b.motor_recover_ticks
                    || a.motor_brake_ticks != b.motor_brake_ticks
                    || !eq(a.min_neighbor_clearance, b.min_neighbor_clearance, exact)
                    || !eq(
                        a.translation_efficiency_own,
                        b.translation_efficiency_own,
                        exact,
                    )
                    || (exact && a.hash != b.hash)
                {
                    return Err("metrics/violations/hash divergence".into());
                }
                for (u, v) in a.turn_events.iter().zip(&b.turn_events) {
                    if u.start_tick != v.start_tick
                        || u.ticks != v.ticks
                        || !eq(u.angle_rad, v.angle_rad, exact)
                    {
                        return Err("turn-event divergence".into());
                    }
                }
                Ok(())
            })();
            if let Err(e) = trial {
                if !detail.is_empty() {
                    detail.push_str("; ");
                }
                detail.push_str(&e);
            }
            let pass = detail.is_empty();
            if !pass {
                failures += 1;
            }
            writeln!(
                report,
                "{},{k},{exact},{},{},{},{}",
                csv(&f.name),
                if pass { "PASS" } else { "FAIL" },
                hash,
                actual,
                csv(&detail)
            )
            .map_err(|e| e.to_string())?;
            report.flush().map_err(|e| e.to_string())?;
        }
    }
    // New envelope checks are separate from the conversion experiment so a
    // failure cannot be mistaken for a numerical round-trip regression.
    let mut envelope_log = fs::File::create(out.join("envelope.log")).map_err(|e| e.to_string())?;
    let explicit: Envelope = ron::from_str(include_str!(
        "../../../species/envelopes/generic_example.ron"
    ))
    .map_err(|e| e.to_string())?;
    for (label, sp) in [
        ("default", species.clone()),
        (
            "explicit",
            CanonicalSpecies::with_envelope(legacy.clone(), species.size(), explicit)?,
        ),
    ] {
        for f in &cases {
            match sp.run_scenario(f) {
                Ok(r) if r.metrics.violations.is_empty() => {
                    if label == "default"
                        && expected.get(f.name.as_str()).copied()
                            != Some(format!("{:016x}", r.metrics.hash).as_str())
                    {
                        failures += 1;
                        writeln!(envelope_log, "FAIL {label} {} hash", f.name)
                            .map_err(|e| e.to_string())?;
                    } else {
                        writeln!(envelope_log, "PASS {label} {}", f.name)
                            .map_err(|e| e.to_string())?;
                        if f.name == "rail_corner_hard" {
                            fs::write(
                                out.join(format!("{label}-route-strip-preview.svg")),
                                &r.frame_strip_svg,
                            )
                            .map_err(|e| e.to_string())?;
                        }
                    }
                }
                other => {
                    failures += 1;
                    writeln!(
                        envelope_log,
                        "FAIL {label} {} {:?}",
                        f.name,
                        other.map(|r| r.metrics.violations)
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        for seed in [1, 1592598566, 464367618] {
            match sp.fuzz(seed, 10000) {
                Ok(h)
                    if label != "default"
                        || expected.get(format!("fuzz:{seed}").as_str()).copied()
                            == Some(format!("{h:016x}").as_str()) =>
                {
                    writeln!(envelope_log, "PASS {label} fuzz {seed} {h:016x}")
                        .map_err(|e| e.to_string())?;
                }
                other => {
                    failures += 1;
                    writeln!(envelope_log, "FAIL {label} fuzz {seed}: {other:?}")
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        let s = sp.loaded();
        let mut sim = Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: s.nav.max_accel,
                max_decel: s.nav.max_decel,
                max_omega: s.nav.max_omega,
            },
            s.gait.clone(),
            1.0 / 60.0,
        )?;
        let frame = sim.initial_frame()?;
        fs::write(
            out.join(format!("{label}-body-preview.svg")),
            render_body_preview(sp.envelope(), &frame),
        )
        .map_err(|e| e.to_string())?;
        for (v, w) in [
            (45.0, 0.0),
            (35.0, 0.08),
            (35.0, -0.08),
            (0.0, 0.30),
            (0.0, -0.30),
        ] {
            let mut sim = Simulation::new(
                Body::new(Vec2::ZERO, 0.0),
                BodyLimits {
                    max_accel: s.nav.max_accel,
                    max_decel: s.nav.max_decel,
                    max_omega: s.nav.max_omega,
                },
                s.gait.clone(),
                1.0 / 60.0,
            )?;
            let mut motor =
                MotorController::new(s.nav.motor.clone().ok_or("missing motor")?, &sim)?;
            let mut error = None;
            for _ in 0..660 {
                let intent = if v == 0.0 {
                    MotorIntent::Turn { omega: w }
                } else {
                    MotorIntent::Walk { v, omega: w }
                };
                match motor.step(&mut sim, intent).and_then(|f| {
                    if !f.violations.is_empty() {
                        return Err(format!("{:?}", f.violations));
                    }
                    check_envelope_frame(sp.envelope(), &f)
                }) {
                    Ok(()) => {}
                    Err(e) => {
                        error = Some(e);
                        break;
                    }
                }
            }
            if let Some(e) = error {
                failures += 1;
                writeln!(envelope_log, "FAIL {label} v={v} w={w}: {e}")
                    .map_err(|e| e.to_string())?;
            } else {
                writeln!(envelope_log, "PASS {label} v={v} w={w}").map_err(|e| e.to_string())?;
            }
        }
    }
    println!("scenarios=18 scale_cases=180 failures={failures}");
    if failures > 0 {
        Err(format!(
            "{failures} stage31 failures; inspect CSV and envelope.log"
        ))
    } else {
        Ok(())
    }
}
