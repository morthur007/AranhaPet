//! J2b calibration and 60 Hz replay; keeps every 960 Hz force sample.
use spider_bridge::{
    canonical_reach,
    compact::{load_candidate, CANDIDATES},
    dynamic_jump::{spring_candidates, SpringContext},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{
        jump::{dynamics::SpringJump, JUMP_DT, SUBSTEPS_PER_TICK},
        Frame3D,
    },
    vec3::Vec3,
    Body, BodyLimits, Simulation, Vec2,
};
use spider_world::{Rect, Window, World, WorldConfig};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn fixture(
    species: &CanonicalSpecies,
    limits: AuditLimits,
    pos: Vec2,
    heading: f64,
) -> Result<(Simulation, Frame3D), String> {
    let loaded = species.loaded();
    let mut sim = Simulation::new(
        Body::new(pos, heading),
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
        &root().join("species/anatomy/generic.ron"),
        limits,
        Some(CANDIDATES[0]),
    )?;
    let initial = sim.initial_frame()?;
    let pose = shadow.observe(&initial, sim.dt, Vec2::ZERO)?;
    Ok((sim, pose))
}
fn world() -> Result<World, String> {
    World::build(
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(4000.0, 3400.0))?,
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(3000.0, 2700.0))?,
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        canonical_reach(),
    )
    .map_err(|e| e.to_string())
}
fn point(out: &mut impl Write, p: Vec3) -> std::io::Result<()> {
    write!(out, "[{:.9},{:.9},{:.9}]", p.x, p.y, p.z)
}
fn export(path: &Path, jump: &SpringJump) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    let mut poses = BufWriter::new(fs::File::create(path.join("poses.jsonl"))?);
    let mut trace = BufWriter::new(fs::File::create(path.join("dynamics.csv"))?);
    writeln!(trace, "substep,time_s,phase,x,z,vx,vz,reaction_x_per_mass,reaction_z_per_mass,compression,rear_force_per_leg_mass,stance,reach,gap,foot_speed,segment_rate_deg_s")?;
    for (sample, d) in jump.plan.samples.iter().zip(&jump.dynamics) {
        let f = &sample.pose;
        let b = f.body;
        writeln!(trace, "{},{:.9},{:?},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{},{:.9},{:.9},{:.9},{:.9}", d.substep, f.tick as f64 * JUMP_DT, d.phase, d.x, d.z, d.vx, d.vz, d.reaction_x, d.reaction_z, d.compression, d.rear_force_per_leg_mass, f.legs.iter().filter(|l| l.stance).count(), f.min_reach_margin.unwrap_or(f64::NAN), f.min_capsule_clearance.unwrap_or(f64::NAN), f.max_foot_speed, f.max_segment_delta_rad.to_degrees()/JUMP_DT)?;
        if !f.tick.is_multiple_of(u64::from(SUBSTEPS_PER_TICK)) {
            continue;
        }
        write!(
            poses,
            "{{\"tick\":{},\"body\":",
            f.tick / u64::from(SUBSTEPS_PER_TICK)
        )?;
        point(&mut poses, b.origin)?;
        write!(
            poses,
            ",\"angles\":[{:.9},{:.9},{:.9},{:.9},{:.9}],\"issues\":{},\"legs\":[",
            b.yaw,
            b.pitch,
            b.roll,
            b.abdomen_pitch,
            b.abdomen_yaw,
            f.issues.len()
        )?;
        for (i, l) in f.legs.iter().enumerate() {
            if i != 0 {
                write!(poses, ",")?;
            }
            write!(poses, "{{\"stance\":{},\"target\":", l.stance)?;
            point(&mut poses, l.target)?;
            write!(poses, ",\"radii\":{:?},\"joints\":[", l.anatomy.radii)?;
            let g = l
                .geometry
                .as_ref()
                .map_err(|e| std::io::Error::other(format!("jump IK: {e:?}")))?;
            for (j, p) in g.joints.iter().enumerate() {
                if j != 0 {
                    write!(poses, ",")?;
                }
                point(&mut poses, *p)?;
            }
            write!(poses, "]}}")?;
        }
        writeln!(poses, "]}}")?;
    }
    poses.flush()?;
    trace.flush()?;
    fs::write(
        path.join("evidence.txt"),
        format!("{:#?}\n{:#?}\n", jump.evidence, jump.plan.metrics),
    )
}

