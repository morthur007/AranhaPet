//! H1.5: real ecology, paired only by presence of irrelevant window events.
use spider_brain::{Action, Goal, Phase, Temperament};
use spider_bridge::{
    continuous::screen_domain,
    continuous_session::{ContinuousSession, ContinuousTick},
    free_runtime::FreeRuntime,
    spatial_audit::AuditLimits,
    CanonicalSpecies, Scale, ScreenRect, ScreenVec2, ScreenWorldInput,
};
use spider_core::{Body, Vec2};
use spider_eco::{Eco, EcoConfig, EcoEvent};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

fn fixture(root: &Path, name: &str, seed: u64) -> Result<ContinuousSession, String> {
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let screen = ScreenRect {
        min: ScreenVec2::new(0.0, 0.0),
        max: ScreenVec2::new(960.0, 720.0),
    };
    let scale = Scale::new(
        0.4,
        screen.min,
        1.0,
        screen,
        10.0,
        species.envelope().extent(),
    )
    .map_err(|e| e.to_string())?;
    let runtime = FreeRuntime::new(
        screen_domain(scale, screen, &species, 10.0)?,
        &species,
        Body::new(Vec2::new(1200.0, 900.0), 0.0),
        &root.join("species/anatomy/generic.ron"),
        AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?,
    )?;
    let temp = fs::read_to_string(root.join(format!("species/temperament/{name}.ron")))
        .map_err(|e| e.to_string())?;
    let cfg =
        fs::read_to_string(root.join("species/ecology/generic.ron")).map_err(|e| e.to_string())?;
    let eco = Eco::new(EcoConfig::load(&cfg)?, seed ^ 0x4543_4f4c_4f47_5901)?;
    ContinuousSession::new(runtime, eco, scale, Temperament::load(&temp)?, seed)
}

fn paired(
    a: &ContinuousSession,
    b: &ContinuousSession,
    x: &ContinuousTick,
    y: &ContinuousTick,
) -> bool {
    x.decision == y.decision
        && x.feedback == y.feedback
        && x.events == y.events
        && x.confirmed == y.confirmed
        && x.acknowledged == y.acknowledged
        && x.rejected == y.rejected
        && x.evidence == y.evidence
        && x.motor.frame == y.motor.frame
        && x.motor.spatial == y.motor.spatial
        && x.motor.disposition == y.motor.disposition
        && x.motor.requested == y.motor.requested
        && x.motor.applied == y.motor.applied
        && x.motor.arrived == y.motor.arrived
        && a.runtime().audit() == b.runtime().audit()
        && a.runtime().stats() == b.runtime().stats()
        && a.runtime().margin_stats() == b.runtime().margin_stats()
        && a.ecology().prey() == b.ecology().prey()
        && a.brain().drives == b.brain().drives
        && a.brain().tracks == b.brain().tracks
        && a.brain().visits == b.brain().visits
}

// Actual committed joints and physical prey coordinates, in canonical XY.
// The fixed 0.4 scale and zero translation are properties of this fixture.
fn visual(out: &mut impl Write, s: &ContinuousSession, x: &ContinuousTick) -> std::io::Result<()> {
    let body = x.motor.frame.body;
    let mouth = s.pose().mouth;
    write!(out, "{{\"tick\":{},\"body\":[{},{},{}],\"mouth\":[{},{}],\"action\":\"{:?}\",\"phase\":\"{:?}\",\"legs\":[", x.motor.frame.tick, body.pos.x, body.pos.y, body.heading, mouth.x, mouth.y, x.decision.action, x.decision.phase)?;
    for (i, leg) in x.motor.spatial.legs.iter().enumerate() {
        if i != 0 {
            write!(out, ",")?;
        }
        write!(out, "{{\"stance\":{},\"points\":[", leg.stance)?;
        if let Ok(g) = &leg.geometry {
            for (j, p) in g.joints.iter().enumerate() {
                if j != 0 {
                    write!(out, ",")?;
                }
                write!(out, "[{},{},{}]", p.x, p.y, p.z)?;
            }
        }
        write!(out, "]}}")?;
    }
    write!(out, "],\"prey\":[")?;
    for (i, p) in s.ecology().prey().iter().enumerate() {
        if i != 0 {
            write!(out, ",")?;
        }
        let (px, py) = p.pos.xy();
        write!(
            out,
            "{{\"id\":{},\"kind\":\"{:?}\",\"landed\":{},\"xy\":[{},{}],\"size\":{}}}",
            p.id,
            p.kind,
            p.landed(),
            px / 0.4,
            py / 0.4,
            p.size_px / 0.4
        )?;
    }
    write!(out, "],\"target\":")?;
    if let Goal::GoToPoint { target, .. } = &x.decision.goal {
        write!(out, "[{},{}]", target.x, target.y)?;
    } else {
        write!(out, "null")?;
    }
    writeln!(out, "}}")
}

