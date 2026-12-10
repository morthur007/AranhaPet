//! B4a restart: real spatial/jump motor, no forced prey or hunger.
use spider_brain::{Action, Goal, Kind, Temperament};
use spider_bridge::{
    brain_host::{
        jump_behavior::{BehaviorTick, JumpBrainHost, JumpCause},
        BrainHost, ScreenStimulus,
    },
    eco_host::jumping::JumpEcoSession,
    spatial_audit::AuditLimits,
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::Vec2;
use spider_eco::{Eco, EcoConfig, EcoEvent, PreyKind};
use spider_world::{Rect, Window, WorldConfig};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

fn fixture(
    root: &Path,
    name: &str,
    seed: u64,
    cost: f64,
    deliberate: bool,
) -> Result<JumpEcoSession, String> {
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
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
    let temp = fs::read_to_string(root.join(format!("species/temperament/{name}.ron")))
        .map_err(|e| e.to_string())?;
    let host = BrainHost::new(
        species,
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0))?,
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1900.0, 1100.0))?,
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        CanonVec2::new(1100.0, 700.0),
        0.0,
        Temperament::load(&temp)?,
        seed,
    )?
    .with_spatial(
        &root.join("species/anatomy/generic.ron"),
        AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?,
    )?;
    let eco = Eco::new(
        EcoConfig::load(
            &fs::read_to_string(root.join("species/ecology/generic.ron"))
                .map_err(|e| e.to_string())?,
        )?,
        seed,
    )?;
    let host = JumpBrainHost::new(host)?.with_jump_energy_cost(cost)?;
    let host = if deliberate {
        host.with_deliberate_hunt()?
    } else {
        host
    };
    JumpEcoSession::new(host, eco, scale)
}

