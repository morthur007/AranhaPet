//! Export reproducible active-hunt trials using the same pose stream as the lab.
use spider_bridge::{
    procedural_gait::Species,
    procedural_hunt::{Hunt, HuntPhase},
};
use spider_core::Vec2;
use spider_eco::ground::Kind;
use std::{
    env,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

#[path = "common/procedural_pose.rs"]
mod procedural_pose;

fn xy(p: Vec2) -> [f64; 2] {
    [p.x, p.y]
}

fn write(out: &mut impl Write, hunt: &Hunt, species: Species, tick: u64) -> std::io::Result<()> {
    let mut frame = hunt.frame().clone();
    frame.tick = tick;
    procedural_pose::write_pose(out, &frame, hunt.motor(), species, |out| {
        write!(
            out,
            ",\"hunt\":{{\"phase\":\"{:?}\",\"events\":[",
            hunt.phase()
        )?;
        for (i, event) in hunt.events().iter().enumerate() {
            if i != 0 {
                write!(out, ",")?;
            }
            write!(out, "\"{event:?}\"")?;
        }
        write!(out, "],\"prey\":[")?;
        for (i, prey) in hunt.prey().iter().enumerate() {
            if i != 0 {
                write!(out, ",")?;
            }
            write!(out, "{{\"kind\":\"{}\",\"state\":\"{:?}\",\"position\":{:?},\"radius\":{},\"nutrition\":{}}}",
                prey.kind.id(), prey.state, procedural_pose::point(prey.position), prey.radius(), prey.nutrition)?;
        }
        write!(out, "],\"obstacles\":[")?;
        for (i, rect) in hunt.arena().obstacles().iter().enumerate() {
            if i != 0 {
                write!(out, ",")?;
            }
            write!(out, "{:?}", [xy(rect.min), xy(rect.max)])?;
        }
        write!(out, "]}}")
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = env::args_os()
        .nth(1)
        .ok_or("usage: procedural_hunt OUTPUT")?;
    let dir = Path::new(&dir);
    fs::create_dir_all(dir)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut summary = BufWriter::new(File::create(dir.join("summary.tsv"))?);
    writeln!(
        summary,
        "species\tprey\tseconds\tattacks\tescapes\tterminal"
    )?;
    for (species, kind) in [
        (Species::Phidippus, Kind::Fly),
        (Species::Phidippus, Kind::Ant),
        (Species::Trochosa, Kind::Cricket),
        (Species::Trochosa, Kind::Caterpillar),
    ] {
        let mut hunt = Hunt::load(&root, species, kind)?;
        let mut trace = BufWriter::new(File::create(dir.join(format!(
            "{}-{}.jsonl",
            species.id(),
            kind.id()
        )))?);
        let mut attacks = 0;
        let mut escapes = 0;
        let mut tick = 0;
        let dt = hunt.motor().lab_tick_seconds();
        write(&mut trace, &hunt, species, tick)?;
        while hunt.phase() != HuntPhase::Done && tick < (12.0 / dt) as u64 {
            hunt.step()?;
            tick += 1;
            for event in hunt.events() {
                match event {
                    spider_eco::ground::Event::Attacked => attacks += 1,
                    spider_eco::ground::Event::Escaped => escapes += 1,
                    _ => {}
                }
            }
            write(&mut trace, &hunt, species, tick)?;
        }
        trace.flush()?;
        writeln!(
            summary,
            "{}\t{}\t{:.3}\t{attacks}\t{escapes}\t{:?}",
            species.id(),
            kind.id(),
            tick as f64 * dt,
            hunt.phase()
        )?;
        if hunt.phase() != HuntPhase::Done {
            return Err(format!(
                "{} / {}: did not finish feeding ({:?})",
                species.id(),
                kind.id(),
                hunt.phase()
            )
            .into());
        }
    }
    summary.flush()?;
    Ok(())
}
