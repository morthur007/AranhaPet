//! Run the integrated flat habitat, or resume an exact deterministic checkpoint.
use spider_bridge::shared_life::{Config, Encounter, SharedLife, HEIGHT_MM, WIDTH_MM};
use spider_core::vec3::Vec3;
use std::{
    env,
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

fn point(out: &mut impl Write, p: Vec3) -> std::io::Result<()> {
    write!(out, "[{:.4},{:.4},{:.4}]", p.x, p.y, p.z)
}

fn frame(out: &mut impl Write, world: &SharedLife) -> std::io::Result<()> {
    write!(
        out,
        "{{\"tick\":{},\"seconds\":{:.6},\"bounds\":[{},{}],\"water\":",
        world.tick(),
        world.elapsed(),
        WIDTH_MM,
        HEIGHT_MM
    )?;
    if let Some(p) = world.water() {
        write!(out, "[{},{},{}]", p.x, p.y, u8::from(world.water_ready()))?;
    } else {
        write!(out, "null")?;
    }
    write!(out, ",\"obstacles\":[")?;
    for (i, rect) in world.arena().obstacles().iter().enumerate() {
        if i > 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "[{},{},{},{}]",
            rect.min.x, rect.min.y, rect.max.x, rect.max.y
        )?;
    }
    write!(out, "],\"animals\":[")?;
    for (index, a) in world.animals().iter().enumerate() {
        if index > 0 {
            write!(out, ",")?;
        }
        let hunt = a.hunt();
        let pose = hunt.frame();
        let rig = hunt.motor().rig();
        let s = a.mm_per_u();
        let n = hunt.needs();
        let v = a.vitality();
        write!(out, "{{\"id\":{},\"species\":\"{}\",\"phase\":\"{:?}\",\"length\":{:.4},\"health\":{:.5},\"hunger\":{:.5},\"energy\":{:.5},\"fatigue\":{:.5},\"hydration\":{:.5},\"curiosity\":{:.5},\"fear\":{:.5},\"meals\":{},\"distance\":{:.3},\"yaw\":{:.6},\"dead\":{},\"target\":",
            index, a.species().id(), hunt.phase(), a.body_mm(), v.health, n.hunger,
            n.energy, n.fatigue, n.hydration, n.curiosity, n.fear, a.meals(),
            a.distance_mm(), pose.body.yaw, v.death.is_some())?;
        if let Some(id) = a.target() {
            write!(out, "{id}")?;
        } else {
            write!(out, "null")?;
        }
        write!(
            out,
            ",\"social\":\"{:?}\",\"peerMeals\":{},\"carcassConsumed\":{},\"cue\":",
            a.social_mode(),
            a.peer_meals(),
            a.carcass_consumed()
        )?;
        if let Some(cue) = a.social_cue() {
            write!(
                out,
                "{{\"channel\":\"{:?}\",\"point\":[{:.4},{:.4}]}}",
                cue.channel, cue.position.x, cue.position.y
            )?;
        } else {
            write!(out, "null")?;
        }
        write!(out, ",\"center\":")?;
        point(out, pose.body.origin * s)?;
        write!(out, ",\"bodies\":[")?;
        for (j, ellipse) in [rig.prosoma, rig.abdomen].into_iter().enumerate() {
            if j > 0 {
                write!(out, ",")?;
            }
            write!(out, "[")?;
            point(out, pose.body.transform(ellipse.center) * s)?;
            write!(out, ",")?;
            point(out, ellipse.radii * s)?;
            write!(out, "]")?;
        }
        write!(out, "],\"legs\":[")?;
        for (j, leg) in pose.legs.iter().enumerate() {
            if j > 0 {
                write!(out, ",")?;
            }
            write!(out, "{{\"stance\":{},\"joints\":", leg.stance)?;
            if let Ok(geometry) = &leg.geometry {
                write!(out, "[")?;
                for (k, joint) in geometry.joints.iter().enumerate() {
                    if k > 0 {
                        write!(out, ",")?;
                    }
                    point(out, *joint * s)?;
                }
                write!(out, "]")?;
            } else {
                write!(out, "null")?;
            }
            write!(out, "}}")?;
        }
        write!(out, "]}}")?;
    }
    write!(out, "],\"insects\":[")?;
    for (i, insect) in world.insects().iter().enumerate() {
        if i > 0 {
            write!(out, ",")?;
        }
        let p = &insect.prey;
        write!(out, "{{\"id\":{},\"kind\":\"{}\",\"state\":\"{:?}\",\"radius\":{},\"heading\":{:.6},\"position\":",
            insect.id, p.kind.id(), p.state, p.radius(), p.heading())?;
        point(out, p.position)?;
        write!(out, ",\"owner\":")?;
        if let Some(id) = insect.owner {
            write!(out, "{id}")?;
        } else {
            write!(out, "null")?;
        }
        write!(out, "}}")?;
    }
    let t = world.totals();
    writeln!(out, "],\"totals\":{{\"spawned\":{},\"captures\":{},\"escapes\":{},\"consumed\":{},\"carcasses\":{},\"attempts\":{},\"drinks\":{},\"encounters\":{},\"evades\":{},\"displays\":{},\"peerAttacks\":{},\"peerJumps\":{},\"peerBites\":{},\"peerKills\":{},\"peerMeals\":{}}}}}",
        t.spawned,t.captures,t.escapes,t.consumed,t.carcasses,t.attempts,t.drinks,t.encounters,t.evades,t.displays,t.peer_attacks,t.peer_jumps,t.peer_bites,t.peer_kills,t.peer_meals)
}

