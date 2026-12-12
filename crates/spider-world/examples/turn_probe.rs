//! Stage 2.1: paired interventions on the same real post-brake state.
use serde::Deserialize;
use spider_core::{Body, BodyLimits, FrameReport, Simulation, Vec2};
use spider_render::walk::{
    render_frame_strip, render_gait_timeline, render_trail, render_walk_contact_sheet, WalkRun,
};
use spider_world::{load_species, LoadedSpecies};
use std::{
    f64::consts::PI,
    fs,
    io::{BufWriter, Write},
    path::Path,
};

const DT: f64 = 1.0 / 60.0;
const RATES: [f64; 19] = [
    0.01, 0.02, 0.03, 0.04, 0.06, 0.08, 0.12, 0.2, 0.3, 0.32, 0.34, 0.36, 0.38, 0.4, 0.5, 0.6, 0.8,
    1.0, 1.2,
];
const MODES: [&str; 5] = ["legacy", "settled", "preferred", "precise", "strict"];

#[derive(Deserialize)]
struct TurnConfig {
    cw: String,
    ccw: String,
    max_prepare_ticks: u64,
    max_recover_ticks: u64,
    prepare_home_tolerance: f64,
}

struct Stats {
    min: f64,
    tick: u64,
    pair: String,
    violations: usize,
}

fn stats(sim: &Simulation, frames: &[FrameReport]) -> Result<Stats, String> {
    let run = WalkRun {
        name: String::new(),
        frames: frames.to_vec(),
        trajectory_hash: sim.trajectory_hash(),
        dt: DT,
        neighbor_pairs: sim.neighbor_pairs.clone(),
    };
    let min = run
        .minimum_neighbor_clearance()
        .ok_or("missing clearance")?;
    Ok(Stats {
        min: min.distance_px,
        tick: min.tick,
        pair: format!("{}:{}", min.first_leg, min.second_leg),
        violations: frames.iter().map(|f| f.violations.len()).sum(),
    })
}

fn prefix(
    species: &LoadedSpecies,
    speed: f64,
    ticks: u64,
) -> Result<(Simulation, Vec<FrameReport>), String> {
    let mut sim = Simulation::new(
        Body::new(Vec2::ZERO, 0.0),
        BodyLimits {
            max_accel: species.nav.max_accel,
            max_decel: species.nav.max_decel,
            max_omega: species.nav.max_omega,
        },
        species.gait.clone(),
        DT,
    )?;
    let mut frames = vec![sim.initial_frame()?];
    for _ in 0..ticks {
        frames.push(sim.step(speed, 0.0)?);
    }
    // Bound the braking phase; do not silently proceed with a moving body.
    for _ in 0..600 {
        if sim.body.vel.abs() <= 1e-8 {
            return Ok((sim, frames));
        }
        frames.push(sim.step(0.0, 0.0)?);
    }
    Err("braking timeout".into())
}

fn settle(sim: &mut Simulation, limit: u64, frames: &mut Vec<FrameReport>) -> Result<u64, String> {
    for elapsed in 0..=limit {
        if sim.turn_entry().settled {
            return Ok(elapsed);
        }
        if elapsed < limit {
            frames.push(sim.step(0.0, 0.0)?);
        }
    }
    Err("posture settle timeout".into())
}

fn settle_precise(
    sim: &mut Simulation,
    limit: u64,
    tolerance: f64,
    frames: &mut Vec<FrameReport>,
) -> Result<u64, String> {
    for elapsed in 0..=limit {
        let entry = sim.turn_entry();
        if entry.settled && entry.max_home_error <= tolerance {
            return Ok(elapsed);
        }
        if elapsed < limit {
            frames.push(sim.step_precise_turn_prepare(tolerance)?);
        }
    }
    Err("precise posture settle timeout".into())
}

fn write_visuals(out: &Path, run: &WalkRun) -> Result<(), String> {
    for (suffix, svg) in [
        ("timeline", render_gait_timeline(run)),
        ("trail", render_trail(run)),
        ("strip", render_frame_strip(run)),
        (
            "contact",
            render_walk_contact_sheet(std::slice::from_ref(run)),
        ),
    ] {
        let path = out.join(format!("{}_{suffix}.svg", run.name));
        fs::write(&path, &svg).map_err(|e| e.to_string())?;
        let png = spider_render::png::svg_to_png(&svg, 1.0)?;
        fs::write(path.with_extension("png"), png).map_err(|e| e.to_string())?;
    }
    Ok(())
}

