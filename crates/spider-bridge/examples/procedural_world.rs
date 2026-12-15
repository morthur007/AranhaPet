//! Run the integrated flat habitat, or resume an exact deterministic checkpoint.
use spider_bridge::shared_life::{Config, Encounter, SharedLife};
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
        world.dimensions().0,
        world.dimensions().1
    )?;
    if let Some(p) = world.water() {
        write!(out, "[{},{},{}]", p.x, p.y, u8::from(world.water_ready()))?;
    } else {
        write!(out, "null")?;
    }
    write!(out, ",\"patches\":[")?;
    for (i, p) in world.patches().iter().enumerate() {
        if i > 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "[{}, {}, {}, {}]",
            p.center.x, p.center.y, p.radius, p.yellow
        )?;
    }
    write!(out, "],\"obstacles\":[")?;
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
            index, a.taxon().id(), hunt.phase(), a.body_mm(), v.health, n.hunger,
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
        let cognition = a.cognition();
        let t = cognition.traits;
        write!(out,",\"routine\":\"{:?}\",\"traits\":[{:.3},{:.3},{:.3},{:.3}],\"risk\":{:.4},\"knownCells\":{},\"socialPeer\":",hunt.routine(),t.boldness,t.curiosity,t.activity,t.aggression,cognition.risk(a.center(),world.tick()),cognition.places(world.tick()).count())?;
        if let Some(peer) = a.social_peer() {
            write!(out, "{peer}")?;
        } else {
            write!(out, "null")?;
        }
        let bio = a.biology();
        write!(out,",\"sex\":\"{}\",\"pigment\":{},\"camouflage\":{},\"display\":{},\"signal\":{},\"receptive\":{},\"pairings\":{},\"courtship\":",a.taxon().sex(),bio.pigment,bio.contrast_reduction,bio.display,bio.signal,bio.receptive,bio.pairings)?;
        if let Some(id) = bio.partner {
            write!(out, "{id}")?;
        } else {
            write!(out, "null")?;
        }
        write!(out, ",\"abdomenPitch\":{}", pose.body.abdomen_pitch)?;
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
    for (id, a) in world.animals().iter().enumerate() {
        let n = a.hunt().needs();
        let v = a.vitality();
        writeln!(out, "{:.3}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{}\t{:.3}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}",
            world.elapsed(), a.taxon().id(), v.health, n.hunger, n.energy, n.fatigue,
            n.hydration, a.meals(), a.distance_mm(), v.death, world.insects().len(),
            t.spawned, t.captures, t.escapes, t.consumed, t.carcasses, t.attempts, t.drinks, a.hunt().phase(),a.social_mode(),a.peer_meals(),t.encounters,t.evades,t.displays,t.peer_attacks,t.peer_jumps,t.peer_bites,t.peer_kills,t.peer_meals,id,a.hunt().routine(),a.cognition().places(world.tick()).count(),a.cognition().routine_entries[0],a.cognition().routine_entries[1],a.cognition().routine_entries[2],a.cognition().learning.hunt.attempts,a.cognition().learning.attack.attempts)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let output = PathBuf::from(args.next().ok_or(
        "usage: procedural_world OUTPUT SECONDS [--seed N] [--no-prey] [--no-water] [--prey-spacing N] [--resume FILE] [--replay|--live] [--encounter face|jump|wolf|corner|courtship|ambush] [--phidippus N] [--trochosa N] [--community] [--maratus N] [--maratus-females N] [--misumena N]")?);
    let seconds = args.next().ok_or("missing seconds")?.parse::<u64>()?;
    if !(1..=3600).contains(&seconds) {
        return Err("seconds must be 1–3600".into());
    }
    let mut config = Config::default();
    let mut configured = false;
    let mut resume = None;
    let mut replay = false;
    let mut live = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--community" => {
                config.maratus = 1;
                config.misumena = 1;
                configured = true;
            }
            "--maratus" => {
                config.maratus = args.next().ok_or("missing Maratus male count")?.parse()?;
                configured = true;
            }
            "--maratus-females" => {
                config.maratus_females =
                    args.next().ok_or("missing Maratus female count")?.parse()?;
                configured = true;
            }
            "--misumena" => {
                config.misumena = args.next().ok_or("missing Misumena count")?.parse()?;
                configured = true;
            }
            "--replay" => replay = true,
            "--live" => live = true,
            "--phidippus" => {
                config.phidippus = args.next().ok_or("missing Phidippus count")?.parse()?;
                configured = true;
            }
            "--trochosa" => {
                config.trochosa = args.next().ok_or("missing Trochosa count")?.parse()?;
                configured = true;
            }
            "--encounter" => {
                config.encounter = match args.next().as_deref() {
                    Some("face") => Encounter::Face,
                    Some("jump") => Encounter::Jump,
                    Some("wolf") => Encounter::Wolf,
                    Some("corner") => Encounter::Corner,
                    Some("courtship") => Encounter::Courtship,
                    Some("ambush") => Encounter::Ambush,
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
    if live {
        if replay {
            return Err("--live and --replay are mutually exclusive".into());
        }
        return live_loop(world, &root, &output);
    }
    let mut biology = BufWriter::new(File::create(output.join("biology.tsv"))?);
    writeln!(biology,"seconds\tid\tspecies\tsex\tpigment\tcamouflage\tpartner\tdisplay\tsignal\treceptive\taccepted_ticks\tpairings")?;
    let mut timeline = BufWriter::new(File::create(output.join("survival.tsv"))?);
    writeln!(timeline, "seconds\tspecies\thealth\thunger\tenergy\tfatigue\thydration\tmeals\tdistance_mm\tdeath\tpopulation\tspawned\tcaptures\tescapes\tconsumed\tcarcasses\tattempts\tdrinks\tphase\tsocial\tpeer_meals_individual\tencounters\tevades\tdisplays\tpeer_attacks\tpeer_jumps\tpeer_bites\tpeer_kills\tpeer_meals\tid\troutine\tknown_cells\tgrooms\tinspections\tshelters\tlearned_hunts\tlearned_attacks")?;
    let mut trace = if replay {
        Some(BufWriter::new(File::create(output.join("world.jsonl"))?))
    } else {
        None
    };
    let stride = if replay { 4 } else { 240 };
    report(&mut timeline, &world)?;
    biology_report(&mut biology, &world)?;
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
            biology_report(&mut biology, &world)?;
        }
    }
    timeline.flush()?;
    biology.flush()?;
    if let Some(out) = &mut trace {
        out.flush()?;
    }
    let mut memory = BufWriter::new(File::create(output.join("memory.tsv"))?);
    writeln!(
        memory,
        "id\tspecies\tx_mm\ty_mm\tvisits\trisk\tfood\twater\tsafety"
    )?;
    let mut learning = BufWriter::new(File::create(output.join("learning.tsv"))?);
    writeln!(learning,"id\tspecies\tboldness\tcuriosity\tactivity\taggression\tskill\tattempts\tsuccesses\tprobability")?;
    let mut peers = BufWriter::new(File::create(output.join("peer_memory.tsv"))?);
    writeln!(peers,"id\tpeer\tencounters\tbites_received\tevade_attempts\tevade_successes\tdefend_attempts\tdefend_successes\tattack_attempts\tattack_successes")?;
    for (id, a) in world.animals().iter().enumerate() {
        let c = a.cognition();
        let t = c.traits;
        for (peer, r) in c.peer_history() {
            writeln!(
                peers,
                "{id}\t{peer}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.encounters,
                r.bites_received,
                r.evade.attempts,
                r.evade.successes,
                r.defend.attempts,
                r.defend.successes,
                r.attack.attempts,
                r.attack.successes
            )?;
        }
        for p in c.places(world.tick()) {
            writeln!(
                memory,
                "{id}\t{}\t{}\t{}\t{}\t{:.6}\t{:.6}\t{}\t{:.6}",
                a.taxon().id(),
                p.position.x,
                p.position.y,
                p.visits,
                p.risk,
                p.food,
                p.water,
                p.safety
            )?;
        }
        for (skill, r) in [
            ("evade", c.learning.evade),
            ("defend", c.learning.defend),
            ("attack", c.learning.attack),
            ("hunt", c.learning.hunt),
        ] {
            writeln!(
                learning,
                "{id}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{skill}\t{}\t{}\t{:.6}",
                a.taxon().id(),
                t.boldness,
                t.curiosity,
                t.activity,
                t.aggression,
                r.attempts,
                r.successes,
                r.probability()
            )?;
        }
    }
    memory.flush()?;
    learning.flush()?;
    peers.flush()?;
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

