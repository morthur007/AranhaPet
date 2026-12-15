//! Seeded independent prey population and mechanically coupled ground web.
use spider_bridge::{planar_web::PlanarWebSession, procedural_gait::DT};
use spider_core::rng::Pcg32;
use spider_eco::ground::Kind;
use std::{
    env,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};
#[path = "common/planar_web_trace.rs"]
mod planar_web_trace;
#[path = "common/procedural_perception.rs"]
mod procedural_perception;
#[path = "common/procedural_pose.rs"]
mod procedural_pose;

fn metrics(out: &mut impl Write, session: &PlanarWebSession) -> std::io::Result<()> {
    let s = session.stats();
    let n = session.needs();
    writeln!(out,"{:.3}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.5}\t{:.5}\t{:.5}",
        session.clock(),session.phase(),s.support,s.traps,session.web().edges().len(),s.spawned,s.contacts,s.captures,s.escaped,s.released,s.broken,s.repaired,s.abandoned,session.feeds(),s.silk_paid,s.wrapped,s.max_node_motion,n.energy,n.hunger,n.hydration)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let dir = args
        .next()
        .ok_or("usage: procedural_planar_web OUTPUT SEED SECONDS [--no-prey] [--replay]")?;
    let seed = args.next().ok_or("seed required")?.parse::<u64>()?;
    let seconds = args.next().ok_or("seconds required")?.parse::<u32>()?;
    if !(1..=1800).contains(&seconds) {
        return Err("seconds must be 1..=1800".into());
    }
    let mut prey = true;
    let mut replay = false;
    for flag in args {
        match flag.as_str() {
            "--no-prey" => prey = false,
            "--replay" => replay = true,
            _ => return Err(format!("unknown option {flag}").into()),
        }
    }
    let path = Path::new(&dir);
    fs::create_dir_all(path)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut session = PlanarWebSession::load(&root, seed)?;
    let mut rng = Pcg32::new(seed, 0x42495254);
    let mut next = 0.0;
    let mut timeline = BufWriter::new(File::create(path.join("metrics.tsv"))?);
    let mut events = BufWriter::new(File::create(path.join("events.tsv"))?);
    writeln!(timeline,"seconds\tphase\tsupport\ttraps\tsegments\tspawned\tcontacts\tcaptures\tescaped\treleased\tbroken\trepaired\tabandoned\tmeals\tsilk_paid\twrapped\tmax_node_motion\tenergy\thunger\thydration")?;
    writeln!(events, "seconds\tevent\tphase\tsegments\tsilk_remaining")?;
    let mut trace = if replay {
        Some(BufWriter::new(File::create(path.join("web.jsonl"))?))
    } else {
        None
    };
    if let Some(out) = &mut trace {
        planar_web_trace::pose(out, &session, 0, 4, "")?;
    }
    metrics(&mut timeline, &session)?;
    for tick in 1..=u64::from(seconds) * 240 {
        if prey && session.clock() >= next {
            // Schedule is independent of construction, web coordinates and outcomes.
            session.admit(Kind::ALL[rng.next_u32() as usize % Kind::ALL.len()]);
            next += rng.range(1.8, 3.2);
        }
        session.step()?;
        for e in session.events() {
            writeln!(
                events,
                "{:.6}\t{e:?}\t{:?}\t{}\t{:.3}",
                session.clock(),
                session.phase(),
                session.web().edges().len(),
                session.silk_remaining()
            )?;
        }
        if tick.is_multiple_of(240) {
            metrics(&mut timeline, &session)?;
        }
        if tick.is_multiple_of(4) {
            if let Some(out) = &mut trace {
                planar_web_trace::pose(out, &session, tick / 4, 4, "")?;
            }
        }
    }
    timeline.flush()?;
    events.flush()?;
    if let Some(mut out) = trace {
        out.flush()?;
    }
    println!(
        "seed={seed} seconds={:.3} dt={DT} phase={:?} meals={} stats={:?}",
        session.clock(),
        session.phase(),
        session.feeds(),
        session.stats()
    );
    Ok(())
}
