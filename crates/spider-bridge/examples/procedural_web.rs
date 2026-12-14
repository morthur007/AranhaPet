//! Export the deterministic inter-plane silk trial with actual Rust poses.
use spider_bridge::{
    procedural_gait::Species,
    procedural_web::{WebEvent, WebPhase, WebSession},
};
use spider_eco::cross_plane::VisitorState;
use std::{
    env,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

#[path = "common/procedural_perception.rs"]
mod procedural_perception;
#[path = "common/procedural_pose.rs"]
mod procedural_pose;

const STRIDE: u32 = 5;

fn pose(
    mut out: impl Write,
    session: &WebSession,
    tick: u64,
    events: &[WebEvent],
) -> std::io::Result<()> {
    let mut frame = session.frame().clone();
    frame.tick = tick;
    let web = session.web();
    procedural_pose::write_pose(
        &mut out,
        &frame,
        session.motor(),
        Species::Latrodectus,
        STRIDE,
        |out| {
            write!(
                out,
                ",\"web\":{{\"phase\":\"{:?}\",\"silk\":{},\"events\":[",
                session.phase(),
                session.silk_remaining()
            )?;
            for (i, event) in events.iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                write!(out, "\"{event:?}\"")?;
            }
            write!(out, "],\"strands\":[")?;
            for (i, thread) in web.threads().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                let points = thread.ends.map(|node| {
                    let p = web.nodes()[node];
                    [p.x, p.y]
                });
                write!(
                    out,
                    "{{\"points\":{:?},\"material\":\"{}\",\"condition\":{},\"load\":{}}}",
                    points,
                    thread.material.name(),
                    thread.condition,
                    thread.tension / thread.strength
                )?;
            }
            write!(out, "],\"drawing\":")?;
            if let Some((a, b, material)) = session.drawing() {
                write!(
                    out,
                    "{{\"points\":{:?},\"material\":\"{}\"}}",
                    [[a.x, a.y], [b.x, b.y]],
                    material.name()
                )?;
            } else {
                write!(out, "null")?;
            }
            write!(out, ",\"visitors\":[")?;
            for (i, visitor) in session.visitors().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                let visible = !visitor.finished() && visitor.state != VisitorState::Consumed;
                write!(out, "{{\"kind\":\"{}\",\"state\":\"{:?}\",\"position\":{:?},\"radius\":{},\"nutrition\":{},\"lane\":{:?},\"visible\":{visible}}}",
                visitor.kind.id(), visitor.state, procedural_pose::point(visitor.position), visitor.radius,
                visitor.nutrition, visitor.lane.map(procedural_pose::point))?;
            }
            write!(out, "]}}")?;
            let sense = session.perception();
            let ids = 0..session.visitors().len() as u64;
            let target = ids
                .clone()
                .rev()
                .find(|&id| sense.live(id).is_some())
                .or_else(|| ids.rev().find(|&id| sense.track(id).is_some()));
            procedural_perception::write_senses(&mut *out, sense, target, session.active_cue())?;
            procedural_perception::write_needs(out, session.needs())
        },
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = env::args_os()
        .nth(1)
        .ok_or("usage: procedural_web OUTPUT")?;
    let directory = Path::new(&directory);
    fs::create_dir_all(directory)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut session = WebSession::load(&root)?;
    let dt = session.motor().lab_tick_seconds();
    let mut poses = BufWriter::new(File::create(directory.join("latrodectus-teia.jsonl"))?);
    let mut log = BufWriter::new(File::create(directory.join("teia-eventos.tsv"))?);
    writeln!(log, "seconds\tphase\tevent\tstrands\tsilk_remaining")?;
    pose(&mut poses, &session, 0, &[])?;
    let mut events = Vec::new();
    for tick in 1..=30_000_u64 {
        session.step()?;
        for &event in session.events() {
            writeln!(
                log,
                "{:.3}\t{:?}\t{event:?}\t{}\t{:.1}",
                tick as f64 * dt,
                session.phase(),
                session.web().threads().len(),
                session.silk_remaining()
            )?;
            events.push(event);
        }
        if tick.is_multiple_of(u64::from(STRIDE)) {
            pose(&mut poses, &session, tick / u64::from(STRIDE), &events)?;
            events.clear();
            if session.phase() == WebPhase::Done {
                poses.flush()?;
                log.flush()?;
                return Ok(());
            }
        }
    }
    Err(format!("the web trial ended in {:?}", session.phase()).into())
}
