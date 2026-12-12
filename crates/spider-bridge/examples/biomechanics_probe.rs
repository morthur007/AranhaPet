//! Experimental motor replay; writes failures rather than declaring certification.
use spider_bridge::{biomechanics::load_shadow, CanonicalSpecies};
use spider_core::{
    biomechanics::{Frame3D, Shadow3D},
    Body, BodyLimits, Simulation, Vec2,
};
use spider_render::spatial::{render_spatial_obj, render_spatial_svg};
use spider_world::motor::{MotorController, MotorIntent};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn record(
    out: &Path,
    csv: &mut impl Write,
    issues: &mut impl Write,
    frame: &Frame3D,
    hash: u64,
    phase: &str,
    snapshot: bool,
) -> Result<(), String> {
    let optional = |v: Option<f64>| v.map_or_else(String::new, |x| format!("{x:.9}"));
    writeln!(
        csv,
        "{},{phase},{hash:016x},{:.9},{:.9},{:.9},{},{},{:.9},{:.9},{}",
        frame.tick,
        frame.body.origin.z,
        frame.body.pitch,
        frame.body.roll,
        optional(frame.min_reach_margin),
        optional(frame.min_capsule_clearance),
        frame.max_foot_speed,
        frame.max_segment_delta_rad,
        frame.issues.len()
    )
    .map_err(|e| e.to_string())?;
    for issue in &frame.issues {
        writeln!(issues, "{} {issue:?}", frame.tick).map_err(|e| e.to_string())?;
    }
    if snapshot {
        let name = format!("{:06}", frame.tick);
        fs::write(out.join(format!("{name}.svg")), render_spatial_svg(frame))
            .map_err(|e| e.to_string())?;
        fs::write(out.join(format!("{name}.obj")), render_spatial_obj(frame))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args
        .next()
        .unwrap_or_else(|| "artifacts/biomechanics-probe".into());
    let species_path = args.next().unwrap_or_else(|| "species/generic.ron".into());
    let anatomy_path = args
        .next()
        .unwrap_or_else(|| "species/anatomy/generic.ron".into());
    if args.next().is_some() {
        return Err("usage: biomechanics_probe [output] [species] [anatomy]".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("summary.txt").exists() {
        return Err("output already contains a completed run; choose a fresh directory".into());
    }
    let species = CanonicalSpecies::load(Path::new(&species_path))?;
    let loaded = species.loaded();
    let dt = 1.0 / 60.0;
    let mut sim = Simulation::new(
        Body::new(Vec2::ZERO, 0.0),
        BodyLimits {
            max_accel: loaded.nav.max_accel,
            max_decel: loaded.nav.max_decel,
            max_omega: loaded.nav.max_omega,
        },
        loaded.gait.clone(),
        dt,
    )?;
    let mut motor = MotorController::new(
        loaded.nav.motor.clone().ok_or("motor config required")?,
        &sim,
    )?;
    let mut shadow = load_shadow(&species, Path::new(&anatomy_path))?;
    let mut replay: Shadow3D = shadow.clone();
    let mut csv =
        BufWriter::new(fs::File::create(out.join("trace.csv")).map_err(|e| e.to_string())?);
    let mut issues =
        BufWriter::new(fs::File::create(out.join("issues.log")).map_err(|e| e.to_string())?);
    writeln!(csv,"tick,phase,planar_hash,height,pitch,roll,min_reach_margin,min_capsule_gap,max_foot_speed,max_segment_delta_rad,issues").map_err(|e|e.to_string())?;
    let initial = sim.initial_frame()?;
    let frame = shadow.observe(&initial, dt, Vec2::ZERO)?;
    if replay.observe(&initial, dt, Vec2::ZERO)? != frame {
        return Err("initial shadow mismatch".into());
    }
    record(
        out,
        &mut csv,
        &mut issues,
        &frame,
        sim.trajectory_hash(),
        "initial",
        true,
    )?;
    let mut issue_count = frame.issues.len();
    let mut planar_issues = initial.violations.len();
    let phases = [
        ("idle", 60, MotorIntent::Stop),
        (
            "walk",
            240,
            MotorIntent::Walk {
                v: 45.0,
                omega: 0.0,
            },
        ),
        ("stop", 240, MotorIntent::Stop),
        ("cw", 360, MotorIntent::Turn { omega: 0.2 }),
        ("recover", 240, MotorIntent::Stop),
        ("ccw", 360, MotorIntent::Turn { omega: -0.2 }),
        ("recover", 240, MotorIntent::Stop),
        (
            "run",
            240,
            MotorIntent::Walk {
                v: 200.0,
                omega: 0.0,
            },
        ),
        ("stop", 240, MotorIntent::Stop),
    ];
    for (name, ticks, intent) in phases {
        for i in 0..ticks {
            let f = motor
                .step(&mut sim, intent)
                .map_err(|e| format!("{name} tick {}: {e}", sim.tick))?;
            let before = sim.trajectory_hash();
            let g = shadow.observe(&f, dt, Vec2::ZERO)?;
            if g != replay.observe(&f, dt, Vec2::ZERO)? || sim.trajectory_hash() != before {
                return Err(format!("shadow mismatch at tick {}", f.tick));
            }
            issue_count += g.issues.len();
            planar_issues += f.violations.len();
            record(
                out,
                &mut csv,
                &mut issues,
                &g,
                before,
                name,
                i % 30 == 0 || i + 1 == ticks,
            )?;
        }
    }
    csv.flush().map_err(|e| e.to_string())?;
    issues.flush().map_err(|e| e.to_string())?;
    let summary=format!("status=DIAGNOSTIC_ONLY\nticks={}\nplanar_hash={:016x}\nplanar_issues={planar_issues}\nspatial_issues={issue_count}\npaired_shadow=identical\n",sim.tick,sim.trajectory_hash());
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    Ok(())
}
