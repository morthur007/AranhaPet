//! B6: paired real ecological clocks, with and without the active spatial gate.
use spider_brain::{Action, Kind, Phase, Temperament};
use spider_bridge::{
    brain_host::{BrainHost, ScreenStimulus},
    eco_host::EcoSession,
    spatial_audit::AuditLimits,
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::Vec2;
use spider_eco::{Eco, EcoConfig, EcoEvent};
use spider_world::{Rect, Window, WorldConfig};
use std::{collections::VecDeque, fs, io::Write, path::Path, time::Instant};

fn fixture(root: &Path, temperament: &str, seed: u64, spatial: bool) -> Result<EcoSession, String> {
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let temp = fs::read_to_string(root.join(format!("species/temperament/{temperament}.ron")))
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
    let host = if spatial {
        host.with_spatial(
            &root.join("species/anatomy/generic.ron"),
            AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?,
        )?
    } else {
        host
    };
    let cfg =
        fs::read_to_string(root.join("species/ecology/generic.ron")).map_err(|e| e.to_string())?;
    let eco = Eco::new(EcoConfig::load(&cfg)?, seed ^ 0x4543_4f4c_4f47_5901)?;
    EcoSession::new(host, eco, scale)
}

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

fn timing(samples: &mut [f64]) -> (f64, f64, f64) {
    samples.sort_by(f64::total_cmp);
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    (
        mean,
        samples[(samples.len() - 1) * 99 / 100],
        samples[samples.len() - 1],
    )
}

fn run(
    root: &Path,
    out: &Path,
    name: &str,
    ticks: u64,
    seed: u64,
    csv: &mut impl Write,
) -> Result<u64, String> {
    let mut legacy = fixture(root, name, seed, false)?;
    let mut active = fixture(root, name, seed, true)?;
    let mut base_time = Vec::with_capacity(ticks as usize);
    let mut spatial_time = Vec::with_capacity(ticks as usize);
    let mut pending = None;
    let mut captures = 0_u64;
    let mut tick = 0;
    let mut hunt = 0_u64;
    let mut strike = 0_u64;
    let mut requests = 0_u64;
    let mut spawned = 0_u64;
    let mut landed_ticks = 0_u64;
    let mut min_planar = f64::INFINITY;
    let mut trace = VecDeque::with_capacity(120);
    let mut coverage = std::io::BufWriter::new(
        fs::File::create(out.join(format!("{name}-coverage.csv"))).map_err(|e| e.to_string())?,
    );
    writeln!(coverage, "tick,hunt_ticks,strike_ticks,capture_requests,spawned,landed_prey_ticks,captures,min_planar_gap,margin_interventions,margin_stops,margin_preview_ticks,max_stop_streak")
        .map_err(|e| e.to_string())?;
    let mut hunting = std::io::BufWriter::new(
        fs::File::create(out.join(format!("{name}-hunt.log"))).map_err(|e| e.to_string())?,
    );
    while tick < ticks || (tick == ticks && pending.is_some()) {
        let pre_pose = active.host().pose();
        let stimuli = external(tick);
        let hour = ((12 + tick / 216_000) % 24) as u8;
        let quiet = tick % 18_000 >= 14_400;
        let start = Instant::now();
        let a = legacy
            .tick(&stimuli, &[], hour, quiet, false)
            .map_err(|e| {
                let history = trace.iter().cloned().collect::<Vec<String>>().join("\n");
                let path = out.join(format!("{name}-last120.log"));
                let evidence = fs::write(path, history);
                format!("legacy {name} tick {tick}: {e}; history={evidence:?}")
            })?;
        base_time.push(start.elapsed().as_secs_f64() * 1000.0);
        let start = Instant::now();
        let b = active
            .tick(&stimuli, &[], hour, quiet, false)
            .map_err(|e| {
                let history = trace.iter().cloned().collect::<Vec<String>>().join("\n");
                let path = out.join(format!("{name}-last120.log"));
                let evidence = fs::write(path, history);
                format!("spatial {name} tick {tick}: {e}; history={evidence:?}")
            })?;
        spatial_time.push(start.elapsed().as_secs_f64() * 1000.0);
        // Excluded from timing. The fixture uses 0.4 physical px / canonical u.
        // Record the exact pre-motor mouth, post-ecology prey, and takeoff events.
        if (b.brain.decision.action == Action::Hunt && tick.is_multiple_of(30))
            || b.events
                .iter()
                .any(|e| matches!(e, EcoEvent::TookOff(_) | EcoEvent::Captured(..)))
        {
            let nearest = active
                .ecology()
                .prey()
                .iter()
                .filter(|p| p.landed())
                .map(|p| {
                    let (x, y) = p.pos.xy();
                    Vec2::new(x / 0.4, y / 0.4).dist(pre_pose.mouth.vec())
                })
                .min_by(f64::total_cmp);
            writeln!(hunting, "tick={tick} pre_pose={pre_pose:?} nearest_landed_u={nearest:?} decision={:?} feedback={:?} prey={:?} events={:?} evidence={:?}",
                b.brain.decision, b.brain.feedback, active.ecology().prey(), b.events, b.evidence).map_err(|e| e.to_string())?;
            if tick.is_multiple_of(3600) || b.confirmed.is_some() {
                hunting.flush().map_err(|e| e.to_string())?;
            }
        }
        let guard = active.host().spatial().ok_or("missing active guard")?;
        let margin = active.host().margin_stats().ok_or("missing planar guard")?;
        if trace.len() == 120 {
            trace.pop_front();
        }
        trace.push_back(format!("tick={} body={:?} action={:?} phase={:?} goal={:?} control={:?} gap={:.12} margin={margin:?}",
            tick + 1, b.brain.runtime.frame.body, b.brain.decision.action, b.brain.decision.phase,
            b.brain.decision.goal, b.brain.runtime.control, b.brain.min_clearance));
        let paired = legacy.host().margin_stats() == Some(margin)
            && a.brain.decision == b.brain.decision
            && a.brain.runtime.frame == b.brain.runtime.frame
            && a.brain.runtime.control == b.brain.runtime.control
            && a.brain.runtime.support_transferred == b.brain.runtime.support_transferred
            && a.brain.feedback == b.brain.feedback
            && a.brain.min_clearance.to_bits() == b.brain.min_clearance.to_bits()
            && a.events == b.events
            && a.confirmed == b.confirmed
            && a.acknowledged == b.acknowledged
            && a.rejected == b.rejected
            && a.evidence == b.evidence
            && legacy.ecology().prey() == active.ecology().prey()
            && legacy.host().brain().drives == active.host().brain().drives
            && legacy.host().brain().tracks == active.host().brain().tracks
            && legacy.host().brain().visits == active.host().brain().visits;
        if !paired
            || b.acknowledged != pending
            || b.rejected.is_some()
            || b.brain.decision.capture != b.confirmed
            || b.brain.feedback.blocked
            || guard.policy().accepted != tick + 1
            || guard.audit().frames != tick + 1
            || guard.policy().brakes != 0
            || guard.policy().holds != 0
            || guard.policy().rejected != 0
            || guard.last_pose().is_none_or(|p| p.tick != tick + 1)
            || active.ecology().tick() != tick + 1
            || b.brain.runtime.frame.tick != tick + 1
            || active.host().clamped_events() != 0
        {
            return Err(format!("paired ecological gate {name} tick {tick}: paired={paired}, policy={:?}, feedback={:?}", guard.policy(), b.brain.feedback));
        }
        pending = b.confirmed;
        captures += u64::from(pending.is_some());
        hunt += u64::from(b.brain.decision.action == Action::Hunt);
        strike += u64::from(b.brain.decision.phase == Phase::Strike);
        requests += u64::from(b.brain.decision.capture.is_some());
        spawned += b
            .events
            .iter()
            .filter(|e| matches!(e, EcoEvent::Spawned(..)))
            .count() as u64;
        landed_ticks += u64::from(active.ecology().prey().iter().any(|p| p.landed()));
        min_planar = min_planar.min(b.brain.min_clearance);
        tick += 1;
        if tick.is_multiple_of(3600) || tick >= ticks {
            writeln!(coverage, "{tick},{hunt},{strike},{requests},{spawned},{landed_ticks},{captures},{min_planar:.9},{},{},{},{}",
                margin.interventions, margin.stop_interventions, margin.preview_ticks, margin.max_stop_streak)
                .map_err(|e| e.to_string())?;
            coverage.flush().map_err(|e| e.to_string())?;
        }
    }
    if pending.is_some() || legacy.host().brain().save()? != active.host().brain().save()? {
        return Err(format!("{name}: pending capture or final brain mismatch"));
    }
    let guard = active.host().spatial().ok_or("missing final guard")?;
    let gap = guard.body_clearance().ok_or("missing body clearance")?;
    if !guard.audit().passed() {
        return Err(format!("{name}: cumulative audit"));
    }
    let (bm, bp, bx) = timing(&mut base_time);
    let (am, ap, ax) = timing(&mut spatial_time);
    writeln!(
        csv,
        "{name},{tick},{captures},{:.9},{:.9},{bm:.6},{bp:.6},{bx:.6},{am:.6},{ap:.6},{ax:.6}",
        gap.min_leg_gap, gap.min_floor_gap
    )
    .map_err(|e| e.to_string())?;
    csv.flush().map_err(|e| e.to_string())?;
    println!("PASS {name}: {tick} paired ticks, {captures} captures, active mean={am:.3} ms p99={ap:.3} ms");
    Ok(captures)
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let out = args
        .next()
        .ok_or("usage: biomechanics_b6 OUTPUT [seconds=3600] [generic|bold|shy]")?;
    let seconds: u64 = args
        .next()
        .map_or(Ok(3600), |v| v.parse())
        .map_err(|_| "invalid seconds")?;
    let selected = args.next();
    let names: &[&str] = match selected.as_deref() {
        None => &["generic", "bold", "shy"],
        Some("generic") => &["generic"],
        Some("bold") => &["bold"],
        Some("shy") => &["shy"],
        Some(_) => return Err("temperament must be generic, bold or shy".into()),
    };
    if !(1..=3600).contains(&seconds) || args.next().is_some() {
        return Err("seconds must be 1..=3600".into());
    }
    let out = Path::new(&out);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut csv =
        std::io::BufWriter::new(fs::File::create(out.join("host.csv")).map_err(|e| e.to_string())?);
    writeln!(csv,"temperament,ticks,captures,min_body_gap,min_floor_gap,legacy_mean_ms,legacy_p99_ms,legacy_max_ms,active_mean_ms,active_p99_ms,active_max_ms").map_err(|e|e.to_string())?;
    let mut passed = 0;
    let mut captures = 0;
    for &name in names {
        match run(&root, out, name, seconds * 60, 17, &mut csv) {
            Ok(n) => {
                passed += 1;
                captures += n;
            }
            Err(e) => {
                fs::write(out.join(format!("{name}-error.txt")), &e).map_err(|e| e.to_string())?;
                eprintln!("FAIL {name}: {e}");
            }
        }
    }
    let status = if selected.is_some() && passed == names.len() {
        "DIAGNOSTIC_SUBSET"
    } else if selected.is_none() && passed == 3 && seconds == 3600 && captures > 0 {
        "PASS_PAIRED_HOSTS_SAMPLED"
    } else if selected.is_none() && passed == 3 && seconds < 3600 {
        "DIAGNOSTIC_SHORT"
    } else {
        "REVIEW_REQUIRED"
    };
    let summary = format!(
        "status={status}\npassed={passed}/{}\nseconds={seconds}\ncaptures={captures}\nseed=17\nselection={}\n",
        names.len(), selected.as_deref().unwrap_or("all")
    );
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    if status == "REVIEW_REQUIRED" {
        return Err("host gate requires review".into());
    }
    Ok(())
}
