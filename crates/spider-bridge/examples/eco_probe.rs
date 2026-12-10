//! Controlled ant pursuit and an autonomous one-minute pilot, paired exact state replay.
use spider_brain::{Action, Goal, Pace, Temperament};
use spider_bridge::{
    brain_host::BrainHost,
    eco_host::{habitat_from_world, EcoSession},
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

fn fixture(root: &Path, temperament: &str, controlled: bool) -> Result<EcoSession, String> {
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let temp = std::fs::read_to_string(root.join(format!("species/temperament/{temperament}.ron")))
        .map_err(|e| e.to_string())?;
    let world = WorldConfig {
        screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0))?,
        windows: vec![Window {
            id: "main".into(),
            rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1900.0, 1100.0))?,
            z: 1,
        }],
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
    let mut host = BrainHost::new(
        species,
        world,
        CanonVec2::new(1000.0, 700.0),
        0.0,
        Temperament::load(&temp)?,
        17,
    )?;
    host.brain_mut().drives.hunger = 1.0;
    let text = std::fs::read_to_string(root.join("species/ecology/generic.ron"))
        .map_err(|e| e.to_string())?;
    let mut config = EcoConfig::load(&text)?;
    if controlled {
        config.ant_spawn_per_s = 0.0;
        config.fly_spawn_per_s = 0.0;
    }
    let mut eco = Eco::new(config, 31_003)?;
    if controlled {
        let habitat = habitat_from_world(host.world(), scale)?;
        // Select the real, visible top edge by geometry, not by a guessed arc ID.
        let span = habitat
            .spans()
            .iter()
            .find(|s| {
                let (ax, ay) = s.a.xy();
                let (bx, by) = s.b.xy();
                s.id.starts_with("window:main:")
                    && ay == 280.0
                    && by == 280.0
                    && ax.min(bx) <= 560.0
                    && ax.max(bx) >= 560.0
            })
            .ok_or("missing controlled ant top span")?;
        let (ax, _) = span.a.xy();
        let (bx, _) = span.b.xy();
        eco.introduce_on_span(
            &habitat,
            PreyKind::Ant,
            &span.id,
            (560.0 - ax) / (bx - ax),
            if bx > ax { 1 } else { -1 },
        )?;
    }
    EcoSession::new(host, eco, scale)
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
fn id(v: Option<u64>) -> String {
    v.map_or_else(String::new, |x| x.to_string())
}
fn nutrition(kind: PreyKind) -> f64 {
    match kind {
        PreyKind::Ant => 0.15,
        PreyKind::Fly => 0.08,
    }
}
fn run(root: &Path, out: &Path, temperament: &str, controlled: bool) -> Result<(), String> {
    let case = if controlled {
        "ant_pursuit"
    } else {
        "autonomous"
    };
    let ticks = if controlled { 1800 } else { 3600 };
    let mut a = fixture(root, temperament, controlled)?;
    let mut b = fixture(root, temperament, controlled)?;
    let mut file = BufWriter::new(
        File::create(out.join(format!("{temperament}-{case}.csv"))).map_err(|e| e.to_string())?,
    );
    writeln!(file,"tick,action,phase,goal,rail,s,pace,body_x,body_y,heading,speed,stopped,hunger,energy,fear,clearance,ants,flies,airborne,spawn_ant,spawn_fly,landings,takeoffs,lost_support,request,confirmed,ack,rejected,nutrition,paired_equal,proof_kind,proof_distance_px,proof_radius_px,proof_size_px,proof_max_size_px,proof_landed,prey_state").map_err(|e|e.to_string())?;
    let mut previous = None;
    let mut previous_nutrition = 0.0;
    let mut captures = 0;
    let mut spawn_ants = 0;
    let mut spawn_flies = 0;
    let mut landed = 0;
    let mut peak: f64 = 0.0;
    let mut hunt_ticks = 0;
    for tick in 0..ticks {
        let before = a.host().brain().drives.hunger;
        let x = a
            .tick(&[], &[], 12, false, false)
            .map_err(|e| format!("tick {tick}: {e}"))?;
        let y = b
            .tick(&[], &[], 12, false, false)
            .map_err(|e| format!("paired tick {tick}: {e}"))?;
        let paired = x.brain.decision == y.brain.decision
            && x.brain.runtime.frame == y.brain.runtime.frame
            && x.brain.runtime.control == y.brain.runtime.control
            && x.brain.feedback == y.brain.feedback
            && x.brain.min_clearance.to_bits() == y.brain.min_clearance.to_bits()
            && x.events == y.events
            && x.confirmed == y.confirmed
            && x.acknowledged == y.acknowledged
            && x.rejected == y.rejected
            && x.evidence == y.evidence
            && a.ecology().prey() == b.ecology().prey()
            && a.host().brain().drives == b.host().brain().drives;
        let decision = &x.brain.decision;
        let mut sa = 0;
        let mut sf = 0;
        let mut l = 0;
        let mut takeoff = 0;
        let mut lost = 0;
        let mut fed = 0.0;
        for event in &x.events {
            match *event {
                EcoEvent::Spawned(_, PreyKind::Ant) => sa += 1,
                EcoEvent::Spawned(_, PreyKind::Fly) => sf += 1,
                EcoEvent::Landed(_) => l += 1,
                EcoEvent::TookOff(_) => takeoff += 1,
                EcoEvent::LostSupport(_) => lost += 1,
                EcoEvent::Captured(_, kind) => fed = nutrition(kind),
            }
        }
        let drives = &a.host().brain().drives;
        let expected = ((before - previous_nutrition).clamp(0.0, 1.0)
            + a.host().brain().temperament().rates.hunger * spider_brain::DT)
            .clamp(0.0, 1.0);
        let body = a.host().body();
        let ants = a
            .ecology()
            .prey()
            .iter()
            .filter(|p| p.kind == PreyKind::Ant)
            .count();
        let flies = a
            .ecology()
            .prey()
            .iter()
            .filter(|p| p.kind == PreyKind::Fly)
            .count();
        let airborne = a.ecology().prey().iter().filter(|p| !p.landed()).count();
        let (g, rail, s, pace) = goal(&decision.goal);
        let proof = x.evidence.map_or_else(
            || ",,,,,".to_string(),
            |p| {
                format!(
                    "{:?},{:.12},{:.12},{:.12},{:.12},{}",
                    p.kind, p.distance_px, p.radius_px, p.size_px, p.max_size_px, p.landed
                )
            },
        );
        let prey_state = a
            .ecology()
            .prey()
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
        writeln!(file,"{tick},{:?},{:?},{g},{rail},{s:.9},{pace},{:.9},{:.9},{:.9},{:.9},{},{:.12},{:.12},{:.12},{:.9},{ants},{flies},{airborne},{sa},{sf},{l},{takeoff},{lost},{},{},{},{},{fed:.2},{paired},{proof},{prey_state}",decision.action,decision.phase,body.pos.x,body.pos.y,body.heading,body.vel,x.brain.feedback.stopped,drives.hunger,drives.energy,drives.fear,x.brain.min_clearance,id(decision.capture),id(x.confirmed),id(x.acknowledged),id(x.rejected)).map_err(|e|e.to_string())?;
        if !paired
            || x.acknowledged != previous
            || x.rejected.is_some()
            || decision.capture != x.confirmed
            || (drives.hunger - expected).abs() > 1e-12
            || x.brain.min_clearance < 8.0
            || x.brain.feedback.blocked
            || body.vel.abs() > 200.0 + 1e-9
            || ants > a.ecology().config().max_ants
            || flies > a.ecology().config().max_flies
            || a.host().clamped_events() != 0
        {
            return Err(format!("ecological contract at tick {tick}: paired={paired}, request={:?}, confirmed={:?}, ack={:?}, rejected={:?}, expected_hunger={expected}, actual_hunger={}, blocked={}",decision.capture,x.confirmed,x.acknowledged,x.rejected,drives.hunger,x.brain.feedback.blocked));
        }
        previous = x.confirmed;
        previous_nutrition = fed;
        if x.confirmed.is_some() {
            captures += 1;
        }
        spawn_ants += sa;
        spawn_flies += sf;
        landed += l;
        peak = peak.max(body.vel.abs());
        if decision.action == Action::Hunt {
            hunt_ticks += 1;
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    if previous.is_some() || a.host().brain().save()? != b.host().brain().save()? {
        return Err("unacknowledged final capture or different final brain state".into());
    }
    if controlled && (captures != 1 || peak <= 45.0 || hunt_ticks == 0) {
        return Err(format!(
            "ant pursuit failed: captures={captures} peak={peak} hunt_ticks={hunt_ticks}"
        ));
    }
    if !controlled && (spawn_ants == 0 || spawn_flies == 0 || landed == 0) {
        return Err(format!(
            "autonomous life cycle incomplete: ant={spawn_ants} fly={spawn_flies} landed={landed}"
        ));
    }
    println!("PASS {temperament}/{case}: ticks={ticks} captures={captures} peak={peak:.3} spawn_ants={spawn_ants} spawn_flies={spawn_flies} landings={landed} paired=true");
    Ok(())
}
fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = std::env::args().nth(1).ok_or("usage: eco_probe OUTPUT")?;
    let out = Path::new(&output);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut failures = 0;
    for temperament in ["generic", "bold", "shy"] {
        for controlled in [true, false] {
            if let Err(e) = run(&root, out, temperament, controlled) {
                eprintln!(
                    "FAIL {temperament}/{}: {e}",
                    if controlled {
                        "ant_pursuit"
                    } else {
                        "autonomous"
                    }
                );
                failures += 1;
            }
        }
    }
    println!("eco_cases=6 failures={failures}");
    if failures > 0 {
        return Err(format!("{failures} ecology cases failed"));
    }
    Ok(())
}
