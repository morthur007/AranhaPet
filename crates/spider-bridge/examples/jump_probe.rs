//! Offline J1: actual compact anatomy, preflight all 960 Hz samples, export
//! 60 Hz replay. No changes to canonical Runtime, world or brain.
use spider_bridge::{
    compact::{constraints, load_candidate, CANDIDATES},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{
        jump::{plan_jump, JumpPlan, JUMP_DT, SUBSTEPS_PER_TICK},
        Frame3D,
    },
    vec3::Vec3,
    Body, BodyLimits, Simulation, Vec2,
};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn initial(
    species: &CanonicalSpecies,
    limits: AuditLimits,
    heading: f64,
) -> Result<Frame3D, String> {
    let loaded = species.loaded();
    let mut sim = Simulation::new(
        Body::new(Vec2::ZERO, heading),
        BodyLimits {
            max_accel: loaded.nav.max_accel,
            max_decel: loaded.nav.max_decel,
            max_omega: loaded.nav.max_omega,
        },
        loaded.gait.clone(),
        1.0 / 60.0,
    )?;
    let mut shadow = load_candidate(
        species,
        Path::new("species/anatomy/generic.ron"),
        limits,
        Some(CANDIDATES[0]),
    )?;
    shadow.observe(&sim.initial_frame()?, sim.dt, Vec2::ZERO)
}

fn point(out: &mut impl Write, p: Vec3) -> std::io::Result<()> {
    write!(out, "[{:.9},{:.9},{:.9}]", p.x, p.y, p.z)
}

fn pose_line(out: &mut impl Write, frame: &Frame3D) -> std::io::Result<()> {
    let b = frame.body;
    write!(
        out,
        "{{\"tick\":{},\"body\":",
        frame.tick / u64::from(SUBSTEPS_PER_TICK)
    )?;
    point(out, b.origin)?;
    write!(
        out,
        ",\"angles\":[{:.9},{:.9},{:.9},{:.9},{:.9}],\"issues\":{},\"legs\":[",
        b.yaw,
        b.pitch,
        b.roll,
        b.abdomen_pitch,
        b.abdomen_yaw,
        frame.issues.len()
    )?;
    for (i, l) in frame.legs.iter().enumerate() {
        if i > 0 {
            write!(out, ",")?;
        }
        write!(out, "{{\"stance\":{},\"target\":", l.stance)?;
        point(out, l.target)?;
        write!(out, ",\"radii\":[")?;
        for (j, r) in l.anatomy.radii.iter().enumerate() {
            if j > 0 {
                write!(out, ",")?;
            }
            write!(out, "{r:.9}")?;
        }
        write!(out, "],\"joints\":")?;
        let g = l
            .geometry
            .map_err(|e| std::io::Error::other(format!("invalid jump pose: {e:?}")))?;
        write!(out, "[")?;
        for (j, p) in g.joints.into_iter().enumerate() {
            if j > 0 {
                write!(out, ",")?;
            }
            point(out, p)?;
        }
        write!(out, "]}}")?;
    }
    writeln!(out, "]}}")
}

fn record(path: &Path, plan: &JumpPlan) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| e.to_string())?;
    let mut csv =
        BufWriter::new(fs::File::create(path.join("substeps.csv")).map_err(|e| e.to_string())?);
    let mut poses =
        BufWriter::new(fs::File::create(path.join("poses.jsonl")).map_err(|e| e.to_string())?);
    writeln!(
        csv,
        "substep,time_s,phase,x,y,z,vx,vy,vz,stance,reach,gap,foot_speed,segment_rate_deg_s"
    )
    .map_err(|e| e.to_string())?;
    for s in &plan.samples {
        let f = &s.pose;
        writeln!(
            csv,
            "{},{:.9},{:?},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{},{:.9},{:.9},{:.9},{:.9}",
            f.tick,
            f.tick as f64 * JUMP_DT,
            s.phase,
            f.body.origin.x,
            f.body.origin.y,
            f.body.origin.z,
            s.velocity.x,
            s.velocity.y,
            s.velocity.z,
            f.legs.iter().filter(|l| l.stance).count(),
            f.min_reach_margin.ok_or("reach")?,
            f.min_capsule_clearance.ok_or("gap")?,
            f.max_foot_speed,
            f.max_segment_delta_rad.to_degrees() / JUMP_DT
        )
        .map_err(|e| e.to_string())?;
        if f.tick.is_multiple_of(u64::from(SUBSTEPS_PER_TICK)) {
            pose_line(&mut poses, f).map_err(|e| e.to_string())?;
        }
    }
    csv.flush().map_err(|e| e.to_string())?;
    poses.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args.next().unwrap_or_else(|| "artifacts/jump-j1".into());
    if args.next().is_some() {
        return Err("usage: jump_probe [output]".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("summary.txt").exists() {
        return Err("choose a fresh output directory".into());
    }
    let species = CanonicalSpecies::load(Path::new("species/generic.ron"))?;
    let limits = AuditLimits::load(Path::new("species/biomechanics/generic.ron"))?;
    let mut csv =
        BufWriter::new(fs::File::create(out.join("jump.csv")).map_err(|e| e.to_string())?);
    writeln!(csv,"case,distance,heading_deg,samples,min_reach,min_leg_gap,min_body_gap,min_floor_gap,max_foot_speed,max_segment_rate_deg_s,min_rear_extension,min_front_compression").map_err(|e|e.to_string())?;
    let mut passed = 0;
    let mut rejected = 0;
    for heading in [0.0_f64, 90.0] {
        let start = initial(&species, limits, heading.to_radians())?;
        for distance in [20.0_f64, 40.0, 70.0, 100.0] {
            let id = format!("d{distance:.0}-h{heading:.0}");
            let path = out.join(&id);
            fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            let run = || {
                plan_jump(
                    &start,
                    distance,
                    constraints(limits),
                    limits.min_gap,
                    species.loaded().gait.gait.max_foot_speed,
                )
            };
            match run() {
                Ok(plan) => {
                    if plan != run()? {
                        return Err(format!("jump deterministic replay mismatch {id}"));
                    }
                    record(&path, &plan)?;
                    let m = plan.metrics;
                    writeln!(csv,"{id},{distance},{heading},{},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9}",plan.samples.len(),m.min_reach,m.min_leg_gap,m.min_body_gap,m.min_floor_gap,m.max_foot_speed,m.max_segment_rate_deg_s,m.min_rear_extension,m.min_front_compression).map_err(|e|e.to_string())?;
                    passed += 1;
                }
                Err(e) => {
                    fs::write(path.join("error.txt"), &e).map_err(|e| e.to_string())?;
                    eprintln!("FAIL {id}: {e}");
                    rejected += 1;
                }
            }
            csv.flush().map_err(|e| e.to_string())?;
        }
    }
    let status = if passed == 8 && rejected == 0 {
        "PASS_OFFLINE_J1_SAMPLED"
    } else {
        "J1_REVIEW_REQUIRED"
    };
    let summary = format!("status={status}\npassed={passed}/8\nrejected={rejected}\nsubstep_hz=960\nreplay_hz=60\nactive_runtime=false\n");
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    if rejected != 0 {
        return Err("jump candidates require review".into());
    }
    Ok(())
}
