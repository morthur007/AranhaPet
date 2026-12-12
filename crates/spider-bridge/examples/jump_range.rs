//! J2a range map: offline candidate scan, exact J1 controls, static rail and
//! planar landing preview. Does not mutate a live Runtime or any host.
use spider_bridge::{
    canonical_reach,
    compact::{constraints, load_candidate, CANDIDATES},
    invariants::check_envelope_frame,
    jump_world::{plan_rail_jump, preview_landing},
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
use spider_world::{Rect, Window, World, WorldConfig};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn root() -> std::path::PathBuf {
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
fn export(path: &Path, plan: &JumpPlan) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    let mut poses = BufWriter::new(fs::File::create(path.join("poses.jsonl"))?);
    let mut trace = BufWriter::new(fs::File::create(path.join("substeps.csv"))?);
    writeln!(
        trace,
        "substep,time_s,phase,x,y,z,vx,vy,vz,stance,reach,gap,foot_speed,segment_rate_deg_s"
    )?;
    for sample in &plan.samples {
        let f = &sample.pose;
        let b = f.body;
        writeln!(
            trace,
            "{},{:.9},{:?},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{},{:.9},{:.9},{:.9},{:.9}",
            f.tick,
            f.tick as f64 * JUMP_DT,
            sample.phase,
            b.origin.x,
            b.origin.y,
            b.origin.z,
            sample.velocity.x,
            sample.velocity.y,
            sample.velocity.z,
            f.legs.iter().filter(|l| l.stance).count(),
            f.min_reach_margin.unwrap_or(f64::NAN),
            f.min_capsule_clearance.unwrap_or(f64::NAN),
            f.max_foot_speed,
            f.max_segment_delta_rad.to_degrees() / JUMP_DT
        )?;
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
    trace.flush()
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args.next().ok_or("usage: jump_range OUTPUT")?;
    if args.next().is_some() {
        return Err("usage: jump_range OUTPUT".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("range.csv").exists() {
        return Err("choose fresh output directory".into());
    }
    let species = CanonicalSpecies::load(&root().join("species/generic.ron"))?;
    let limits = AuditLimits::load(&root().join("species/biomechanics/generic.ron"))?;
    let max_speed = species.loaded().gait.gait.max_foot_speed;
    let world = world()?;
    let mut csv =
        BufWriter::new(fs::File::create(out.join("range.csv")).map_err(|e| e.to_string())?);
    let mut errors =
        BufWriter::new(fs::File::create(out.join("rejected.log")).map_err(|e| e.to_string())?);
    writeln!(csv, "distance,body_lengths,heading_deg,flight_ticks,flight_s,status,min_reach,min_leg_gap,min_body_gap,min_floor_gap,max_foot_speed,max_segment_rate_deg_s,peak_height_u,peak_body_speed_u_s").map_err(|e| e.to_string())?;
    let mut accepted = 0;
    let mut rejected = 0;
    let mut controls = 0;
    for (heading, pos) in [
        (0.0_f64, Vec2::new(1100.0, 700.0)),
        (90.0, Vec2::new(900.0, 900.0)),
    ] {
        let (sim, start) = fixture(&species, limits, pos, heading.to_radians())?;
        for distance in [
            20.0_f64, 40.0, 70.0, 100.0, 164.0, 246.0, 328.0, 492.0, 656.0, 820.0,
        ] {
            let mut best = None;
            for ticks in [12, 15, 18, 21, 24, 27, 30] {
                let run = || {
                    plan_rail_jump(
                        &start,
                        &world,
                        "window:main",
                        distance,
                        ticks,
                        limits,
                        max_speed,
                    )
                };
                let candidate = run().and_then(|plan| {
                    let landing = preview_landing(&sim, &plan)?;
                    check_envelope_frame(species.envelope(), &landing)?;
                    Ok(plan)
                });
                match candidate {
                    Ok(plan) => {
                        if distance <= 100.0 && ticks == 12 {
                            if plan
                                != plan_jump(
                                    &start,
                                    distance,
                                    constraints(limits),
                                    limits.min_gap,
                                    max_speed,
                                )?
                            {
                                return Err("J1 control mismatch".into());
                            }
                            controls += 1;
                        }
                        let m = plan.metrics;
                        let height = plan
                            .samples
                            .iter()
                            .map(|s| s.pose.body.origin.z)
                            .fold(0.0, f64::max);
                        let speed = plan
                            .samples
                            .iter()
                            .map(|s| s.velocity.len())
                            .fold(0.0, f64::max);
                        writeln!(csv, "{distance},{:.6},{heading},{ticks},{:.6},PASS,{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{height:.9},{speed:.9}", distance/164.0, f64::from(ticks)/60.0,m.min_reach,m.min_leg_gap,m.min_body_gap,m.min_floor_gap,m.max_foot_speed,m.max_segment_rate_deg_s).map_err(|e|e.to_string())?;
                        accepted += 1;
                        if best.is_none() {
                            if plan != run()? {
                                return Err("range replay mismatch".into());
                            }
                            best = Some(plan);
                        }
                    }
                    Err(e) => {
                        rejected += 1;
                        writeln!(errors, "d{distance}-h{heading}-t{ticks}: {e}")
                            .map_err(|e| e.to_string())?;
                        writeln!(
                            csv,
                            "{distance},{:.6},{heading},{ticks},{:.6},REJECT,,,,,,,,",
                            distance / 164.0,
                            f64::from(ticks) / 60.0
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
            }
            if let Some(plan) = best {
                export(&out.join(format!("d{distance:.0}-h{heading:.0}")), &plan)
                    .map_err(|e| e.to_string())?;
            }
            csv.flush().map_err(|e| e.to_string())?;
            errors.flush().map_err(|e| e.to_string())?;
        }
    }
    let status = if controls == 8 && accepted + rejected == 140 {
        "PASS_RANGE_DIAGNOSTIC"
    } else {
        "RANGE_REVIEW_REQUIRED"
    };
    let summary = format!("status={status}\ncontrols={controls}/8\ncandidates={}\naccepted={accepted}\nrejected={rejected}\nactive_runtime=false\n",accepted+rejected);
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    if controls != 8 || accepted + rejected != 140 {
        return Err("range diagnostic requires review".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use spider_bridge::jump_world::check_world;
    use spider_core::biomechanics::jump::{plan_jump_timed, JumpPhase, GRAVITY, LAUNCH_END};

    #[test]
    fn short_jump_world_and_landing_are_read_only() {
        let species = CanonicalSpecies::load(&root().join("species/generic.ron")).unwrap();
        let limits = AuditLimits::load(&root().join("species/biomechanics/generic.ron")).unwrap();
        let w = world().unwrap();
        let (sim, start) = fixture(&species, limits, Vec2::new(1100.0, 700.0), 0.0).unwrap();
        let original = sim.body;
        let hash = sim.trajectory_hash();
        let plan = plan_rail_jump(&start, &w, "window:main", 70.0, 12, limits, 900.0).unwrap();
        let final_frame = preview_landing(&sim, &plan).unwrap();
        assert!(
            final_frame
                .body
                .pos
                .dist(original.pos + Vec2::new(70.0, 0.0))
                < 1e-7
        );
        assert_eq!(sim.body, original);
        assert_eq!(sim.trajectory_hash(), hash);
        assert!(check_world(&plan, &w, "window:missing").is_err());
        let mut occluded = w.clone();
        occluded
            .rails
            .iter_mut()
            .find(|r| r.id == "window:main")
            .unwrap()
            .visible
            .clear();
        assert!(check_world(&plan, &occluded, "window:main").is_err());
        let mut narrow = w.clone();
        narrow.screen.max.x = 1200.0;
        assert!(check_world(&plan, &narrow, "window:main").is_err());
        let (_, corner) = fixture(&species, limits, Vec2::new(2950.0, 700.0), 0.0).unwrap();
        assert!(plan_rail_jump(&corner, &w, "window:main", 70.0, 12, limits, 900.0).is_err());
    }

    #[test]
    fn timing_extends_flight_without_changing_gravity() {
        let species = CanonicalSpecies::load(&root().join("species/generic.ron")).unwrap();
        let limits = AuditLimits::load(&root().join("species/biomechanics/generic.ron")).unwrap();
        let (_, start) = fixture(&species, limits, Vec2::ZERO, 0.0).unwrap();
        for ticks in [0, 11, 31, u32::MAX] {
            assert!(plan_jump_timed(
                &start,
                70.0,
                ticks,
                constraints(limits),
                limits.min_gap,
                900.0
            )
            .is_err());
        }
        // Moderate extension; do not require unvalidated longer distances.
        let plan =
            plan_jump_timed(&start, 70.0, 15, constraints(limits), limits.min_gap, 900.0).unwrap();
        let end = LAUNCH_END as usize + 15 * SUBSTEPS_PER_TICK as usize;
        assert_eq!(plan.samples[end].phase, JumpPhase::Land);
        assert_eq!(
            plan.samples.len(),
            (480 + 3 * SUBSTEPS_PER_TICK) as usize + 1
        );
        for pair in plan.samples[LAUNCH_END as usize..=end].windows(2) {
            assert!((pair[1].velocity.z - pair[0].velocity.z + GRAVITY * JUMP_DT).abs() < 1e-8);
        }
    }
}
