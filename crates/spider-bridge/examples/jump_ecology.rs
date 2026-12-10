//! J2d sampled autonomous paired pilot. No injected prey or hunger override.
use spider_brain::{Kind, Temperament};
use spider_bridge::{
    brain_host::{
        jump_behavior::{BehaviorTick, JumpBrainHost},
        BrainHost, ScreenStimulus,
    },
    eco_host::jumping::JumpEcoSession,
    spatial_audit::AuditLimits,
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::Vec2;
use spider_eco::{Eco, EcoConfig, EcoEvent};
use spider_world::{Rect, Window, WorldConfig};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

fn fixture(root: &Path, name: &str) -> Result<JumpEcoSession, String> {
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
        17,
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
        17,
    )?;
    JumpEcoSession::new(JumpBrainHost::new(host)?, eco, scale)
}

fn external(tick: u64, session: &JumpEcoSession) -> Vec<ScreenStimulus> {
    // Controlled external threat pulse, not a forced jump command or prey.
    // Only at the initial tick: a vibration behind the initial heading.
    if tick != 0 {
        return Vec::new();
    }
    let p = session.host().pose();
    let rear = p.center.vec() - Vec2::from_angle(p.heading) * 100.0;
    vec![ScreenStimulus {
        id: 7,
        kind: Kind::Vibration,
        pos: ScreenVec2::new(rear.x * 0.4, rear.y * 0.4),
        vel: ScreenVec2::new(0.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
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

fn run(
    root: &Path,
    out: &Path,
    name: &str,
    ticks: u64,
    summary: &mut impl Write,
) -> Result<u64, String> {
    let mut a = fixture(root, name)?;
    let mut b = fixture(root, name)?;
    let mut trace = BufWriter::new(
        fs::File::create(out.join(format!("{name}-ticks.csv"))).map_err(|e| e.to_string())?,
    );
    writeln!(trace,"tick,action,phase,mode,body_x,body_y,heading,speed,launch,landed,request,confirmed,ack,prey,attempts,rejected,elapsed_ms").map_err(|e|e.to_string())?;
    let mut pending = None;
    let mut captures = 0_u64;
    let mut spawned = 0_u64;
    let mut peak = 0.0_f64;
    let mut total = 0.0;
    let mut tick = 0;
    while tick < ticks || a.host().jumping() || pending.is_some() {
        let input = external(tick, &a);
        let start = Instant::now();
        let x = a.tick(&input, &[], 12, false, tick == 0)?;
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        let y = b.tick(&input, &[], 12, false, tick == 0)?;
        peak = peak.max(elapsed);
        total += elapsed;
        if x.brain.tick() != tick + 1
            || y.brain.tick() != tick + 1
            || a.ecology().tick() != tick + 1
            || b.ecology().tick() != tick + 1
            || x.brain.decision() != y.brain.decision()
            || !same_motion(&x.brain, &y.brain)
            || x.events != y.events
            || x.confirmed != y.confirmed
            || x.acknowledged != pending
            || y.acknowledged != pending
            || x.rejected.is_some()
            || y.rejected.is_some()
            || x.evidence != y.evidence
            || a.ecology().prey() != b.ecology().prey()
            || a.host().stats() != b.host().stats()
            || a.host().brain().drives != b.host().brain().drives
        {
            return Err(format!("{name} paired ecological mismatch at {tick}"));
        }
        if x.confirmed.is_some()
            && !x.evidence.is_some_and(|p| {
                p.landed && p.distance_px <= p.radius_px && p.size_px < p.max_size_px
            })
        {
            return Err(format!("{name} capture without proof at {tick}"));
        }
        pending = x.confirmed;
        captures += u64::from(pending.is_some());
        spawned += x
            .events
            .iter()
            .filter(|e| matches!(e, EcoEvent::Spawned(..)))
            .count() as u64;
        let (mode, launch, landed) = match &x.brain {
            BehaviorTick::Ground(g) => {
                if g.min_clearance < 8.0 || !g.runtime.frame.violations.is_empty() {
                    return Err("ground margin".into());
                }
                ("ground", false, false)
            }
            BehaviorTick::Jump(j) => {
                if x.confirmed.is_some()
                    || x.brain.decision().capture.is_some()
                    || j.motion.samples.len() != 16
                {
                    return Err("airborne capture or substep count".into());
                }
                ("jump", j.launch.is_some(), j.motion.landed)
            }
        };
        let p = a.host().pose();
        let d = x.brain.decision();
        let stats = a.host().stats();
        writeln!(trace,"{},{:?},{:?},{mode},{:.9},{:.9},{:.9},{:.9},{launch},{landed},{},{},{},{},{},{},{elapsed:.6}",tick+1,d.action,d.phase,p.center.x,p.center.y,p.heading,p.speed,d.capture.is_some(),x.confirmed.is_some(),x.acknowledged.is_some(),a.ecology().prey().len(),stats.attempts,stats.rejected).map_err(|e|e.to_string())?;
        tick += 1;
        // A finite tail can close only the jump/capture already in progress.
        if tick > ticks + 240 {
            return Err("pilot tail exceeded 240 ticks".into());
        }
    }
    if a.host().brain().save()? != b.host().brain().save()? {
        return Err("paired final brain mismatch".into());
    }
    let s = a.host().stats();
    if s.hunts + s.escapes != s.landings || s.attempts != s.hunts + s.escapes + s.rejected {
        return Err("jump counters mismatch".into());
    }
    writeln!(
        summary,
        "{name},{tick},{spawned},{captures},{},{},{},{},{},{:.6},{peak:.6}",
        s.attempts,
        s.rejected,
        s.hunts,
        s.escapes,
        s.jump_ticks,
        total / tick as f64
    )
    .map_err(|e| e.to_string())?;
    summary.flush().map_err(|e| e.to_string())?;
    println!("PASS {name}: ticks={tick} captures={captures} {s:?} peak_ms={peak:.3}");
    Ok(s.landings)
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args
        .next()
        .ok_or("usage: jump_ecology OUTPUT [seconds=120]")?;
    let seconds: u64 = args
        .next()
        .map_or(Ok(120), |s| s.parse())
        .map_err(|_| "invalid seconds")?;
    if !(1..=3600).contains(&seconds) || args.next().is_some() {
        return Err("seconds must be 1..=3600".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut summary =
        BufWriter::new(fs::File::create(out.join("pilot.csv")).map_err(|e| e.to_string())?);
    writeln!(summary,"temperament,ticks,spawned,captures,attempts,rejected,hunt_jumps,flee_jumps,jump_ticks,mean_ms,peak_ms").map_err(|e|e.to_string())?;
    let mut passed = 0;
    let mut landings = 0;
    for name in ["generic", "bold", "shy"] {
        match run(&root, out, name, seconds * 60, &mut summary) {
            Ok(n) => {
                passed += 1;
                landings += n;
            }
            Err(e) => {
                fs::write(out.join(format!("{name}-error.txt")), &e).map_err(|e| e.to_string())?;
                eprintln!("FAIL {name}: {e}");
            }
        }
    }
    let status = if passed == 3 && landings > 0 {
        "PASS_JUMP_ECOLOGY_PAIRED_SAMPLED"
    } else {
        "JUMP_ECOLOGY_REVIEW_REQUIRED"
    };
    let text=format!("status={status}\npassed={passed}/3\nseconds={seconds}\nlandings={landings}\nworld_policy=deferred_snapshot\nbrain_connected=true\n");
    fs::write(out.join("summary.txt"), &text).map_err(|e| e.to_string())?;
    print!("{text}");
    if passed != 3 || landings == 0 {
        return Err("jump ecology review required".into());
    }
    Ok(())
}
