//! Validate the actual persistent motor controller, not a duplicate scheduler.
use spider_core::geometry::segment_distance;
use spider_core::{Body, BodyLimits, FrameReport, Simulation, Vec2};
use spider_world::motor::{MotorConfig, MotorController, MotorIntent, MotorPhase};
use spider_world::{load_species, LoadedSpecies};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

const DT: f64 = 1.0 / 60.0;
const RATES: [f64; 9] = [0.01, 0.02, 0.03, 0.04, 0.06, 0.08, 0.12, 0.2, 0.3];
const ANGLES: [f64; 6] = [1.0, 15.0, 45.0, 90.0, 180.0, 360.0];

#[derive(Clone)]
struct Stats {
    min: f64,
    violations: usize,
}

impl Stats {
    fn new() -> Self {
        Self {
            min: f64::INFINITY,
            violations: 0,
        }
    }

    fn observe(&mut self, sim: &Simulation, frame: &FrameReport) -> Result<(), String> {
        self.violations += frame.violations.len();
        // Same segment pairs as WalkRun::minimum_neighbor_clearance. No new geometry.
        for (a, b) in &sim.neighbor_pairs {
            let first = frame
                .legs
                .iter()
                .find(|leg| &leg.name == a)
                .ok_or("missing first leg")?;
            let second = frame
                .legs
                .iter()
                .find(|leg| &leg.name == b)
                .ok_or("missing second leg")?;
            for (p, q) in [
                (first.hip_world, first.joint_world),
                (first.joint_world, first.ik_foot_world),
            ] {
                for (r, s) in [
                    (second.hip_world, second.joint_world),
                    (second.joint_world, second.ik_foot_world),
                ] {
                    self.min = self.min.min(segment_distance(p, q, r, s));
                }
            }
        }
        Ok(())
    }
}

fn prefix(
    species: &LoadedSpecies,
    speed: f64,
    ticks: usize,
) -> Result<(Simulation, Stats), String> {
    // Exercise actual world-coordinate rounding, not just the origin.
    let mut sim = Simulation::new(
        Body::new(Vec2::new(1400.0, 700.0), std::f64::consts::FRAC_PI_2),
        BodyLimits {
            max_accel: species.nav.max_accel,
            max_decel: species.nav.max_decel,
            max_omega: species.nav.max_omega,
        },
        species.gait.clone(),
        DT,
    )?;
    let mut stats = Stats::new();
    let frame = sim.initial_frame()?;
    stats.observe(&sim, &frame)?;
    for _ in 0..ticks {
        let frame = sim.step(speed, 0.0)?;
        stats.observe(&sim, &frame)?;
    }
    Ok((sim, stats))
}

#[derive(Clone, Copy)]
struct Case {
    kind: &'static str,
    speed: f64,
    walk_ticks: usize,
    omega: f64,
    degrees: f64,
    profile: &'static str,
}

fn measure(
    base: &Simulation,
    prefix_stats: &Stats,
    config: &MotorConfig,
    case: Case,
) -> Result<Vec<String>, String> {
    let mut sim = base.clone();
    let mut motor = MotorController::new(config.clone(), &sim)?;
    let mut stats = prefix_stats.clone();
    let target = case.degrees.to_radians() * case.omega.signum();
    let mut angle = 0.0;
    let mut first_group = None;
    let mut brake_ticks = 0_u64;
    let mut prepare_ticks = 0_u64;
    let mut yaw_ticks = 0_u64;
    let mut recover_ticks = 0_u64;
    let max_ticks = (target.abs() / (case.omega.abs() * 0.5) / DT).ceil() as u64
        + config.max_prepare_ticks
        + 600;
    for _ in 0..max_ticks {
        let remaining = target - angle;
        if remaining.abs() <= 1e-8 {
            break;
        }
        let factor = if case.profile == "alternating" && yaw_ticks % 2 == 1 {
            0.5
        } else {
            1.0
        };
        let omega = remaining.signum() * (case.omega.abs() * factor).min(remaining.abs() / DT);
        let before = sim.body.pos;
        let frame = motor.step(&mut sim, MotorIntent::Turn { omega })?;
        stats.observe(&sim, &frame)?;
        match motor.phase() {
            MotorPhase::Braking => brake_ticks += 1,
            MotorPhase::PrepareTurn => prepare_ticks += 1,
            MotorPhase::Turning => {
                yaw_ticks += 1;
                if first_group.is_none() {
                    first_group = frame.active_group.clone();
                }
                angle += frame.body.omega * DT;
            }
            other => return Err(format!("unexpected turn phase: {other:?}")),
        }
        if motor.phase() != MotorPhase::Braking && frame.body.pos.dist(before) >= 1e-9 {
            return Err("non-braking stationary motor tick translated".into());
        }
    }
    if (angle - target).abs() > 1e-8 {
        return Err(format!("angle timeout: {angle} vs {target}"));
    }
    for _ in 0..=config.max_recover_ticks {
        let before = sim.body.pos;
        let frame = motor.step(&mut sim, MotorIntent::Stop)?;
        stats.observe(&sim, &frame)?;
        if frame.body.pos.dist(before) >= 1e-9 || frame.body.omega.abs() > 1e-8 {
            return Err("recovery translated or rotated".into());
        }
        if motor.phase() == MotorPhase::Walking {
            break;
        }
        recover_ticks += 1;
    }
    if motor.phase() != MotorPhase::Walking
        || sim.turn_entry().max_home_error > config.prepare_home_tolerance
    {
        return Err("recovery incomplete".into());
    }
    Ok(vec![
        "ok".into(),
        format!("{:.9}", stats.min),
        stats.violations.to_string(),
        format!("{angle:.12}"),
        brake_ticks.to_string(),
        prepare_ticks.to_string(),
        yaw_ticks.to_string(),
        recover_ticks.to_string(),
        first_group.unwrap_or_else(|| "none".into()),
        format!("{:016x}", sim.trajectory_hash()),
        String::new(),
    ])
}