fn report(out: &mut impl Write, world: &SharedLife) -> std::io::Result<()> {
    let t = world.totals();
    for a in world.animals() {
        let n = a.hunt().needs();
        let v = a.vitality();
        writeln!(out, "{:.3}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{}\t{:.3}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            world.elapsed(), a.species().id(), v.health, n.hunger, n.energy, n.fatigue,
            n.hydration, a.meals(), a.distance_mm(), v.death, world.insects().len(),
            t.spawned, t.captures, t.escapes, t.consumed, t.carcasses, t.attempts, t.drinks, a.hunt().phase(),a.social_mode(),a.peer_meals(),t.encounters,t.evades,t.displays,t.peer_attacks,t.peer_jumps,t.peer_bites,t.peer_kills,t.peer_meals)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let output = PathBuf::from(args.next().ok_or(
        "usage: procedural_world OUTPUT SECONDS [--seed N] [--no-prey] [--no-water] [--prey-spacing N] [--resume FILE] [--replay] [--encounter face|jump|wolf|corner]")?);
    let seconds = args.next().ok_or("missing seconds")?.parse::<u64>()?;
    if !(1..=3600).contains(&seconds) {
        return Err("seconds must be 1–3600".into());
    }
    let mut config = Config::default();
    let mut configured = false;
    let mut resume = None;
    let mut replay = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--replay" => replay = true,
            "--encounter" => {
                config.encounter = match args.next().as_deref() {
                    Some("face") => Encounter::Face,
                    Some("jump") => Encounter::Jump,
                    Some("wolf") => Encounter::Wolf,
                    Some("corner") => Encounter::Corner,
                    _ => return Err("unknown encounter fixture".into()),
                };
                configured = true;
            }
            "--seed" => {
                config.seed = args.next().ok_or("missing seed")?.parse()?;
                configured = true;
            }
            "--no-prey" => {
                config.prey = false;
                configured = true;
            }
            "--no-water" => {
                config.water = false;
                configured = true;
            }
            "--prey-spacing" => {
                config.prey_spacing = args.next().ok_or("missing spacing")?.parse()?;
                configured = true;
            }
            "--resume" if resume.is_none() => {
                resume = Some(PathBuf::from(args.next().ok_or("missing checkpoint")?));
            }
            _ => return Err(format!("unknown option {arg}").into()),
        }
    }
    if configured && resume.is_some() {
        return Err("resume uses saved configuration".into());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut world = if let Some(path) = resume {
        SharedLife::load(&root, &path)?
    } else {
        SharedLife::new(&root, config)?
    };
    fs::create_dir_all(&output)?;
    let mut timeline = BufWriter::new(File::create(output.join("survival.tsv"))?);
    writeln!(timeline, "seconds\tspecies\thealth\thunger\tenergy\tfatigue\thydration\tmeals\tdistance_mm\tdeath\tpopulation\tspawned\tcaptures\tescapes\tconsumed\tcarcasses\tattempts\tdrinks\tphase\tsocial\tpeer_meals_individual\tencounters\tevades\tdisplays\tpeer_attacks\tpeer_jumps\tpeer_bites\tpeer_kills\tpeer_meals")?;
    let mut trace = if replay {
        Some(BufWriter::new(File::create(output.join("world.jsonl"))?))
    } else {
        None
    };
    let stride = if replay { 4 } else { 240 };
    report(&mut timeline, &world)?;
    if let Some(out) = &mut trace {
        frame(out, &world)?;
    }
    for offset in 1..=seconds * 240 / stride {
        world.advance_ticks(stride)?;
        if let Some(out) = &mut trace {
            frame(out, &world)?;
        }
        if (offset * stride).is_multiple_of(240) {
            report(&mut timeline, &world)?;
        }
    }
    timeline.flush()?;
    if let Some(out) = &mut trace {
        out.flush()?;
    }
    world.save(&output.join("world.ron"))?;
    fs::write(
        output.join("fingerprint.txt"),
        format!("{:016x}\n", world.fingerprint()),
    )?;
    println!(
        "seed={} seconds={:.3} {:?}",
        world.config().seed,
        world.elapsed(),
        world.totals()
    );
    Ok(())
}
