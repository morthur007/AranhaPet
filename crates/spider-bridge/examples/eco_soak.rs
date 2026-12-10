//! B4a: long, autonomous, paired real-motor runs. No scripted prey or captures.
use spider_brain::{Goal, Kind, Pace, Temperament};
use spider_bridge::{
    brain_host::{BrainHost, ScreenStimulus},
    eco_host::EcoSession,
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::Vec2;
use spider_eco::{Eco, EcoConfig, EcoEvent, PreyKind};
use spider_world::{Rect, Window, WorldConfig};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

fn fixture(root: &Path, temperament: &str, seed: u64) -> Result<EcoSession, String> {
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let temp = std::fs::read_to_string(root.join(format!("species/temperament/{temperament}.ron")))
        .map_err(|e| e.to_string())?;
    let world = WorldConfig {
        screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0))?,
        windows: vec![
            Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1600.0, 1100.0))?,
                z: 1,
            },
            Window {
                id: "side".into(),
                rect: Rect::new(Vec2::new(1600.0, 950.0), Vec2::new(2000.0, 1350.0))?,
                z: 2,
            },
        ],
        rail_offset: 0.0,
        margin_extra: 10.0,
    };
    let scale = Scale::new(
        0.4,
        ScreenVec2::new(0.0, 0.0),
        1.0,
        ScreenRect {
            min: ScreenVec2::new(0.0, 0.0),
            max: ScreenVec2::new(960.0, 720.0),
        },
        10.0,
        species.envelope().extent(),
    )
    .map_err(|e| e.to_string())?;
    let host = BrainHost::new(
        species,
        world,
        CanonVec2::new(1000.0, 700.0),
        0.0,
        Temperament::load(&temp)?,
        seed,
    )?;
    let cfg = std::fs::read_to_string(root.join("species/ecology/generic.ron"))
        .map_err(|e| e.to_string())?;
    // Independent streams; do not consume the brain's sequence to spawn prey.
    let eco = Eco::new(EcoConfig::load(&cfg)?, seed ^ 0x4543_4f4c_4f47_5901)?;
    EcoSession::new(host, eco, scale)
}