fn main() -> Result<(), String> {
    let output = std::env::args().nth(1).ok_or("usage: jump_spring OUTPUT")?;
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("spring.csv").exists() {
        return Err("choose fresh output directory".into());
    }
    let species = CanonicalSpecies::load(&root().join("species/generic.ron"))?;
    let limits = AuditLimits::load(&root().join("species/biomechanics/generic.ron"))?;
    let world = world()?;
    let mut csv =
        BufWriter::new(fs::File::create(out.join("spring.csv")).map_err(|e| e.to_string())?);
    let mut rejects =
        BufWriter::new(fs::File::create(out.join("rejected.log")).map_err(|e| e.to_string())?);
    writeln!(csv, "heading_deg,compression,angle_deg,stiffness_per_mass,status,range,prep_ms,flight_ms,peak_height,launch_speed,energy,kinetic,dissipated,remaining,landing_kinetic,rear_preload,rear_extension,front_compression,min_reach,min_leg_gap,min_body_gap,min_floor_gap,max_foot_speed,max_segment_rate_deg_s,peak_normal,peak_friction").map_err(|e| e.to_string())?;
    let mut accepted = 0;
    let mut rejected = 0;
    let mut best_range = 0.0_f64;
    let mut classifications = Vec::new();
    let mut searches = 0;
    for (heading, pos) in [
        (0.0_f64, Vec2::new(1100.0, 700.0)),
        (90.0, Vec2::new(900.0, 900.0)),
    ] {
        let (sim, pose) = fixture(&species, limits, pos, heading.to_radians())?;
        let ctx = SpringContext {
            sim: &sim,
            pose: &pose,
            world: &world,
            rail_id: "window:main",
            envelope: species.envelope(),
            limits,
        };
        let mut best: Option<SpringJump> = None;
        let mut flags = Vec::new();
        for cfg in spring_candidates() {
            let id = format!(
                "c{}-a{}-k{}-h{heading:.0}",
                cfg.compression, cfg.angle_deg, cfg.stiffness_per_mass
            );
            match ctx.plan(cfg) {
                Ok(jump) => {
                    let e = jump.evidence;
                    let m = jump.plan.metrics;
                    writeln!(csv, "{heading},{},{},{},PASS,{:.9},{:.6},{:.6},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9}", cfg.compression, cfg.angle_deg, cfg.stiffness_per_mass, e.range, f64::from(e.prep_end)*JUMP_DT*1000.0, f64::from(e.front_touch-e.release)*JUMP_DT*1000.0, e.peak_height, e.launch_speed, e.preload_energy, e.launch_kinetic, e.dissipated_spring_energy, e.remaining_energy, e.landing_dissipated_kinetic, e.min_rear_preload, m.min_rear_extension, m.min_front_compression, m.min_reach, m.min_leg_gap, m.min_body_gap, m.min_floor_gap, m.max_foot_speed, m.max_segment_rate_deg_s, e.peak_normal_per_mass, e.peak_friction_ratio).map_err(|e| e.to_string())?;
                    flags.push(true);
                    accepted += 1;
                    best_range = best_range.max(e.range);
                    if best.as_ref().is_none_or(|b| e.range > b.evidence.range) {
                        if jump != ctx.plan(cfg)? {
                            return Err(format!("nondeterministic spring {id}"));
                        }
                        best = Some(jump);
                    }
                }
                Err(error) => {
                    flags.push(false);
                    rejected += 1;
                    writeln!(rejects, "{id}: {error}").map_err(|e| e.to_string())?;
                    writeln!(
                        csv,
                        "{heading},{},{},{},REJECT,,,,,,,,,,,,,,,,,,,,,",
                        cfg.compression, cfg.angle_deg, cfg.stiffness_per_mass
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        if let Some(jump) = best {
            export(&out.join(format!("best-h{heading:.0}")), &jump).map_err(|e| e.to_string())?;
        }
        for distance in [20.0, 50.0, 100.0] {
            match ctx.search(distance, 10.0) {
                Ok((cfg, jump)) => {
                    if (jump.evidence.range - distance).abs() > 10.0 || jump != ctx.plan(cfg)? {
                        return Err("spring target search replay mismatch".into());
                    }
                    searches += 1;
                    export(
                        &out.join(format!("target-{distance:.0}-h{heading:.0}")),
                        &jump,
                    )
                    .map_err(|e| e.to_string())?;
                }
                Err(error) => {
                    writeln!(rejects, "target-{distance:.0}-h{heading:.0}: {error}")
                        .map_err(|e| e.to_string())?;
                    eprintln!("target-{distance:.0}-h{heading:.0}: {error}");
                }
            }
        }
        classifications.push(flags);
        csv.flush().map_err(|e| e.to_string())?;
        rejects.flush().map_err(|e| e.to_string())?;
    }
    let mirrored = classifications.len() == 2 && classifications[0] == classifications[1];
    let passed = accepted + rejected == 192 && accepted > 0 && searches == 6 && mirrored;
    let status = if passed {
        "PASS_DYNAMIC_SAMPLED"
    } else {
        "DYNAMIC_REVIEW_REQUIRED"
    };
    let summary = format!("status={status}\naccepted={accepted}\nrejected={rejected}\nmirrored={mirrored}\nsearches={searches}/6\nmax_range={best_range:.9}\nactive_runtime=false\n");
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    if !passed {
        return Err("spring sampled gate requires review".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use spider_core::biomechanics::jump::dynamics::SpringJumpConfig;

    #[test]
    fn loading_extends_time_energy_and_range_without_moving_planar_state() {
        let species = CanonicalSpecies::load(&root().join("species/generic.ron"))
            .expect("valid spring bridge test fixture or trajectory");
        let limits = AuditLimits::load(&root().join("species/biomechanics/generic.ron"))
            .expect("valid spring bridge test fixture or trajectory");
        let world = world().expect("valid spring bridge test fixture or trajectory");
        let (sim, pose) = fixture(&species, limits, Vec2::new(1100.0, 700.0), 0.0)
            .expect("valid spring bridge test fixture or trajectory");
        let hash = sim.trajectory_hash();
        let ctx = SpringContext {
            sim: &sim,
            pose: &pose,
            world: &world,
            rail_id: "window:main",
            envelope: species.envelope(),
            limits,
        };
        let small = ctx
            .plan(SpringJumpConfig {
                compression: 4.0,
                ..SpringJumpConfig::default()
            })
            .expect("valid spring bridge test fixture or trajectory");
        let medium = ctx
            .plan(SpringJumpConfig::default())
            .expect("valid spring bridge test fixture or trajectory");
        assert!(medium.evidence.range > small.evidence.range);
        assert!(medium.evidence.prep_end > small.evidence.prep_end);
        assert_eq!(
            medium.evidence.preload_energy,
            4.0 * small.evidence.preload_energy
        );
        assert!(medium.evidence.min_rear_preload > small.evidence.min_rear_preload);
        assert!(
            medium.plan.metrics.min_rear_extension > 0.0
                && medium.plan.metrics.min_front_compression > 0.0
        );
        assert_eq!(sim.tick, 0);
        assert_eq!(sim.trajectory_hash(), hash);
        assert!(ctx.search(820.0, 1.0).is_err());
    }

    #[test]
    fn loading_backward_must_not_cross_rail_vertex() {
        let species = CanonicalSpecies::load(&root().join("species/generic.ron"))
            .expect("valid spring bridge test fixture or trajectory");
        let limits = AuditLimits::load(&root().join("species/biomechanics/generic.ron"))
            .expect("valid spring bridge test fixture or trajectory");
        let world = world().expect("valid spring bridge test fixture or trajectory");
        let (sim, pose) = fixture(&species, limits, Vec2::new(902.0, 700.0), 0.0)
            .expect("valid spring bridge test fixture or trajectory");
        let ctx = SpringContext {
            sim: &sim,
            pose: &pose,
            world: &world,
            rail_id: "window:main",
            envelope: species.envelope(),
            limits,
        };
        assert!(ctx.plan(SpringJumpConfig::default()).is_err());
        assert_eq!(sim.tick, 0);
    }
}
