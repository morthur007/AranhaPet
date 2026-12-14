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
            procedural_perception::write_needs(&mut *out, session.needs())?;
            procedural_perception::write_experience(out, session.brain())
        },
    )
}

fn run_trial(
    mut session: WebSession,
    directory: &Path,
    suffix: &str,
) -> Result<WebSession, Box<dyn std::error::Error>> {
    let dt = session.motor().lab_tick_seconds();
    let mut poses = BufWriter::new(File::create(
        directory.join(format!("latrodectus-teia{suffix}.jsonl")),
    )?);
    let mut log = BufWriter::new(File::create(
        directory.join(format!("teia-eventos{suffix}.tsv")),
    )?);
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
                return Ok(session);
            }
        }
    }
    Err(format!("the web trial ended in {:?}", session.phase()).into())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let directory = args
        .next()
        .ok_or("usage: procedural_web OUTPUT [--experience-demo]")?;
    let experience_demo = match args.next() {
        None => false,
        Some(flag) if flag == "--experience-demo" && args.next().is_none() => true,
        _ => return Err("usage: procedural_web OUTPUT [--experience-demo]".into()),
    };
    let directory = Path::new(&directory);
    fs::create_dir_all(directory)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if experience_demo {
        let mut log = BufWriter::new(File::create(directory.join("experience.tsv"))?);
        writeln!(
            log,
            "species\ttrial\tstrategy\tprevious\tprobability\tsuccess\tcost\tbenefit"
        )?;
        let mut layouts = BufWriter::new(File::create(directory.join("layouts.tsv"))?);
        writeln!(
            layouts,
            "trial\tstrategy\tprevious\tprobability\tsuccess\tcost\tbenefit\thub_x_u\thub_y_u\tsupport_u\tcapture_u"
        )?;
        let mut experience = spider_brain::experience::Experience::default();
        for trial in 1..=3 {
            let session = WebSession::load(&root)?.with_experience(experience);
            let session = run_trial(session, directory, &format!("-{trial}"))?;
            let (layout, result) = session.layout_feedback().ok_or("missing layout feedback")?;
            let option = layout
                .candidates
                .iter()
                .find(|c| c.strategy == result.strategy)
                .ok_or("missing layout candidate")?;
            let hub = session.web().nodes()[0];
            let silk_length = |material| {
                session
                    .web()
                    .threads()
                    .iter()
                    .filter(|strand| strand.material == material)
                    .map(|strand| strand.length)
                    .sum::<f64>()
            };
            writeln!(
                layouts,
                "{trial}\t{}\t{}\t{:.3}\t{}\t{:.3}\t{:.3}\t{:.1}\t{:.1}\t{:.1}\t{:.1}",
                result.strategy.name(),
                option.attempts,
                option.probability,
                result.success,
                result.cost,
                result.benefit,
                hub.x,
                hub.y,
                silk_length(spider_world::silk::Material::Support),
                silk_length(spider_world::silk::Material::Capture)
            )?;
            if session.feeds() == 0 {
                experience = session.brain().experience().clone();
                continue;
            }
            let decision = session.brain().decision().ok_or("missing web decision")?;
            let outcome = session.brain().outcome().ok_or("missing web feedback")?;
            let candidate = decision
                .candidates
                .iter()
                .find(|c| c.strategy == outcome.strategy)
                .ok_or("missing candidate")?;
            writeln!(
                log,
                "latrodectus_occidentalis\t{trial}\t{}\t{}\t{:.3}\t{}\t{:.3}\t{:.3}",
                outcome.strategy.name(),
                candidate.attempts,
                candidate.probability,
                outcome.success,
                outcome.cost,
                outcome.benefit
            )?;
            experience = session.brain().experience().clone();
        }
        log.flush()?;
        layouts.flush()?;
    } else {
        run_trial(WebSession::load(&root)?, directory, "")?;
    }
    Ok(())
}