fn csv(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn run_case(
    writer: &mut impl Write,
    base: &Simulation,
    stats: &Stats,
    config: &MotorConfig,
    case: Case,
) -> Result<bool, String> {
    let fields = match measure(base, stats, config, case) {
        Ok(fields) => fields,
        Err(error) => {
            let mut row = vec![String::new(); 11];
            row[0] = "error".into();
            row[10] = error;
            row
        }
    };
    let expected = if case.omega > 0.0 {
        &config.cw
    } else {
        &config.ccw
    };
    let prefix = format!(
        "{},{},{},{},{},{},{:016x},{}",
        case.kind,
        case.speed,
        case.walk_ticks,
        case.omega,
        case.degrees,
        case.profile,
        base.trajectory_hash(),
        csv(expected)
    );
    writeln!(
        writer,
        "{prefix},{}",
        fields.iter().map(|s| csv(s)).collect::<Vec<_>>().join(",")
    )
    .map_err(|e| e.to_string())?;
    Ok(fields[0] == "ok")
}

fn main() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let out = Path::new(args.first().ok_or("usage: motor_probe OUT [stride]")?);
    let stride = args
        .get(1)
        .map_or(Ok(10usize), |s| s.parse::<usize>())
        .map_err(|e| e.to_string())?;
    if stride == 0 || stride > 120 || !120usize.is_multiple_of(stride) || args.len() > 2 {
        return Err("stride must divide 120".into());
    }
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let species = load_species(Path::new("species/generic.ron"))?;
    let config = species
        .nav
        .motor
        .as_ref()
        .ok_or("motor candidate disabled")?;
    let mut writer =
        BufWriter::new(fs::File::create(out.join("motor_probe.csv")).map_err(|e| e.to_string())?);
    writeln!(writer, "kind,speed,walk_ticks,omega,degrees,profile,entry_hash,expected_group,status,min_px,violations,angle_rad,brake_ticks,prepare_ticks,yaw_ticks,recover_ticks,first_group,hash,error").map_err(|e| e.to_string())?;
    let mut starts = vec![(0.0, 0)];
    for speed in [15.0, 25.0, 35.0, 45.0] {
        starts.extend((60..=180).step_by(stride).map(|ticks| (speed, ticks)));
    }
    if !60usize.is_multiple_of(stride) {
        starts.push((45.0, 120));
    }
    let mut errors = 0;
    for (speed, walk_ticks) in starts {
        let (base, stats) = prefix(&species, speed, walk_ticks)?;
        for rate in RATES {
            for sign in [-1.0, 1.0] {
                let case = Case {
                    kind: "dense",
                    speed,
                    walk_ticks,
                    omega: rate * sign,
                    degrees: 180.0,
                    profile: "constant",
                };
                if !run_case(&mut writer, &base, &stats, config, case)? {
                    errors += 1;
                }
            }
        }
        writer.flush().map_err(|e| e.to_string())?;
    }
    for (speed, walk_ticks) in [(0.0, 0), (35.0, 60), (45.0, 120)] {
        let (base, stats) = prefix(&species, speed, walk_ticks)?;
        for rate in [0.12, 0.2, 0.3] {
            for sign in [-1.0, 1.0] {
                for degrees in ANGLES {
                    for profile in ["constant", "alternating"] {
                        let case = Case {
                            kind: "amplitude",
                            speed,
                            walk_ticks,
                            omega: rate * sign,
                            degrees,
                            profile,
                        };
                        if !run_case(&mut writer, &base, &stats, config, case)? {
                            errors += 1;
                        }
                    }
                }
            }
        }
        writer.flush().map_err(|e| e.to_string())?;
    }
    // The independent Python gate checks clearance and completeness, including
    // execution errors; preserve all rows regardless of their result.
    eprintln!("motor probe execution errors: {errors}");
    Ok(())
}