// Line protocol: one complete JSON frame or ERR line per request.
// Only this loop owns the simulation; commands occur at tick boundaries.
fn live_loop(
    mut world: SharedLife,
    root: &Path,
    output: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    use spider_core::Vec2;
    use spider_eco::ground::Kind;
    use std::io::{self, BufRead};
    let checkpoint = output.join("world.ron");
    let stdin = io::stdin();
    let mut out = io::BufWriter::new(io::stdout().lock());
    frame(&mut out, &world)?;
    out.flush()?;
    for line in stdin.lock().lines() {
        let line = line?;
        if line.len() > 4096 {
            writeln!(out, "ERR command too long")?;
            out.flush()?;
            continue;
        }
        let words: Vec<_> = line.split_whitespace().collect();
        let result: Result<(), String> = match words.as_slice() {
            ["frame"] => Ok(()),
            ["step", n] => match n.parse::<u64>() {
                Ok(n) if (1..=240).contains(&n) => {
                    // A physics failure is fatal; never serve a partly advanced world.
                    world.advance_ticks(n)?;
                    Ok(())
                }
                _ => Err("step must be 1–240 ticks".into()),
            },
            ["spawn", kind, x, y, heading] => {
                let kind = Kind::ALL.into_iter().find(|k| k.id() == *kind);
                match (
                    kind,
                    x.parse::<f64>(),
                    y.parse::<f64>(),
                    heading.parse::<f64>(),
                ) {
                    (Some(k), Ok(x), Ok(y), Ok(h)) => {
                        world.introduce_insect(k, Vec2::new(x, y), h).map(|_| ())
                    }
                    _ => Err("invalid insect introduction".into()),
                }
            }
            ["save"] => world.save(&checkpoint),
            ["load"] => SharedLife::load(root, &checkpoint).map(|saved| {
                world = saved;
            }),
            ["quit"] => {
                world.save(&checkpoint)?;
                frame(&mut out, &world)?;
                out.flush()?;
                return Ok(());
            }
            _ => Err("unknown live command".into()),
        };
        match result {
            Ok(()) => frame(&mut out, &world)?,
            Err(e) => writeln!(out, "ERR {}", e.replace(['\n', '\r'], " "))?,
        }
        out.flush()?;
    }
    // EOF is an orderly close, not a reset of the world.
    world.save(&checkpoint)?;
    Ok(())
}

fn biology_report(out: &mut impl Write, world: &SharedLife) -> std::io::Result<()> {
    for (id, a) in world.animals().iter().enumerate() {
        let b = a.biology();
        writeln!(
            out,
            "{:.3}\t{id}\t{}\t{}\t{:.6}\t{:.6}\t{:?}\t{:.6}\t{:.6}\t{}\t{}\t{}",
            world.elapsed(),
            a.taxon().id(),
            a.taxon().sex(),
            b.pigment,
            b.contrast_reduction,
            b.partner,
            b.display,
            b.signal,
            b.receptive,
            b.accepted_ticks,
            b.pairings
        )?;
    }
    Ok(())
}
