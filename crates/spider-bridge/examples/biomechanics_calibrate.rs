//! Paired anatomy grid over one actual motor trajectory. No candidate is promoted.
use spider_bridge::{
    biomechanics::{load_shadow_candidate, AnatomyOverrides},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{Body, BodyLimits, Simulation, Vec2};
use spider_world::motor::{MotorController, MotorIntent};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn main() -> Result<(), String> {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "artifacts/stage22-calibration".into());
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("grid.csv").exists() {
        return Err("choose a new output directory".into());
    }
    let species = CanonicalSpecies::load(Path::new("species/generic.ron"))?;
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
    let mut motor = MotorController::new(loaded.nav.motor.clone().ok_or("motor required")?, &sim)?;
    let mut frames = vec![sim.initial_frame()?];
    let phases = [
        (60, MotorIntent::Stop),
        (
            240,
            MotorIntent::Walk {
                v: 45.0,
                omega: 0.0,
            },
        ),
        (240, MotorIntent::Stop),
        (360, MotorIntent::Turn { omega: 0.2 }),
        (240, MotorIntent::Stop),
        (360, MotorIntent::Turn { omega: -0.2 }),
        (240, MotorIntent::Stop),
        (
            240,
            MotorIntent::Walk {
                v: 200.0,
                omega: 0.0,
            },
        ),
        (240, MotorIntent::Stop),
    ];
    for (ticks, intent) in phases {
        for _ in 0..ticks {
            let frame = motor.step(&mut sim, intent)?;
            if !frame.violations.is_empty() {
                return Err(format!("planar violation at {}", frame.tick));
            }
            frames.push(frame);
        }
    }
    let limits = AuditLimits::load(Path::new("species/biomechanics/generic.ron"))?;
    let anatomy = Path::new("species/anatomy/generic.ron");
    let mut csv =
        BufWriter::new(fs::File::create(out.join("grid.csv")).map_err(|e| e.to_string())?);
    writeln!(
        csv,
        "id,length_factor,height,bend_profile,{}",
        Audit::HEADER
    )
    .map_err(|e| e.to_string())?;
    let mut passed = 0;
    let mut count = 0;
    for factor in [1.0, 1.05, 1.10, 1.15] {
        for height in [24.0, 32.0, 40.0] {
            for (bend, proximal, distal) in [("base", 0.18, -0.22), ("flexed", 0.32, -0.36)] {
                count += 1;
                let id = format!("candidate-{count:02}");
                let mut shadow = load_shadow_candidate(
                    &species,
                    anatomy,
                    AnatomyOverrides {
                        height: Some(height),
                        length_factor: Some(factor),
                        proximal_bend: Some(proximal),
                        distal_bend: Some(distal),
                    },
                )?;
                let mut audit = Audit::default();
                let mut log = BufWriter::new(
                    fs::File::create(out.join(format!("{id}-issues.log")))
                        .map_err(|e| e.to_string())?,
                );
                for frame in &frames {
                    let pose = shadow.observe(frame, dt, Vec2::ZERO)?;
                    audit.observe(&pose, limits, dt, &mut log)?;
                }
                log.flush().map_err(|e| e.to_string())?;
                audit.write_joints(
                    fs::File::create(out.join(format!("{id}-joints.csv")))
                        .map_err(|e| e.to_string())?,
                )?;
                if audit.passed() {
                    passed += 1;
                }
                writeln!(csv, "{id},{factor},{height},{bend},{}", audit.csv())
                    .map_err(|e| e.to_string())?;
                csv.flush().map_err(|e| e.to_string())?;
            }
        }
    }
    let report = format!("status=DIAGNOSTIC_ONLY\ncandidates={count}\npassed={passed}\nframes_per_candidate={}\nplanar_hash={:016x}\n",frames.len(),sim.trajectory_hash());
    fs::write(out.join("summary.txt"), &report).map_err(|e| e.to_string())?;
    print!("{report}");
    Ok(())
}