fn percentiles(samples: &mut [f64]) -> [f64; 4] {
    samples.sort_by(f64::total_cmp);
    let n = samples.len() - 1;
    [
        samples[n * 50 / 100],
        samples[n * 95 / 100],
        samples[n * 99 / 100],
        samples[n],
    ]
}

fn run(root: &Path, out: &Path, name: &str, ticks: u64, seed: u64) -> Result<u64, String> {
    let mut a = fixture(root, name, seed)?;
    let mut b = fixture(root, name, seed)?;
    let mut times_a = Vec::with_capacity(ticks as usize);
    let mut times_b = Vec::with_capacity(ticks as usize);
    let mut replay = BufWriter::new(
        File::create(out.join(format!("{name}-visual.jsonl"))).map_err(|e| e.to_string())?,
    );
    let mut coverage = BufWriter::new(
        File::create(out.join(format!("{name}-coverage.csv"))).map_err(|e| e.to_string())?,
    );
    writeln!(coverage, "tick,x,y,heading,speed,action,phase,hunger,energy,prey,spawned,landings,captures,acks,requests,hunt_ticks,strike_ticks,travel_u,visits,brakes,holds,rejected,margin_interventions,min_gap,min_reach").map_err(|e| e.to_string())?;
    let mut trace = VecDeque::with_capacity(120);
    let mut pending = None;
    let (mut captures, mut acks, mut spawned, mut landings, mut requests, mut hunt, mut strike) =
        (0_u64, 0_u64, 0_u64, 0_u64, 0_u64, 0_u64, 0_u64);
    let mut travel = 0.0;
    let mut tick = 0_u64;
    let failure = |tick: u64, error: String, trace: &VecDeque<String>| {
        let history = trace.iter().cloned().collect::<Vec<_>>().join("\n");
        let saved = fs::write(out.join(format!("{name}-last120.log")), history);
        format!("{name} tick={tick}: {error}; trace={saved:?}")
    };
    while tick < ticks || (tick == ticks && pending.is_some()) {
        let old = a.pose().center;
        let changes = match tick % 180 {
            0 => vec![ScreenWorldInput::Move {
                id: "irrelevant".into(),
                delta: ScreenVec2::new(30.0, -8.0),
            }],
            60 => vec![ScreenWorldInput::Resize {
                id: "irrelevant".into(),
                rect: ScreenRect {
                    min: ScreenVec2::new(12.0, 20.0),
                    max: ScreenVec2::new(600.0, 440.0),
                },
            }],
            120 => vec![ScreenWorldInput::Close {
                id: "irrelevant".into(),
            }],
            _ => vec![],
        };
        // Natural pilot: original spawn rates, no injected prey or forced drives.
        let start = Instant::now();
        let x = a
            .tick(&[], &[], 12, false, false)
            .map_err(|e| failure(tick, e, &trace))?;
        times_a.push(start.elapsed().as_secs_f64() * 1000.0);
        let start = Instant::now();
        let y = b
            .tick(&[], &changes, 12, false, false)
            .map_err(|e| failure(tick, e, &trace))?;
        times_b.push(start.elapsed().as_secs_f64() * 1000.0);
        if trace.len() == 120 {
            trace.pop_front();
        }
        trace.push_back(format!("tick={tick} body={:?} goal={:?} action={:?} phase={:?} requested={:?} motor={:?} disposition={:?} prey={:?} events={:?} evidence={:?}", x.motor.frame.body, x.decision.goal, x.decision.action, x.decision.phase, x.motor.requested, x.motor.applied, x.motor.disposition, a.ecology().prey(), x.events, x.evidence));
        let r = a.runtime();
        let stats = r.stats();
        let capture_ok = match (x.confirmed, x.evidence) {
            (Some(id), Some(proof)) => {
                proof.landed
                    && proof.distance_px <= proof.radius_px
                    && proof.size_px < proof.max_size_px
                    && !a.ecology().prey().iter().any(|p| p.id == id)
            }
            (None, None) => true,
            _ => false,
        };
        let equal = paired(&a, &b, &x, &y);
        if !equal
            || !capture_ok
            || x.acknowledged != pending
            || x.rejected.is_some()
            || x.decision.capture != x.confirmed
            || x.decision.tick != tick
            || r.simulation().tick != tick + 1
            || x.motor.frame.tick != tick + 1
            || x.motor.spatial.tick != tick + 1
            || a.ecology().tick() != tick + 1
            || !r.audit().passed()
            || r.audit().frames != tick + 1
            || !r.world().contains_center(x.motor.frame.body.pos)
            || !x.motor.frame.violations.is_empty()
            || x.motor.frame.body.pos.dist(old.vec()) > 200.0 / 60.0 + 1e-9
            || stats.brakes != 0
            || stats.held != 0
            || stats.rejected != 0
            || x.feedback.blocked
            || x.feedback.support_released
            || stats.requested != tick + 1
        {
            replay.flush().map_err(|e| e.to_string())?;
            coverage.flush().map_err(|e| e.to_string())?;
            return Err(failure(tick, format!("gate: paired={equal} capture_ok={capture_ok} pending={pending:?} feedback={:?} stats={stats:?}", x.feedback), &trace));
        }
        pending = x.confirmed;
        captures += u64::from(pending.is_some());
        acks += u64::from(x.acknowledged.is_some());
        requests += u64::from(x.decision.capture.is_some());
        hunt += u64::from(x.decision.action == Action::Hunt);
        strike += u64::from(x.decision.phase == Phase::Strike);
        spawned += x
            .events
            .iter()
            .filter(|e| matches!(e, EcoEvent::Spawned(..)))
            .count() as u64;
        landings += x
            .events
            .iter()
            .filter(|e| matches!(e, EcoEvent::Landed(_)))
            .count() as u64;
        travel += old.vec().dist(x.motor.frame.body.pos);
        tick += 1;
        if tick <= 7200 && tick.is_multiple_of(6) {
            visual(&mut replay, &a, &x).map_err(|e| e.to_string())?;
        }
        if tick.is_multiple_of(60) || tick >= ticks || x.confirmed.is_some() {
            let body = x.motor.frame.body;
            writeln!(coverage, "{tick},{},{},{},{},{:?},{:?},{},{},{},{spawned},{landings},{captures},{acks},{requests},{hunt},{strike},{travel},{},{},{},{},{},{},{}", body.pos.x, body.pos.y, body.heading, body.vel, x.decision.action, x.decision.phase, a.brain().drives.hunger, a.brain().drives.energy, a.ecology().prey().len(), a.brain().visits.len(), stats.brakes, stats.held, stats.rejected, r.margin_stats().interventions, r.audit().min_gap.unwrap_or(f64::NAN), r.audit().min_reach.unwrap_or(f64::NAN)).map_err(|e| e.to_string())?;
        }
        if tick.is_multiple_of(3600) {
            coverage.flush().map_err(|e| e.to_string())?;
            replay.flush().map_err(|e| e.to_string())?;
            println!("progress name={name} tick={tick} captures={captures} travel_u={travel:.2}");
        }
    }
    if captures != acks
        || pending.is_some()
        || a.runtime().simulation().trajectory_hash() != b.runtime().simulation().trajectory_hash()
        || a.brain().save()? != b.brain().save()?
    {
        return Err(failure(
            tick,
            "final pairing or capture ACK mismatch".into(),
            &trace,
        ));
    }
    // For a full pilot, require real natural activity, not an idle success.
    if ticks >= 7200 && (spawned == 0 || landings == 0 || travel <= 6.0) {
        return Err(failure(
            tick,
            "insufficient natural activity".into(),
            &trace,
        ));
    }
    let a_ms = percentiles(&mut times_a);
    let b_ms = percentiles(&mut times_b);
    let r = a.runtime();
    println!("result name={name} seed={seed} ticks={tick} captures={captures} acks={acks} spawned={spawned} landings={landings} hunt_ticks={hunt} strike_ticks={strike} travel_u={travel:.6} hash={:016x} stats={:?} margin={:?} audit={:?} p50_p95_p99_max_ms_a={a_ms:?} p50_p95_p99_max_ms_b={b_ms:?}", r.simulation().trajectory_hash(), r.stats(), r.margin_stats(), r.audit());
    let mut summary =
        File::create(out.join(format!("{name}-summary.txt"))).map_err(|e| e.to_string())?;
    writeln!(summary, "name={name}\nseed={seed}\nticks={tick}\npaired=true\ncaptures={captures}\nacks={acks}\nspawned={spawned}\nlandings={landings}\nhunt_ticks={hunt}\nstrike_ticks={strike}\ntravel_u={travel}\nhash={:016x}\nprofile_a_ms={a_ms:?}\nprofile_b_ms={b_ms:?}\np99_target_8ms={}\np99_budget_60hz={}\n", r.simulation().trajectory_hash(), a_ms[2].max(b_ms[2]) <= 8.0, a_ms[2].max(b_ms[2]) <= 1000.0 / 60.0).map_err(|e| e.to_string())?;
    coverage.flush().map_err(|e| e.to_string())?;
    replay.flush().map_err(|e| e.to_string())?;
    Ok(captures)
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 {
        return Err("usage: h1_continuous_soak OUT SECONDS SEED".into());
    }
    let out = Path::new(&args[1]);
    let seconds: u64 = args[2].parse().map_err(|_| "invalid seconds")?;
    let seed: u64 = args[3].parse().map_err(|_| "invalid seed")?;
    if !(1..=3600).contains(&seconds) {
        return Err("seconds must be 1..=3600".into());
    }
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut captures = 0;
    let mut failures = Vec::new();
    for name in ["generic", "bold", "shy"] {
        match run(&root, out, name, seconds * 60, seed) {
            Ok(n) => captures += n,
            Err(e) => {
                eprintln!("{e}");
                failures.push(e);
            }
        }
    }
    println!("natural_captures={captures}");
    if !failures.is_empty() {
        return Err(failures.join("\n"));
    }
    Ok(())
}
