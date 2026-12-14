//! Live and scripted inputs for the same Rust motor. One JSON frame per request.
use spider_bridge::procedural_gait::{GroundCommand, ProceduralGait, Species, DT};
use spider_core::{vec3::Vec3, Vec2};
use std::{
    env,
    fs::{self, File},
    io::{self, BufRead, BufWriter, Write},
    path::Path,
};

const DEMO_SEGMENT: u64 = 120;
const DEMO_MOVES: [(f64, f64, f64); 13] = [
    (0.08, 0.0, 0.0),  // aproximação
    (1.0, 0.0, 0.0),   // corrida
    (0.0, 0.0, 0.0),   // freio
    (-0.55, 0.0, 0.0), // ré
    (0.0, 0.68, 0.0),  // lateral
    (0.6, -0.6, 0.0),  // diagonal
    (0.0, 0.0, -0.8),  // giro anti-horário
    (0.0, 0.0, 0.8),   // giro horário
    (0.55, 0.4, 0.6),  // curva
    (0.55, -0.4, -0.6),
    (0.0, 0.0, 0.0),  // observação
    (0.72, 0.0, 0.0), // repartida
    (0.0, 0.0, 0.0),
];

fn demo(tick: u64) -> (f64, f64, f64) {
    DEMO_MOVES[(tick / DEMO_SEGMENT % DEMO_MOVES.len() as u64) as usize]
}

fn command(motor: &ProceduralGait, x: f64, y: f64, yaw: f64, throttle: f64) -> GroundCommand {
    let p = motor.profile();
    GroundCommand {
        velocity: Vec2::new(x, y) * (p.max_speed * throttle / x.hypot(y).max(1.0)),
        yaw_rate: p.max_yaw * yaw * throttle,
    }
}

fn point(p: Vec3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn pose(mut out: impl Write, motor: &ProceduralGait, species: Species) -> io::Result<()> {
    let f = motor.frame();
    let rig = motor.rig();
    let tick_seconds = motor.lab_tick_seconds();
    let scale = DT / tick_seconds;
    write!(
        out,
        "{{\"tick\":{},\"body\":{:?},\"angles\":{:?},\"issues\":{},\"limited\":{},\"speed\":{},\"yawRate\":{},\"tickRate\":{},",
        f.tick,
        point(f.body.origin),
        [f.body.yaw, f.body.pitch, f.body.roll, f.body.abdomen_pitch, f.body.abdomen_yaw],
        f.issues.len(),
        motor.limited(),
        motor.actual().velocity.len() * scale,
        motor.actual().yaw_rate * scale,
        tick_seconds.recip(),
    )?;
    write!(
        out,
        "\"rig\":{{\"id\":\"{}\",\"extent\":{},\"prosoma\":[{:?},{:?}],\"abdomen\":[{:?},{:?}]}},\"legs\":[",
        species.id(), rig.r_max,
        point(rig.prosoma.center), point(rig.prosoma.radii),
        point(rig.abdomen.center), point(rig.abdomen.radii),
    )?;
    for (i, leg) in f.legs.iter().enumerate() {
        if i != 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "{{\"stance\":{},\"target\":{:?},\"radii\":{:?},\"joints\":",
            leg.stance,
            point(leg.target),
            leg.anatomy.radii
        )?;
        match &leg.geometry {
            Ok(g) => write!(out, "{:?}", g.joints.map(point))?,
            Err(_) => write!(out, "null")?,
        }
        write!(out, "}}")?;
    }
    writeln!(out, "]}}")
}

fn traces(root: &Path, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(output)?;
    for species in Species::ALL {
        let mut motor = ProceduralGait::load(root, species)?;
        let mut file = BufWriter::new(File::create(
            output.join(format!("{}.jsonl", species.id())),
        )?);
        pose(&mut file, &motor, species)?;
        for tick in 0..DEMO_SEGMENT * DEMO_MOVES.len() as u64 {
            let (x, y, yaw) = demo(tick);
            motor.step_lab(command(&motor, x, y, yaw, 1.0))?;
            pose(&mut file, &motor, species)?;
        }
        file.flush()?;
    }
    Ok(())
}

fn unit(text: &str) -> Result<f64, String> {
    let value: f64 = text.parse().map_err(|_| "expected a number")?;
    if !(-1.0..=1.0).contains(&value) {
        return Err("expected a number in [-1, 1]".into());
    }
    Ok(value)
}

fn ticks(text: &str) -> Result<usize, String> {
    let count = text.parse().map_err(|_| "expected a tick count")?;
    if !(1..=32).contains(&count) {
        return Err("expected 1 to 32 ticks".into());
    }
    Ok(count)
}

fn advance(motor: &mut ProceduralGait, parts: &[&str]) -> Result<(), String> {
    match parts {
        ["step", count, x, y, yaw, throttle] => {
            let command = command(motor, unit(x)?, unit(y)?, unit(yaw)?, unit(throttle)?.abs());
            for _ in 0..ticks(count)? {
                motor.step_lab(command)?;
            }
        }
        ["demo", count, throttle] => {
            let throttle = unit(throttle)?.abs();
            for _ in 0..ticks(count)? {
                let elapsed_ticks =
                    (motor.frame().tick as f64 * motor.lab_tick_seconds() / DT) as u64;
                let (x, y, yaw) = demo(elapsed_ticks);
                motor.step_lab(command(motor, x, y, yaw, throttle))?;
            }
        }
        _ => return Err("invalid lab command".into()),
    }
    Ok(())
}

fn live(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut species = Species::Phidippus;
    let mut motor = ProceduralGait::load(root, species)?;
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let parts = line.split_whitespace().collect::<Vec<_>>();
        let result = if let ["reset", id] = parts.as_slice() {
            Species::ALL
                .into_iter()
                .find(|s| s.id() == *id)
                .ok_or_else(|| "unknown rig".to_owned())
                .and_then(|chosen| {
                    if species == chosen {
                        motor.reset();
                    } else {
                        motor = ProceduralGait::load(root, chosen)?;
                        species = chosen;
                    }
                    Ok(())
                })
        } else {
            advance(&mut motor, &parts)
        };
        match result {
            Ok(()) => pose(&mut out, &motor, species)?,
            Err(error) => writeln!(out, "ERROR {error}")?,
        }
        out.flush()?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [] => live(&root),
        [flag, path] if flag == "--replays" => traces(&root, Path::new(path)),
        _ => Err("usage: procedural_lab [--replays DIRECTORY]".into()),
    }
}
