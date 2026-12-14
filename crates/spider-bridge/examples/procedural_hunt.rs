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

#[path = "common/procedural_perception.rs"]
mod procedural_perception;
#[path = "common/procedural_pose.rs"]
mod procedural_pose;

fn xy(p: Vec2) -> [f64; 2] {
    [p.x, p.y]
}

fn write(
    out: &mut impl Write,
    hunt: &Hunt,
    species: Species,
    tick: u64,
    speed_bl_s: f64,
) -> std::io::Result<()> {
    let mut frame = hunt.frame().clone();
    frame.tick = tick;
    procedural_pose::write_pose(out, &frame, hunt.motor(), species, 1, |out| {
        write!(
            out,
            ",\"hunt\":{{\"phase\":\"{:?}\",\"speedBL\":{speed_bl_s},\"events\":[",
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
            write!(out, "{{\"kind\":\"{}\",\"state\":\"{:?}\",\"position\":{:?},\"radius\":{},\"nutrition\":{},\"heading\":{}}}",
                prey.kind.id(), prey.state, procedural_pose::point(prey.position), prey.radius(), prey.nutrition, prey.heading())?;
        }
        write!(out, "],\"obstacles\":[")?;
        for (i, rect) in hunt.arena().obstacles().iter().enumerate() {
            if i != 0 {
                write!(out, ",")?;
            }
            write!(out, "{:?}", [xy(rect.min), xy(rect.max)])?;
        }
        write!(out, "]}}")?;
        procedural_perception::write_senses(&mut *out, hunt.perception(), Some(0), None)?;
        procedural_perception::write_needs(&mut *out, hunt.needs())?;
        procedural_perception::write_experience(out, hunt.brain())
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let dir = args
        .next()
        .ok_or("usage: procedural_hunt OUTPUT [--rest-demo|--experience-demo]")?;
    let mode = args.next();
    if args.next().is_some()
        || mode
            .as_ref()
            .is_some_and(|flag| flag != "--rest-demo" && flag != "--experience-demo")
    {
        return Err("usage: procedural_hunt OUTPUT [--rest-demo|--experience-demo]".into());
    }
    let rest_demo = mode.as_ref().is_some_and(|flag| flag == "--rest-demo");
    let experience_demo = mode
        .as_ref()
        .is_some_and(|flag| flag == "--experience-demo");
    let dir = Path::new(&dir);
    fs::create_dir_all(dir)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut summary = BufWriter::new(File::create(dir.join("summary.tsv"))?);
    writeln!(
        summary,
        "species\tprey\tseconds\tattacks\tescapes\tterminal"
    )?;
    let mut learning = if experience_demo {
        let mut file = BufWriter::new(File::create(dir.join("experience.tsv"))?);
        writeln!(
            file,
            "species\ttrial\tstrategy\tprevious\tprobability\tsuccess\tcost\tbenefit"
        )?;
        Some(file)
    } else {
        None
    };
    let scenarios: &[_] = if rest_demo {
        &[(Species::Trochosa, Kind::Cricket)]
    } else if experience_demo {
        &[
            (Species::Phidippus, Kind::Fly),
            (Species::Trochosa, Kind::Cricket),
        ]
    } else {
        &[
            (Species::Phidippus, Kind::Fly),
            (Species::Phidippus, Kind::Ant),
            (Species::Trochosa, Kind::Cricket),
            (Species::Trochosa, Kind::Caterpillar),
        ]
    };
    for &(species, kind) in scenarios {
        let mut experience = spider_brain::experience::Experience::default();
        for trial in 1..=if experience_demo { 3 } else { 1 } {
            let mut hunt = Hunt::load(&root, species, kind)?.with_experience(experience);
            if rest_demo {
                let initial = spider_brain::physiology::Needs {
                    energy: 0.24,
                    fatigue: 0.76,
                    ..hunt.needs()
                };
                hunt = hunt.with_initial_needs(initial)?;
            }
            let suffix = if experience_demo {
                format!("-{trial}")
            } else {
                String::new()
            };
            let mut trace = BufWriter::new(File::create(dir.join(format!(
                "{}-{}{suffix}.jsonl",
                species.id(),
                kind.id()
            )))?);
            let mut attacks = 0;
            let mut escapes = 0;
            let mut tick = 0;
            let dt = hunt.motor().lab_tick_seconds();
            let body_length = hunt.motor().rig().body_length_u;
            write(&mut trace, &hunt, species, tick, 0.0)?;
            while hunt.phase() != HuntPhase::Done && tick < (12.0 / dt) as u64 {
                let previous = hunt.frame().body.origin.xy();
                hunt.step()?;
                let speed = previous.dist(hunt.frame().body.origin.xy()) / (dt * body_length);
                tick += 1;
                for event in hunt.events() {
                    match event {
                        spider_eco::ground::Event::Attacked => attacks += 1,
                        spider_eco::ground::Event::Escaped => escapes += 1,
                        _ => {}
                    }
                }
                write(&mut trace, &hunt, species, tick, speed)?;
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
            if let Some(file) = &mut learning {
                let decision = hunt.brain().decision().ok_or("missing hunt decision")?;
                let outcome = hunt.brain().outcome().ok_or("missing hunt feedback")?;
                let chosen = decision
                    .candidates
                    .iter()
                    .find(|c| c.strategy == outcome.strategy)
                    .ok_or("missing candidate")?;
                writeln!(
                    file,
                    "{}\t{trial}\t{}\t{}\t{:.3}\t{}\t{:.3}\t{:.3}",
                    species.id(),
                    chosen.strategy.name(),
                    chosen.attempts,
                    chosen.probability,
                    outcome.success,
                    outcome.cost,
                    outcome.benefit
                )?;
            }
            experience = hunt.brain().experience().clone();
        }
    }
    if let Some(file) = &mut learning {
        file.flush()?;
    }
    summary.flush()?;
    Ok(())
}
