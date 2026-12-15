//! Run or resume a procedural habitat and export a survival timeline.
use spider_bridge::procedural_life::{Controller, Habitat, Life};
use std::{
    env,
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[path = "common/hunt_trace.rs"]
mod hunt_trace;
#[path = "common/planar_web_trace.rs"]
mod planar_web_trace;
#[path = "common/procedural_perception.rs"]
mod procedural_perception;
#[path = "common/procedural_pose.rs"]
mod procedural_pose;
#[path = "common/web_trace.rs"]
mod web_trace;

const REPLAY_HZ: u32 = 60;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let output = PathBuf::from(args.next().ok_or(
        "usage: procedural_life OUTPUT SECONDS [--no-prey] [--no-water] [--seed N] [--prey-spacing N] [--resume FILE] [--replay] [--legacy-web]",
    )?);
    let duration = args
        .next()
        .ok_or("missing duration")?
        .to_string_lossy()
        .parse::<u32>()?;
    if !(1..=3600).contains(&duration) {
        return Err("duration must be 1–3600 seconds per run".into());
    }
    let mut habitat = Habitat::default();
    let mut resume = None;
    let mut configured = false;
    let mut replay = false;
    while let Some(option) = args.next() {
        match option.to_str() {
            Some("--replay") => replay = true,
            Some("--legacy-web") => {
                habitat.legacy_web = true;
                configured = true;
            }
            Some("--no-prey") => {
                habitat.prey = false;
                configured = true;
            }
            Some("--no-water") => {
                habitat.water = false;
                configured = true;
            }
            Some("--prey-spacing") => {
                habitat.prey_spacing = args
                    .next()
                    .ok_or("missing prey spacing")?
                    .to_string_lossy()
                    .parse()?;
                configured = true;
            }
            Some("--seed") => {
                habitat.seed = args
                    .next()
                    .ok_or("missing seed")?
                    .to_string_lossy()
                    .parse()?;
                configured = true;
            }
            Some("--resume") if resume.is_none() => {
                resume = Some(PathBuf::from(args.next().ok_or("missing checkpoint")?))
            }
            _ => return Err(format!("unexpected option {option:?}").into()),
        }
    }
    if configured && resume.is_some() {
        return Err("a resumed habitat uses the configuration stored in its checkpoint".into());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut life = if let Some(path) = resume {
        Life::load(&root, &path)?
    } else {
        Life::new(&root, habitat)?
    };
    fs::create_dir_all(&output)?;
    let mut timeline = BufWriter::new(File::create(output.join("survival.tsv"))?);
    writeln!(timeline, "seconds\tday_fraction\tspecies\thealth\thunger\thydration\tenergy\tfatigue\tmeals\tdeath\tdeath_seconds")?;
    let mut traces = if replay {
        life.individuals()
            .iter()
            .map(|animal| {
                File::create(output.join(format!("{}.jsonl", animal.species().id())))
                    .map(BufWriter::new)
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let sample_rate = if replay { REPLAY_HZ } else { 1 };
    let mut previous = vec![None; life.individuals().len()];
    for frame in 0..=duration * sample_rate {
        if frame > 0 {
            life.advance(1.0 / f64::from(sample_rate))?;
        }
        for (id, (out, animal)) in traces.iter_mut().zip(life.individuals()).enumerate() {
            let vitality = animal.vitality();
            let death = match vitality.death {
                Some(cause) => format!("\"{cause:?}\""),
                None => "null".into(),
            };
            let extra = format!(
                ",\"life\":{{\"seconds\":{},\"rate\":{REPLAY_HZ},\"health\":{},\"meals\":{},\"death\":{death}}}",
                life.elapsed(), vitality.health, animal.meals(),
            );
            match animal.controller() {
                Controller::Hunt(hunt) => {
                    let point = hunt.frame().body.origin.xy();
                    let speed = previous[id]
                        .map_or(0.0, |before: spider_core::Vec2| before.dist(point))
                        * f64::from(sample_rate)
                        / hunt.motor().rig().body_length_u;
                    previous[id] = Some(point);
                    hunt_trace::write(
                        out,
                        hunt,
                        animal.species(),
                        u64::from(frame),
                        speed,
                        &extra,
                    )?;
                }
                Controller::Web(web) => {
                    web_trace::pose(out, web, u64::from(frame), web.events(), 1, &extra)?
                }
                Controller::PlanarWeb(web) => {
                    planar_web_trace::pose(out, web, u64::from(frame), 1, &extra)?
                }
            }
        }
        if !frame.is_multiple_of(sample_rate) {
            continue;
        }
        for animal in life.individuals() {
            let needs = animal.controller().needs();
            let vitality = animal.vitality();
            writeln!(
                timeline,
                "{:.3}\t{:.4}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{}\t{}\t{}",
                life.elapsed(),
                life.day_fraction(),
                animal.species().id(),
                vitality.health,
                needs.hunger,
                needs.hydration,
                needs.energy,
                needs.fatigue,
                animal.meals(),
                vitality
                    .death
                    .map_or_else(String::new, |cause| format!("{cause:?}")),
                animal
                    .death_time()
                    .map_or_else(String::new, |time| format!("{time:.3}"))
            )?;
        }
    }
    timeline.flush()?;
    for mut trace in traces {
        trace.flush()?;
    }
    life.save(&output.join("individuals.ron"))?;
    Ok(())
}
