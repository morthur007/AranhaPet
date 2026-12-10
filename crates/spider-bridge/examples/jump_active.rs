//! J2c: exercise the actual 60 Hz jump owner and export its committed timeline.
use spider_bridge::{
    canonical_reach,
    jump_runtime::{JumpRuntime, Tick},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{
        jump::{JumpPhase, SUBSTEPS_PER_TICK},
        Frame3D,
    },
    vec3::Vec3,
    Body, Vec2,
};
use spider_world::{NavCommand, Rect, Window, World, WorldConfig};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn point(out: &mut impl Write, p: Vec3) -> std::io::Result<()> {
    write!(out, "[{:.9},{:.9},{:.9}]", p.x, p.y, p.z)
}
fn pose_line(out: &mut impl Write, frame: &Frame3D, tick: u64) -> std::io::Result<()> {
    let b = frame.body;
    write!(out, "{{\"tick\":{tick},\"body\":")?;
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
        if i != 0 {
            write!(out, ",")?;
        }
        write!(out, "{{\"stance\":{},\"target\":", l.stance)?;
        point(out, l.target)?;
        write!(out, ",\"radii\":{:?},\"joints\":[", l.anatomy.radii)?;
        let g = l
            .geometry
            .as_ref()
            .map_err(|e| std::io::Error::other(format!("jump IK: {e:?}")))?;
        for (j, p) in g.joints.iter().enumerate() {
            if j != 0 {
                write!(out, ",")?;
            }
            point(out, *p)?;
        }
        write!(out, "]}}")?;
    }
    writeln!(out, "]}}")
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
fn main() -> Result<(), String> {
    let output = std::env::args().nth(1).ok_or("usage: jump_active OUTPUT")?;
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?;
    let mut csv =
        BufWriter::new(fs::File::create(out.join("active.csv")).map_err(|e| e.to_string())?);
    writeln!(
        csv,
        "case,target,range,jump_ticks,ground_ticks,flight_samples,clock,hash,postwalk_distance"
    )
    .map_err(|e| e.to_string())?;
    let mut cases = 0;
    for (heading, pos) in [
        (0.0_f64, Vec2::new(1100.0, 700.0)),
        (90.0, Vec2::new(900.0, 900.0)),
    ] {
        for distance in [20.0_f64, 50.0, 100.0] {
            let id = format!("d{distance:.0}-h{heading:.0}");
            let path = out.join(&id);
            fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            let mut poses = BufWriter::new(
                fs::File::create(path.join("poses.jsonl")).map_err(|e| e.to_string())?,
            );
            let mut trace = BufWriter::new(
                fs::File::create(path.join("ticks.csv")).map_err(|e| e.to_string())?,
            );
            writeln!(trace, "tick,phase,local_substep,stance,x,y,z,landed")
                .map_err(|e| e.to_string())?;
            let mut host = JumpRuntime::new(
                &species,
                &root.join("species/anatomy/generic.ron"),
                limits,
                world()?,
                Body::new(pos, heading.to_radians()),
            )?;
            host.tick(&[])?;
            let initial = host.clock();
            pose_line(&mut poses, host.pose().ok_or("initial pose")?, 0)
                .map_err(|e| e.to_string())?;
            let (_, evidence) = host.begin_jump("window:main", distance, 10.0)?;
            let mut flight = 0;
            while host.jumping() {
                let Tick::Jump(tick) = host.tick(&[])? else {
                    return Err("unexpected ground tick".into());
                };
                if tick.samples.len() != SUBSTEPS_PER_TICK as usize || tick.tick != host.clock() {
                    return Err("jump clock/sample mismatch".into());
                }
                for s in &tick.samples {
                    let f = &s.pose;
                    if s.phase == JumpPhase::Flight {
                        flight += 1;
                    }
                    writeln!(
                        trace,
                        "{},{:?},{},{},{:.9},{:.9},{:.9},{}",
                        tick.tick,
                        s.phase,
                        f.tick,
                        f.legs.iter().filter(|l| l.stance).count(),
                        f.body.origin.x,
                        f.body.origin.y,
                        f.body.origin.z,
                        tick.landed && f.tick == u64::from(evidence.end)
                    )
                    .map_err(|e| e.to_string())?;
                }
                let last = tick.samples.last().ok_or("missing sample")?;
                pose_line(&mut poses, &last.pose, tick.tick - initial)
                    .map_err(|e| e.to_string())?;
            }
            let landed = host.ground_state().ok_or("missing landing state")?.body.pos;
            if (landed.dist(pos) - evidence.range).abs() > 1e-7 || flight == 0 {
                return Err("landing range/flight mismatch".into());
            }
            // Observe idle handoff, then walk forward on the same rail.
            for _ in 0..15 {
                if !matches!(host.tick(&[])?, Tick::Ground { .. }) {
                    return Err("missing ground".into());
                }
                pose_line(
                    &mut poses,
                    host.pose().ok_or("ground pose")?,
                    host.clock() - initial,
                )
                .map_err(|e| e.to_string())?;
            }
            let projection = host
                .world()
                .project_visible("window:main", landed)
                .ok_or("landing projection")?;
            let rail = host.world().rail("window:main").ok_or("rail")?;
            let forward = Vec2::from_angle(heading.to_radians());
            let sign = if rail.tangent_at(projection.s).dot(forward) > 0.0 {
                1.0
            } else {
                -1.0
            };
            let target = (projection.s + sign * 150.0).rem_euclid(rail.total_length);
            host.issue(NavCommand::Goal {
                rail: "window:main".into(),
                s: target,
            })?;
            for _ in 0..120 {
                if !matches!(host.tick(&[])?, Tick::Ground { .. }) {
                    return Err("missing walking tick".into());
                }
                pose_line(
                    &mut poses,
                    host.pose().ok_or("ground pose")?,
                    host.clock() - initial,
                )
                .map_err(|e| e.to_string())?;
            }
            let stats = host.stats();
            let final_state = host.ground_state().ok_or("missing final ground state")?;
            let walked = final_state.body.pos.dist(landed);
            if stats.jumps != 1
                || stats.ground_ticks + stats.jump_ticks != host.clock()
                || host.ground_audit().frames != stats.ground_ticks
                || !host.ground_audit().passed()
                || host.transport_ticks() != 0
                || walked < 10.0
            {
                return Err(format!(
                    "active gate failed {id}: {stats:?}, walked={walked}"
                ));
            }
            writeln!(
                csv,
                "{id},{distance},{:.9},{},{},{flight},{},{:016x},{walked:.9}",
                evidence.range,
                stats.jump_ticks,
                stats.ground_ticks,
                host.clock(),
                final_state.trajectory_hash()
            )
            .map_err(|e| e.to_string())?;
            poses.flush().map_err(|e| e.to_string())?;
            trace.flush().map_err(|e| e.to_string())?;
            csv.flush().map_err(|e| e.to_string())?;
            cases += 1;
            println!(
                "PASS {id}: {stats:?}, range={:.6}, walked={walked:.6}",
                evidence.range
            );
        }
    }
    let summary=format!("status=PASS_ACTIVE_JUMP_SAMPLED\ncases={cases}/6\nworld_policy=deferred_snapshot\nbrain_connected=false\n");
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    Ok(())
}
