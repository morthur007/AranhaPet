//! Export the deterministic inter-plane silk trial with actual Rust poses.
use spider_bridge::procedural_web::{WebPhase, WebSession};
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

#[path = "common/web_trace.rs"]
mod web_trace;

const STRIDE: u32 = 4;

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
    web_trace::pose(&mut poses, &session, 0, &[], STRIDE, "")?;
    let mut events = Vec::new();
    for tick in 1..=(180.0 / dt).ceil() as u64 {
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
            web_trace::pose(
                &mut poses,
                &session,
                tick / u64::from(STRIDE),
                &events,
                STRIDE,
                "",
            )?;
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
