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
const RATES: [f64; 9] = [0.01, 0.02, 0.03, 0.04, 0.06, 0.08, 0.12, 0.2, 0.3];
const MODES: [&str; 3] = ["legacy", "settled", "preferred"];

#[derive(Deserialize)]
struct TurnConfig {
    cw: String,
    ccw: String,
    max_prepare_ticks: u64,
    max_recover_ticks: u64,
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
    let prep_ticks = if args.mode == "legacy" {
        0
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
        let frame = if args.mode == "preferred" && first_active.is_none() {
            sim.step_with_turn_group(omega, wanted)?
        } else {
            sim.step(0.0, omega)?
        };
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
        f(prepared.max_home_error),
        prepared.settled.to_string(),
        if args.mode == "preferred" {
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
    ])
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
    let file = fs::File::create(out.join("turn_probe.csv")).map_err(|e| e.to_string())?;
    let mut writer = BufWriter::new(file);
    writeln!(writer, "speed,walk_ticks,omega,mode,entry_tick,entry_hash,status,entry_active_group,entry_last_group,entry_stance,entry_home_error,entry_settled,prepared_home_error,prepared_settled,preferred_group,first_yaw_active_group,prepare_ticks,turn_ticks,recover_ticks,t90_total_s,t180_total_s,prefix_min_px,prepare_min_px,yaw_min_px,recover_min_px,min_px,min_tick,pair,violations,hash,error").map_err(|e| e.to_string())?;
    let mut starts = vec![(0.0, 0)];
    for speed in [15.0, 25.0, 35.0, 45.0] {
        starts.extend((60..=180).step_by(stride).map(|ticks| (speed, ticks)));
    }
    for (speed, walk_ticks) in starts {
        let (base, frames) = prefix(&species, speed, walk_ticks)?;
        for rate in RATES {
            for sign in [-1.0, 1.0] {
                let omega = rate * sign;
                for mode in MODES {
                    let visual_tick = if 60usize.is_multiple_of(stride) {
                        120
                    } else {
                        60
                    };
                    let visual = (speed - 45.0_f64).abs() < 1e-9
                        && walk_ticks == visual_tick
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
                            let mut row = vec![String::new(); 25];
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
    Ok(())
}