fn external(tick: u64) -> Vec<ScreenStimulus> {
    // Fixed world-coordinate stimulus, independent of spider position.
    // A quiet interval separates brief sweeps; not a forced escape command.
    let cycle = tick % 7200;
    if !(3600..3720).contains(&cycle) {
        return vec![];
    }
    let t = (cycle - 3600) as f64 / 60.0;
    vec![ScreenStimulus {
        id: 7,
        kind: Kind::Cursor,
        pos: ScreenVec2::new(300.0 + 180.0 * t, 280.0),
        vel: ScreenVec2::new(180.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: t,
        size_px: 0.0,
        landed: false,
    }]
}
fn same_motion(a: &BehaviorTick, b: &BehaviorTick) -> bool {
    match (a, b) {
        (BehaviorTick::Ground(x), BehaviorTick::Ground(y)) => {
            x.runtime.frame == y.runtime.frame
                && x.runtime.control == y.runtime.control
                && x.feedback == y.feedback
                && x.min_clearance.to_bits() == y.min_clearance.to_bits()
        }
        (BehaviorTick::Jump(x), BehaviorTick::Jump(y)) => {
            x.motion.tick == y.motion.tick
                && x.motion.samples == y.motion.samples
                && x.motion.landed == y.motion.landed
                && x.motion.deferred == y.motion.deferred
                && x.motion.released_support == y.motion.released_support
                && x.launch == y.launch
        }
        _ => false,
    }
}
fn id(x: Option<u64>) -> String {
    x.map_or_else(String::new, |v| v.to_string())
}
fn run(
    root: &Path,
    out: &Path,
    name: &str,
    seed: u64,
    cost: f64,
    ticks: u64,
    deliberate: bool,
) -> Result<(), String> {
    let mut a = fixture(root, name, seed, cost, deliberate)?;
    let mut b = fixture(root, name, seed, cost, deliberate)?;
    let mut trace = BufWriter::new(
        fs::File::create(out.join(format!("{name}-{seed}.csv"))).map_err(|e| e.to_string())?,
    );
    writeln!(trace,"tick,action,phase,goal,reflex,mode,x,y,speed,stopped,blocked,clearance,hunger,energy,fear,curiosity,boredom,alertness,shelter_need,silk,visible_prey,eligible_prey,routed_prey,target,nearest_mouth,hunt_score,jump_gate,launch,launch_target,landed,preload_energy,jump_debit,spent,request,confirmed,ack,nutrition,proof_distance,proof_radius,proof_size,proof_max,proof_landed,spawn_ant,spawn_fly,fly_landings,takeoffs,ants,flies,airborne,paired,elapsed_ms").map_err(|e| e.to_string())?;
    let mut pending = None;
    let mut tick = 0;
    let mut previous_nutrition = 0.0;
    while tick < ticks || a.host().jumping() || pending.is_some() {
        if tick >= ticks + 240 {
            return Err("tail exceeded 240 ticks".into());
        }
        let stimuli = external(tick);
        let quiet = tick % 7200 >= 6000;
        let before = a.host().pose();
        let old_hunger = a.host().brain().drives.hunger;
        let old_spent = a.host().jump_energy_spent();
        let start = Instant::now();
        let x = a.tick(&stimuli, &[], 12, quiet, false)?;
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        let y = b.tick(&stimuli, &[], 12, quiet, false)?;
        let paired = x.brain.tick() == tick + 1
            && y.brain.tick() == tick + 1
            && a.ecology().tick() == tick + 1
            && b.ecology().tick() == tick + 1
            && x.brain.decision() == y.brain.decision()
            && same_motion(&x.brain, &y.brain)
            && x.events == y.events
            && x.confirmed == y.confirmed
            && x.acknowledged == pending
            && y.acknowledged == pending
            && x.rejected.is_none()
            && y.rejected.is_none()
            && x.evidence == y.evidence
            && a.ecology().prey() == b.ecology().prey()
            && a.host().stats() == b.host().stats()
            && a.host().brain().drives == b.host().brain().drives
            && a.host().brain().tracks == b.host().brain().tracks
            && a.host().brain().visits == b.host().brain().visits
            && a.host().last_gate() == b.host().last_gate()
            && a.host().preparing_hunt() == b.host().preparing_hunt()
            && a.host().preparation_stats() == b.host().preparation_stats()
            && a.host().jump_energy_spent().to_bits() == b.host().jump_energy_spent().to_bits();
        let d = x.brain.decision();
        let drives = &a.host().brain().drives;
        let cfg = a.host().brain().temperament();
        let expected = ((old_hunger - previous_nutrition).clamp(0.0, 1.0)
            + cfg.rates.hunger * spider_brain::DT)
            .clamp(0.0, 1.0);
        let mut launch = "";
        let mut launch_target = None;
        let mut preload = 0.0;
        let (mode, landed, stopped, blocked, clearance) = match &x.brain {
            BehaviorTick::Ground(g) => {
                if g.min_clearance < 8.0
                    || !g.runtime.frame.violations.is_empty()
                    || g.runtime.frame.body.vel.abs() > 200.0 + 1e-9
                {
                    return Err(format!("ground invariant {tick}"));
                }
                (
                    "ground",
                    false,
                    g.feedback.stopped,
                    g.feedback.blocked,
                    g.min_clearance.to_string(),
                )
            }
            BehaviorTick::Jump(j) => {
                if x.confirmed.is_some() || d.capture.is_some() || j.motion.samples.len() != 16 {
                    return Err(format!("jump contract {tick}"));
                }
                if let Some(l) = j.launch {
                    preload = l.evidence.preload_energy;
                    match l.cause {
                        JumpCause::Hunt(pid) => {
                            launch = "Hunt";
                            launch_target = Some(pid);
                        }
                        JumpCause::Flee => launch = "Flee",
                    }
                }
                (
                    "jump",
                    j.motion.landed,
                    j.motion.landed,
                    false,
                    String::new(),
                )
            }
        };
        let spent = a.host().jump_energy_spent();
        let debit = spent - old_spent;
        let expected_debit =
            cost * cfg.rates.energy_move * preload / (0.5 * cfg.motion.run * cfg.motion.run);
        if !paired
            || (expected - drives.hunger).abs() > 1e-12
            || (debit - expected_debit).abs() > 1e-12
            || d.capture != x.confirmed
            || x.confirmed.is_some() != x.evidence.is_some()
            || (mode == "ground" && blocked)
        {
            return Err(format!("paired/accounting/route contract at {tick}: paired={paired}, blocked={blocked}, debit={debit}"));
        }
        let (mut sa, mut sf, mut fl, mut to) = (0, 0, 0, 0);
        let mut nutrition = 0.0;
        for e in &x.events {
            match *e {
                EcoEvent::Spawned(_, PreyKind::Ant) => sa += 1,
                EcoEvent::Spawned(_, PreyKind::Fly) => sf += 1,
                EcoEvent::Landed(_) => fl += 1,
                EcoEvent::TookOff(_) => to += 1,
                EcoEvent::Captured(_, kind) => {
                    nutrition = match kind {
                        PreyKind::Ant => 0.15,
                        PreyKind::Fly => 0.08,
                    }
                }
                EcoEvent::LostSupport(_) => {}
            }
        }
        let proof = x.evidence.map_or_else(
            || ",,,,".to_string(),
            |p| {
                format!(
                    "{:.12},{:.12},{:.12},{:.12},{}",
                    p.distance_px, p.radius_px, p.size_px, p.max_size_px, p.landed
                )
            },
        );
        let visible = a
            .host()
            .brain()
            .tracks
            .iter()
            .filter(|t| t.last_seen == tick && t.stimulus.kind.prey());
        let visible_count = visible.clone().count();
        let eligible = visible
            .filter(|t| {
                t.stimulus.edible()
                    && t.stimulus.size < cfg.max_prey_ratio * spider_bridge::canonical_reach()
            })
            .collect::<Vec<_>>();
        let routed = if mode == "ground" || !launch.is_empty() {
            eligible
                .iter()
                .filter(|t| a.host().cached_prey_route(t.stimulus.id))
                .count()
        } else {
            0
        };
        let nearest = eligible
            .iter()
            .map(|t| before.mouth.distance(t.stimulus.pos))
            .min_by(f64::total_cmp)
            .map_or_else(String::new, |v| format!("{v:.9}"));
        let hunt_score = d
            .scores
            .iter()
            .find(|s| s.action == Action::Hunt)
            .map_or(0.0, |s| s.value);
        let goal = match &d.goal {
            Goal::GoTo { .. } => "GoTo",
            Goal::Follow { .. } => "Follow",
            Goal::Face { .. } => "Face",
            Goal::Hold => "Hold",
        };
        let p = a.host().pose();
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
        let air = a.ecology().prey().iter().filter(|p| !p.landed()).count();
        writeln!(trace,"{tick},{:?},{:?},{goal},{},{mode},{:.12},{:.12},{:.12},{stopped},{blocked},{clearance},{:.12},{:.12},{:.12},{:.12},{:.12},{:.12},{:.12},{:.12},{visible_count},{},{routed},{},{nearest},{hunt_score:.12},{:?},{launch},{},{landed},{preload:.12},{debit:.12},{spent:.12},{},{},{},{nutrition:.2},{proof},{sa},{sf},{fl},{to},{ants},{flies},{air},{paired},{elapsed:.6}",
            d.action,d.phase,d.reflex,p.center.x,p.center.y,p.speed,drives.hunger,drives.energy,drives.fear,drives.curiosity,drives.boredom,drives.alertness,drives.shelter_need,drives.silk,eligible.len(),id(a.host().brain().target_id()),a.host().last_gate(),id(launch_target),id(d.capture),id(x.confirmed),id(x.acknowledged)).map_err(|e|e.to_string())?;
        previous_nutrition = nutrition;
        pending = x.confirmed;
        tick += 1;
    }
    trace.flush().map_err(|e| e.to_string())?;
    if a.host().brain().save()? != b.host().brain().save()? {
        return Err("final brain mismatch".into());
    }
    let prep = a.host().preparation_stats();
    if prep.started
        != prep.launched
            + prep.cancelled
            + prep.timed_out
            + prep.rejected
            + u64::from(a.host().preparing_hunt().is_some())
    {
        return Err("hunt preparation accounting".into());
    }
    println!(
        "PASS {name}/{seed}: ticks={tick}, stats={:?}, spent={}, preparation={prep:?}",
        a.host().stats(),
        a.host().jump_energy_spent()
    );
    Ok(())
}
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args
        .next()
        .ok_or("usage: brain_resume OUTPUT SECONDS SEED COST")?;
    let seconds: u64 = args
        .next()
        .ok_or("seconds")?
        .parse()
        .map_err(|_| "invalid seconds")?;
    let seed: u64 = args
        .next()
        .ok_or("seed")?
        .parse()
        .map_err(|_| "invalid seed")?;
    let cost: f64 = args
        .next()
        .ok_or("cost")?
        .parse()
        .map_err(|_| "invalid cost")?;
    let strategy = args.next().unwrap_or_else(|| "legacy".into());
    if !(1..=3600).contains(&seconds)
        || !matches!(strategy.as_str(), "legacy" | "deliberate")
        || args.next().is_some()
    {
        return Err("invalid arguments (strategy: legacy|deliberate)".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut failures = 0;
    for name in ["generic", "bold", "shy"] {
        if let Err(e) = run(
            &root,
            out,
            name,
            seed,
            cost,
            seconds * 60,
            strategy == "deliberate",
        ) {
            eprintln!("FAIL {name}/{seed}: {e}");
            fs::write(out.join(format!("{name}-{seed}-error.txt")), e)
                .map_err(|e| e.to_string())?;
            failures += 1;
        }
    }
    if failures > 0 {
        return Err(format!("{failures} sessions failed"));
    }
    Ok(())
}