// Absolute desktop activity, not a stimulus positioned relative to the spider.
// Sweep once per 2 min; the spider may or may not perceive it.
fn external(tick: u64) -> Vec<ScreenStimulus> {
    let cycle = tick % 7200;
    if tick < 7200 || cycle >= 120 {
        return vec![];
    }
    let t = cycle as f64 / 60.0;
    vec![ScreenStimulus {
        id: 1,
        kind: Kind::Cursor,
        pos: ScreenVec2::new(280.0 + 240.0 * t, 280.0),
        vel: ScreenVec2::new(240.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: t,
        size_px: 0.0,
        landed: false,
    }]
}
fn id(x: Option<u64>) -> String {
    x.map_or_else(String::new, |x| x.to_string())
}
fn goal(g: &Goal) -> (&str, &str, f64, &str) {
    let pace = |p: Pace| match p {
        Pace::Creep => "Creep",
        Pace::Walk => "Walk",
        Pace::Run => "Run",
    };
    match g {
        Goal::GoTo {
            rail, s, pace: p, ..
        } => ("GoTo", rail, *s, pace(*p)),
        Goal::Follow { rail, pace: p, .. } => ("Follow", rail, 0.0, pace(*p)),
        Goal::Face { .. } => ("Face", "", 0.0, ""),
        Goal::GoToPoint { pace: p, .. } => ("GoToPoint", "", 0.0, pace(*p)),
        Goal::Hold => ("Hold", "", 0.0, ""),
    }
}
fn run(root: &Path, out: &Path, temp: &str, ticks: u64, seed: u64) -> Result<(), String> {
    let mut a = fixture(root, temp, seed)?;
    let mut b = fixture(root, temp, seed)?;
    let mut file =
        BufWriter::new(File::create(out.join(format!("{temp}.csv"))).map_err(|e| e.to_string())?);
    writeln!(file, "tick,action,phase,goal,rail,s,pace,body_x,body_y,heading,speed,stopped,reflex,blocked,transferred,clamps,hunger,energy,fear,curiosity,boredom,alertness,shelter_need,silk,clearance,ants,flies,airborne,spawn_ant,spawn_fly,landings,takeoffs,lost_support,request,confirmed,ack,rejected,nutrition,paired_equal,proof_kind,proof_distance_px,proof_radius_px,proof_size_px,proof_max_size_px,proof_landed,prey_state,scores").map_err(|e| e.to_string())?;
    let mut tick = 0;
    let mut pending = None;
    let mut captures = 0;
    let mut previous_nutrition = 0.0;
    // One possible extra tick drains a capture at the exact duration boundary.
    while tick < ticks || (tick == ticks && pending.is_some()) {
        let before = a.host().brain().drives.hunger;
        let stimuli = external(tick);
        let hour = ((12 + tick / 216_000) % 24) as u8;
        let quiet = tick % 18_000 >= 14_400;
        let x = a
            .tick(&stimuli, &[], hour, quiet, false)
            .map_err(|e| format!("tick {tick}: {e}"))?;
        let y = b
            .tick(&stimuli, &[], hour, quiet, false)
            .map_err(|e| format!("paired tick {tick}: {e}"))?;
        let paired = x.brain.decision == y.brain.decision
            && x.brain.runtime.frame == y.brain.runtime.frame
            && x.brain.runtime.control == y.brain.runtime.control
            && x.brain.runtime.support_transferred == y.brain.runtime.support_transferred
            && x.brain.feedback == y.brain.feedback
            && x.brain.min_clearance.to_bits() == y.brain.min_clearance.to_bits()
            && x.events == y.events
            && x.confirmed == y.confirmed
            && x.acknowledged == y.acknowledged
            && x.rejected == y.rejected
            && x.evidence == y.evidence
            && a.ecology().prey() == b.ecology().prey()
            && a.host().brain().drives == b.host().brain().drives
            && a.host().brain().tracks == b.host().brain().tracks
            && a.host().brain().visits == b.host().brain().visits;
        let decision = &x.brain.decision;
        let (g, rail, s, pace) = goal(&decision.goal);
        let body = a.host().body();
        let d = &a.host().brain().drives;
        let prey = a.ecology().prey();
        let ants = prey.iter().filter(|p| p.kind == PreyKind::Ant).count();
        let flies = prey.iter().filter(|p| p.kind == PreyKind::Fly).count();
        let airborne = prey.iter().filter(|p| !p.landed()).count();
        let (mut sa, mut sf, mut landed, mut takeoff, mut lost, mut fed) = (0, 0, 0, 0, 0, 0.0);
        for event in &x.events {
            match *event {
                EcoEvent::Spawned(_, PreyKind::Ant) => sa += 1,
                EcoEvent::Spawned(_, PreyKind::Fly) => sf += 1,
                EcoEvent::Landed(_) => landed += 1,
                EcoEvent::TookOff(_) => takeoff += 1,
                EcoEvent::LostSupport(_) => lost += 1,
                EcoEvent::Captured(_, PreyKind::Ant) => fed += 0.15,
                EcoEvent::Captured(_, PreyKind::Fly) => fed += 0.08,
            }
        }
        let proof = x.evidence.map_or_else(
            || ",,,,,".to_string(),
            |p| {
                format!(
                    "{:?},{:.12},{:.12},{:.12},{:.12},{}",
                    p.kind, p.distance_px, p.radius_px, p.size_px, p.max_size_px, p.landed
                )
            },
        );
        let prey_state = prey
            .iter()
            .map(|p| {
                let (x, y) = p.pos.xy();
                let (vx, vy) = p.velocity.xy();
                format!(
                    "{}:{:?}:{}:{:.9}:{:.9}:{:.9}:{:.9}:{:.9}",
                    p.id,
                    p.kind,
                    p.landed(),
                    x,
                    y,
                    vx,
                    vy,
                    p.size_px
                )
            })
            .collect::<Vec<_>>()
            .join(";");
        let scores = decision
            .scores
            .iter()
            .map(|s| format!("{:?}:{:.12}", s.action, s.value))
            .collect::<Vec<_>>()
            .join(";");
        writeln!(file, "{tick},{:?},{:?},{g},{rail},{s:.9},{pace},{:.9},{:.9},{:.9},{:.9},{},{},{},{},{},{:.12},{:.12},{:.12},{:.12},{:.12},{:.12},{:.12},{:.12},{:.9},{ants},{flies},{airborne},{sa},{sf},{landed},{takeoff},{lost},{},{},{},{},{fed:.2},{paired},{proof},{prey_state},{scores}",
            decision.action, decision.phase, body.pos.x, body.pos.y, body.heading, body.vel,
            x.brain.feedback.stopped, decision.reflex, x.brain.feedback.blocked,
            x.brain.runtime.support_transferred, a.host().clamped_events(),
            d.hunger, d.energy, d.fear, d.curiosity, d.boredom, d.alertness, d.shelter_need, d.silk,
            x.brain.min_clearance, id(decision.capture), id(x.confirmed), id(x.acknowledged), id(x.rejected)
        ).map_err(|e| e.to_string())?;
        let expected = ((before - previous_nutrition).clamp(0.0, 1.0)
            + a.host().brain().temperament().rates.hunger * spider_brain::DT)
            .clamp(0.0, 1.0);
        if !paired
            || x.acknowledged != pending
            || x.rejected.is_some()
            || decision.capture != x.confirmed
            || (d.hunger - expected).abs() > 1e-12
            || x.brain.feedback.blocked
            || x.brain.min_clearance < 8.0
            || body.vel.abs() > 200.0 + 1e-9
            || a.host().clamped_events() != 0
            || a.host().brain().trace().len() > 128
            || x.brain.runtime.frame.tick != tick + 1
            || a.ecology().tick() != tick + 1
        {
            file.flush().map_err(|e| e.to_string())?;
            return Err(format!("soak invariant tick {tick}: action={:?} goal={:?} paired={paired} blocked={} request={:?} confirmed={:?} ack={:?}", decision.action, decision.goal, x.brain.feedback.blocked, decision.capture, x.confirmed, x.acknowledged));
        }
        pending = x.confirmed;
        previous_nutrition = fed;
        if pending.is_some() {
            captures += 1;
        }
        tick += 1;
        if tick.is_multiple_of(3600) {
            file.flush().map_err(|e| e.to_string())?;
            println!(
                "{temp} minute={} captures={captures} hunger={:.3} energy={:.3}",
                tick / 3600,
                d.hunger,
                d.energy
            );
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    if pending.is_some() || a.host().brain().save()? != b.host().brain().save()? {
        return Err("unacknowledged capture or final brain mismatch".into());
    }
    println!("PASS physical/replay {temp}: ticks={tick} captures={captures}");
    Ok(())
}
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args
        .next()
        .ok_or("usage: eco_soak OUTPUT [seconds=3600] [seed=17]")?;
    let seconds: u64 = args
        .next()
        .unwrap_or_else(|| "3600".into())
        .parse()
        .map_err(|_| "invalid seconds")?;
    let seed: u64 = args
        .next()
        .unwrap_or_else(|| "17".into())
        .parse()
        .map_err(|_| "invalid seed")?;
    if !(1..=3600).contains(&seconds) || args.next().is_some() {
        return Err("seconds must be 1..=3600".into());
    }
    let out = Path::new(&output);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut failures = 0;
    for temp in ["generic", "bold", "shy"] {
        if let Err(e) = run(&root, out, temp, seconds * 60, seed) {
            eprintln!("FAIL {temp}: {e}");
            failures += 1;
        }
    }
    if failures > 0 {
        return Err(format!("{failures} soak cases failed"));
    }
    Ok(())
}