struct Trial<'a> {
    config: &'a TurnConfig,
    out: &'a Path,
    mode: &'a str,
    omega: f64,
    visual: bool,
}

fn trial(
    base: &Simulation,
    prefix_frames: &[FrameReport],
    args: &Trial<'_>,
) -> Result<Vec<String>, String> {
    let mut sim = base.clone();
    let entry = sim.turn_entry();
    let mut frames = Vec::new();
    let entry_tick = sim.tick;
    let precise = matches!(args.mode, "precise" | "strict");
    let preferential = matches!(args.mode, "preferred" | "precise" | "strict");
    let prep_ticks = if args.mode == "legacy" {
        0
    } else if precise {
        settle_precise(
            &mut sim,
            args.config.max_prepare_ticks,
            args.config.prepare_home_tolerance,
            &mut frames,
        )?
    } else {
        settle(&mut sim, args.config.max_prepare_ticks, &mut frames)?
    };
    let prepared = sim.turn_entry();
    let yaw_start = frames.len();
    let yaw_tick = sim.tick;
    let wanted = if args.omega > 0.0 {
        &args.config.cw
    } else {
        &args.config.ccw
    };
    let mut first_active = None;
    let mut first_trigger = String::new();
    let mut first_swing_trigger = String::new();
    let mut previous_trigger = String::new();
    let mut angle = 0.0;
    let mut t90 = None;
    // 180 degrees, with a clipped final angular command and a bounded loop.
    let max_ticks = (PI / args.omega.abs() / DT).ceil() as u64 + 2;
    for _ in 0..max_ticks {
        let remaining = PI - angle;
        if remaining <= 1e-10 {
            break;
        }
        let omega = args.omega.signum() * args.omega.abs().min(remaining / DT);
        let inspecting = preferential && first_active.is_none();
        let mut trigger = String::new();
        if inspecting {
            let triggers = sim.turn_group_triggers(omega)?;
            trigger = format!("tick={}; {triggers:?}", sim.tick + 1);
            if first_trigger.is_empty() && triggers.iter().any(|(_, needs, _, _)| *needs) {
                first_trigger = trigger.clone();
            }
        }
        let frame = if inspecting && args.mode == "strict" {
            sim.step_with_strict_turn_group(omega, wanted)
                .map_err(|error| format!("{error}; {trigger}; previous={previous_trigger}"))?
        } else if inspecting {
            sim.step_with_turn_group(omega, wanted)?
        } else {
            sim.step(0.0, omega)?
        };
        if inspecting && frame.active_group.is_some() {
            first_swing_trigger = format!("previous={previous_trigger}; current={trigger}");
        }
        if inspecting {
            previous_trigger = trigger;
        }
        if frame.body.pos.dist(base.body.pos) >= 1e-9 {
            return Err("stationary turn translated the body".into());
        }
        if first_active.is_none() {
            first_active = frame.active_group.clone();
        }
        angle += frame.body.omega.abs() * DT;
        if t90.is_none() && angle >= PI / 2.0 {
            t90 = Some(sim.tick - entry_tick);
        }
        frames.push(frame);
    }
    if angle < PI - 1e-10 {
        return Err("turn timeout".into());
    }
    let turn_ticks = sim.tick - yaw_tick;
    let t180 = sim.tick - entry_tick;
    let yaw_end = frames.len();
    // A real zero-command tick stops omega and advances any active swing.
    frames.push(sim.step(0.0, 0.0)?);
    let recover_ticks = 1 + settle(&mut sim, args.config.max_recover_ticks, &mut frames)?;
    if sim.body.pos.dist(base.body.pos) >= 1e-9 {
        return Err("recovery translated the body".into());
    }
    let prefix = stats(base, prefix_frames)?;
    let prep = if yaw_start > 0 {
        Some(stats(&sim, &frames[..yaw_start])?)
    } else {
        None
    };
    let yaw = stats(&sim, &frames[yaw_start..yaw_end])?;
    let recover = stats(&sim, &frames[yaw_end..])?;
    let phases = [&prefix, &yaw, &recover];
    let mut worst = phases
        .into_iter()
        .min_by(|a, b| a.min.total_cmp(&b.min))
        .ok_or("no phases")?;
    if let Some(p) = &prep {
        if p.min < worst.min {
            worst = p;
        }
    }
    let violations = prefix.violations
        + prep.as_ref().map_or(0, |p| p.violations)
        + yaw.violations
        + recover.violations;
    if args.visual {
        let mut all = prefix_frames.to_vec();
        all.extend(frames);
        let direction = if args.omega > 0.0 { "cw" } else { "ccw" };
        if let Err(error) = write_visuals(
            args.out,
            &WalkRun {
                name: format!("{}_{}", args.mode, direction),
                frames: all,
                trajectory_hash: sim.trajectory_hash(),
                dt: DT,
                neighbor_pairs: sim.neighbor_pairs.clone(),
            },
        ) {
            eprintln!("visual error: {error}");
        }
    }
    let opt = |s: Option<String>| s.unwrap_or_else(|| "none".into());
    let sec = |ticks: u64| format!("{:.6}", ticks as f64 * DT);
    let f = |value: f64| format!("{value:.9}");
    Ok(vec![
        "ok".into(),
        opt(entry.active_group),
        opt(entry.last_group),
        entry.stance_count.to_string(),
        f(entry.max_home_error),
        entry.settled.to_string(),
        format!("{:.12}", prepared.max_home_error),
        (prepared.settled
            && (!precise || prepared.max_home_error <= args.config.prepare_home_tolerance))
            .to_string(),
        if preferential {
            (*wanted).clone()
        } else {
            "none".into()
        },
        opt(first_active),
        prep_ticks.to_string(),
        turn_ticks.to_string(),
        recover_ticks.to_string(),
        sec(t90.ok_or("90 degree time missing")?),
        sec(t180),
        f(prefix.min),
        prep.as_ref().map_or_else(String::new, |p| f(p.min)),
        f(yaw.min),
        f(recover.min),
        f(worst.min),
        worst.tick.to_string(),
        worst.pair.clone(),
        violations.to_string(),
        format!("{:016x}", sim.trajectory_hash()),
        String::new(),
        if precise {
            format!("{:.12}", args.config.prepare_home_tolerance)
        } else {
            String::new()
        },
        first_trigger,
        first_swing_trigger,
    ])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StopAt {
    BeforeSwing,
    DuringSwing,
    QuarterTurn,
    HalfTurn,
}

struct Segment {
    angle: f64,
    first_group: String,
    active_at_stop: bool,
}

// A segment is deliberately stopped with a real command on the next tick.
// The caller must prepare the posture again before reversing direction.
fn yaw_segment(
    sim: &mut Simulation,
    frames: &mut Vec<FrameReport>,
    config: &TurnConfig,
    omega: f64,
    stop: StopAt,
) -> Result<Segment, String> {
    let wanted = if omega > 0.0 { &config.cw } else { &config.ccw };
    let origin = sim.body.pos;
    let target = if stop == StopAt::QuarterTurn {
        PI / 2.0
    } else {
        PI
    };
    let mut angle = 0.0_f64;
    let mut first = None;
    let max_ticks = (target / omega.abs() / DT).ceil() as u64 + 2;
    for _ in 0..max_ticks {
        let command = omega.signum() * omega.abs().min((target - angle.abs()) / DT);
        let frame = if first.is_none() {
            sim.step_with_strict_turn_group(command, wanted)?
        } else {
            sim.step(0.0, command)?
        };
        if frame.body.pos.dist(origin) >= 1e-9 {
            return Err("transition yaw translated the body".into());
        }
        angle += frame.body.omega * DT;
        if first.is_none() {
            first = frame.active_group.clone();
        }
        let active = frame.active_group.is_some();
        frames.push(frame);
        if stop == StopAt::BeforeSwing {
            if active {
                return Err("expected interruption before first swing".into());
            }
            return Ok(Segment {
                angle,
                first_group: "none".into(),
                active_at_stop: false,
            });
        }
        if stop == StopAt::DuringSwing && active {
            // The next tick moves the swinging feet; the interruption is not
            // merely a cancellation at the zero-displacement takeoff tick.
            let frame = sim.step(0.0, omega)?;
            if frame.body.pos.dist(origin) >= 1e-9 || frame.active_group.is_none() {
                return Err("expected active swing at interruption".into());
            }
            angle += frame.body.omega * DT;
            frames.push(frame);
            return Ok(Segment {
                angle,
                first_group: first.ok_or("missing first group")?,
                active_at_stop: true,
            });
        }
        if angle.abs() >= target - 1e-10 {
            if stop == StopAt::DuringSwing {
                return Err("no active swing reached before half-turn".into());
            }
            return Ok(Segment {
                angle,
                first_group: first.ok_or("missing first group")?,
                active_at_stop: active,
            });
        }
    }
    Err("transition yaw timeout".into())
}

fn recover_precise(
    sim: &mut Simulation,
    frames: &mut Vec<FrameReport>,
    config: &TurnConfig,
) -> Result<u64, String> {
    let pos = sim.body.pos;
    frames.push(sim.step_precise_turn_prepare(config.prepare_home_tolerance)?);
    let ticks = 1 + settle_precise(
        sim,
        config.max_recover_ticks,
        config.prepare_home_tolerance,
        frames,
    )?;
    if sim.body.pos.dist(pos) >= 1e-9 {
        return Err("recovery translated the body".into());
    }
    Ok(ticks)
}

const TRANSITIONS: [&str; 5] = [
    "cancel_before_swing",
    "cancel_during_swing",
    "reverse_during_swing",
    "walk_after_interrupt",
    "walk_after_half_turn",
];
const TRANSITION_RATES: [f64; 13] = [
    0.12, 0.2, 0.3, 0.32, 0.34, 0.36, 0.38, 0.4, 0.5, 0.6, 0.8, 1.0, 1.2,
];

fn transition_trial(
    base: &Simulation,
    prefix_frames: &[FrameReport],
    config: &TurnConfig,
    omega: f64,
    kind: &str,
) -> Result<Vec<String>, String> {
    let mut sim = base.clone();
    let mut frames = prefix_frames.to_vec();
    let prepare_ticks = settle_precise(
        &mut sim,
        config.max_prepare_ticks,
        config.prepare_home_tolerance,
        &mut frames,
    )?;
    let stop = match kind {
        "cancel_before_swing" => StopAt::BeforeSwing,
        "walk_after_half_turn" => StopAt::HalfTurn,
        _ => StopAt::DuringSwing,
    };
    let segment = yaw_segment(&mut sim, &mut frames, config, omega, stop)?;
    let stop_tick = sim.tick;
    let mut recovery_ticks = recover_precise(&mut sim, &mut frames, config)?;
    let mut reverse_angle = 0.0;
    let mut reverse_group = String::from("none");
    if kind == "reverse_during_swing" {
        let reversed = yaw_segment(&mut sim, &mut frames, config, -omega, StopAt::QuarterTurn)?;
        reverse_angle = reversed.angle;
        reverse_group = reversed.first_group;
        recovery_ticks += recover_precise(&mut sim, &mut frames, config)?;
    }
    let mut walk_distance = 0.0;
    let mut walk_ticks = 0;
    if kind.starts_with("walk_") {
        let origin = sim.body.pos;
        for _ in 0..120 {
            frames.push(sim.step(45.0, 0.0)?);
        }
        walk_ticks = 120;
        walk_distance = sim.body.pos.dist(origin);
        if (sim.body.vel - 45.0).abs() > 1e-8 || walk_distance <= 0.0 {
            return Err("walking did not resume".into());
        }
    }
    let measurement = stats(&sim, &frames)?;
    Ok(vec![
        "ok".into(),
        prepare_ticks.to_string(),
        stop_tick.to_string(),
        segment.active_at_stop.to_string(),
        segment.first_group,
        format!("{:.12}", segment.angle),
        recovery_ticks.to_string(),
        reverse_group,
        format!("{reverse_angle:.12}"),
        walk_ticks.to_string(),
        format!("{walk_distance:.9}"),
        format!("{:.9}", measurement.min),
        measurement.tick.to_string(),
        measurement.pair,
        measurement.violations.to_string(),
        format!("{:016x}", sim.trajectory_hash()),
        String::new(),
    ])
}

fn run_transitions(species: &LoadedSpecies, config: &TurnConfig, out: &Path) -> Result<(), String> {
    let file = fs::File::create(out.join("turn_transitions.csv")).map_err(|e| e.to_string())?;
    let mut writer = BufWriter::new(file);
    writeln!(writer, "speed,walk_ticks,omega,transition,entry_hash,status,prepare_ticks,stop_tick,active_at_stop,first_group,angle_rad,recovery_ticks,reverse_group,reverse_angle_rad,resume_ticks,resume_distance_px,min_px,min_tick,pair,violations,hash,error").map_err(|e| e.to_string())?;
    for (speed, ticks) in [(0.0, 0), (35.0, 60), (45.0, 120)] {
        let (base, frames) = prefix(species, speed, ticks)?;
        for rate in TRANSITION_RATES {
            for sign in [-1.0, 1.0] {
                let omega = sign * rate;
                for kind in TRANSITIONS {
                    let row = match transition_trial(&base, &frames, config, omega, kind) {
                        Ok(row) => row,
                        Err(error) => {
                            let mut row = vec![String::new(); 17];
                            row[0] = "error".into();
                            row[16] = error;
                            row
                        }
                    };
                    writeln!(
                        writer,
                        "{speed},{ticks},{omega},{kind},{:016x},{}",
                        base.trajectory_hash(),
                        row.iter().map(|s| csv(s)).collect::<Vec<_>>().join(",")
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        writer.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn csv(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn main() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let out = Path::new(args.first().ok_or("usage: turn_probe OUT [stride]")?);
    let stride = args
        .get(1)
        .map_or(Ok(10usize), |s| s.parse::<usize>())
        .map_err(|e| e.to_string())?;
    if stride == 0 || stride > 120 || !120usize.is_multiple_of(stride) || args.len() > 2 {
        return Err("stride must be a positive divisor of 120".into());
    }
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let config: TurnConfig =
        ron::from_str(&fs::read_to_string("species/turn/generic.ron").map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let species = load_species(Path::new("species/generic.ron"))?;
    if !config.prepare_home_tolerance.is_finite()
        || config.prepare_home_tolerance <= 0.0
        || config.prepare_home_tolerance > 1e-9
        || config.prepare_home_tolerance > species.gait.gait.settle_threshold
        || RATES.iter().any(|rate| *rate > species.nav.max_omega)
    {
        return Err("invalid experimental turn configuration".into());
    }
    let file = fs::File::create(out.join("turn_probe.csv")).map_err(|e| e.to_string())?;
    let mut writer = BufWriter::new(file);
    writeln!(writer, "speed,walk_ticks,omega,mode,entry_tick,entry_hash,status,entry_active_group,entry_last_group,entry_stance,entry_home_error,entry_settled,prepared_home_error,prepared_settled,preferred_group,first_yaw_active_group,prepare_ticks,turn_ticks,recover_ticks,t90_total_s,t180_total_s,prefix_min_px,prepare_min_px,yaw_min_px,recover_min_px,min_px,min_tick,pair,violations,hash,error,prepare_tolerance_px,first_trigger,first_swing_trigger").map_err(|e| e.to_string())?;
    let mut starts: Vec<(f64, u64)> = vec![(0.0, 0)];
    for speed in [15.0, 25.0, 35.0, 45.0] {
        starts.extend((60..=180).step_by(stride).map(|ticks| (speed, ticks)));
    }
    if !60usize.is_multiple_of(stride) {
        starts.push((45.0, 120));
    }
    for (speed, walk_ticks) in starts {
        let (base, frames) = prefix(&species, speed, walk_ticks)?;
        for rate in RATES {
            for sign in [-1.0, 1.0] {
                let omega = rate * sign;
                for mode in MODES {
                    let visual = (speed - 45.0_f64).abs() < 1e-9
                        && walk_ticks == 120
                        && (rate - 0.2_f64).abs() < 1e-9;
                    let args = Trial {
                        config: &config,
                        out,
                        mode,
                        omega,
                        visual,
                    };
                    let result = trial(&base, &frames, &args);
                    let fields = match result {
                        Ok(row) => row,
                        Err(error) => {
                            let mut row = vec![String::new(); 28];
                            row[0] = "error".into();
                            row[24] = error;
                            row
                        }
                    };
                    writeln!(
                        writer,
                        "{speed},{walk_ticks},{omega},{mode},{},{:016x},{}",
                        base.tick,
                        base.trajectory_hash(),
                        fields.iter().map(|s| csv(s)).collect::<Vec<_>>().join(",")
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        writer.flush().map_err(|e| e.to_string())?;
        eprintln!("completed speed={speed} walk_ticks={walk_ticks}");
    }
    writer.flush().map_err(|e| e.to_string())?;
    run_transitions(&species, &config, out)?;
    Ok(())
}
