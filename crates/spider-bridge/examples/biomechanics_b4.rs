//! B4: paired comparison of compact anatomical roots, not a promotion gate.
use spider_bridge::{
    compact::{load_candidate, CompactCandidate, CANDIDATES},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{Frame3D, Shadow3D},
    vec3::Vec3,
    Body, BodyLimits, FrameReport, Simulation, Vec2,
};
use spider_runtime::{
    scenario::{fuzz_with_pace, run_scenario_observed},
    Pace,
};
use spider_world::{
    load_scenario,
    mirror::mirror_scenario,
    motor::{MotorController, MotorIntent},
};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

const DT: f64 = 1.0 / 60.0;
const SEEDS: [u64; 3] = [1, 1592598566, 464367618];
const PROFILES: [(&str, Option<CompactCandidate>); 4] = [
    ("bounded110", None),
    (CANDIDATES[0].id, Some(CANDIDATES[0])),
    (CANDIDATES[1].id, Some(CANDIDATES[1])),
    (CANDIDATES[2].id, Some(CANDIDATES[2])),
];
type Writer = BufWriter<fs::File>;

fn writer(path: &Path) -> Result<Writer, String> {
    fs::File::create(path)
        .map(BufWriter::new)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn point(out: &mut impl Write, p: Vec3) -> std::io::Result<()> {
    write!(out, "[{:.9},{:.9},{:.9}]", p.x, p.y, p.z)
}

// Same numeric schema as the B2 replay. Null is an invalid pose, not a clamp.
fn pose_line(out: &mut impl Write, frame: &Frame3D) -> std::io::Result<()> {
    write!(out, "{{\"tick\":{},\"body\":", frame.tick)?;
    point(out, frame.body.origin)?;
    let b = frame.body;
    write!(
        out,
        ",\"angles\":[{:.9},{:.9},{:.9},{:.9},{:.9}],\"issues\":{},\"legs\":[",
        b.yaw,
        b.pitch,
        b.roll,
        b.abdomen_pitch,
        b.abdomen_yaw,
        frame.issues.len()
    )?;
    for (i, leg) in frame.legs.iter().enumerate() {
        if i > 0 {
            write!(out, ",")?;
        }
        write!(out, "{{\"stance\":{},\"target\":", leg.stance)?;
        point(out, leg.target)?;
        write!(out, ",\"radii\":[")?;
        for (j, r) in leg.anatomy.radii.iter().enumerate() {
            if j > 0 {
                write!(out, ",")?;
            }
            write!(out, "{r:.9}")?;
        }
        write!(out, "],\"joints\":")?;
        if let Ok(g) = leg.geometry {
            write!(out, "[")?;
            for (j, p) in g.joints.into_iter().enumerate() {
                if j > 0 {
                    write!(out, ",")?;
                }
                point(out, p)?;
            }
            write!(out, "]")?;
        } else {
            write!(out, "null")?;
        }
        write!(out, "}}")?;
    }
    writeln!(out, "]}}")
}

struct Trial {
    id: &'static str,
    shadow: Shadow3D,
    repeat: Option<Shadow3D>,
    audit: Audit,
    issues: Writer,
    poses: Option<Writer>,
    path: PathBuf,
    // Changes relative to the B3 reference at the same tick.
    different_frames: u64,
    root_issues: u64,
    candidate: Option<CompactCandidate>,
}

impl Trial {
    fn new(
        species: &CanonicalSpecies,
        limits: AuditLimits,
        profile: (&'static str, Option<CompactCandidate>),
        case: &Path,
        record: bool,
    ) -> Result<Self, String> {
        let (id, candidate) = profile;
        let path = case.join(id);
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        let shadow = load_candidate(
            species,
            Path::new("species/anatomy/generic.ron"),
            limits,
            candidate,
        )?;
        let repeat = Some(shadow.clone());
        Ok(Self {
            id,
            shadow,
            repeat,
            audit: Audit::default(),
            issues: writer(&path.join("issues.log"))?,
            poses: if record {
                Some(writer(&path.join("poses.jsonl"))?)
            } else {
                None
            },
            path,
            different_frames: 0,
            root_issues: 0,
            candidate,
        })
    }

    fn tick(
        &mut self,
        frame: &FrameReport,
        delta: Vec2,
        limits: AuditLimits,
    ) -> Result<Frame3D, String> {
        let pose = self.shadow.observe(frame, DT, delta)?;
        if let Some(repeat) = &mut self.repeat {
            if repeat.observe(frame, DT, delta)? != pose {
                return Err(format!("{} diverged at tick {}", self.id, frame.tick));
            }
        }
        self.audit.observe(&pose, limits, DT, &mut self.issues)?;
        if let Some(c) = self.candidate {
            let roots = spider_core::biomechanics::compact_generic(c.outer, c.inner);
            for leg in &pose.legs {
                let root = roots
                    .iter()
                    .find(|r| r.name == leg.name)
                    .ok_or("missing root")?;
                if let Ok(g) = leg.geometry {
                    if g.joints[0].dist(pose.body.transform(root.local)) > 1e-7
                        || g.joints[7].dist(leg.target) > 1e-7
                        || g.joints
                            .windows(2)
                            .zip(leg.anatomy.lengths)
                            .any(|(p, l)| (p[0].dist(p[1]) - l).abs() > 1e-7 * l.max(1.0))
                    {
                        self.root_issues += 1;
                        writeln!(self.issues, "{} root/rigid/contact {}", pose.tick, leg.name)
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        if let Some(out) = &mut self.poses {
            pose_line(out, &pose).map_err(|e| e.to_string())?;
        }
        Ok(pose)
    }

    fn finish(&mut self) -> Result<(), String> {
        self.issues.flush().map_err(|e| e.to_string())?;
        if let Some(out) = &mut self.poses {
            out.flush().map_err(|e| e.to_string())?;
        }
        self.audit
            .write_joints(writer(&self.path.join("joints.csv"))?)
    }
}

struct Ensemble {
    trials: Vec<Trial>,
    limits: AuditLimits,
    transport_ticks: u64,
    max_speed: f64,
}

impl Ensemble {
    fn tick(&mut self, frame: &FrameReport, delta: Vec2) -> Result<(), String> {
        if delta.len() > 1e-9 {
            self.transport_ticks += 1;
        }
        self.max_speed = self.max_speed.max(frame.body.vel.abs());
        let poses = self
            .trials
            .iter_mut()
            .map(|t| t.tick(frame, delta, self.limits))
            .collect::<Result<Vec<_>, _>>()?;
        let first = &poses[0];
        // All profiles must retain the identical contacts/body state. Only
        // anatomical roots, lengths and solutions are allowed to differ.
        for pose in &poses[1..] {
            if pose.tick != first.tick
                || pose.body != first.body
                || pose.legs.len() != first.legs.len()
                || pose
                    .legs
                    .iter()
                    .zip(&first.legs)
                    .any(|(a, b)| a.name != b.name || a.target != b.target || a.stance != b.stance)
            {
                return Err(format!("contact/body mismatch at {}", frame.tick));
            }
        }
        for (candidate, pose) in poses.iter().enumerate().skip(1) {
            if pose != first {
                self.trials[candidate].different_frames += 1;
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Totals {
    cases: u64,
    pass: [u64; 4],
    frames: [u64; 4],
    transport: u64,
    roll: f64,
    speed: f64,
    planar_fail: u64,
}

struct Context<'a> {
    species: &'a CanonicalSpecies,
    limits: AuditLimits,
    out: &'a Path,
    record: &'a str,
}

fn case(
    ctx: &Context<'_>,
    id: &str,
    csv: &mut Writer,
    totals: &mut Totals,
    run: impl FnOnce(&mut Ensemble) -> Result<u64, String>,
) -> Result<(), String> {
    let path = ctx.out.join(id);
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    let mut e = Ensemble {
        trials: PROFILES
            .into_iter()
            .map(|p| Trial::new(ctx.species, ctx.limits, p, &path, id == ctx.record))
            .collect::<Result<Vec<_>, _>>()?,
        limits: ctx.limits,
        transport_ticks: 0,
        max_speed: 0.0,
    };
    let result = run(&mut e);
    let hash = result
        .as_ref()
        .map_or_else(|_| String::new(), |h| format!("{h:016x}"));
    if let Err(error) = &result {
        fs::write(path.join("runtime-error.txt"), error).map_err(|e| e.to_string())?;
        totals.planar_fail += 1;
    }
    totals.cases += 1;
    totals.transport += e.transport_ticks;
    totals.speed = totals.speed.max(e.max_speed);
    for (i, t) in e.trials.iter_mut().enumerate() {
        t.finish()?;
        let pass = result.is_ok() && t.audit.passed() && t.root_issues == 0;
        if pass {
            totals.pass[i] += 1;
        }
        totals.frames[i] += t.audit.frames;
        totals.roll = totals.roll.max(t.audit.max_roll);
        writeln!(
            csv,
            "{id},{},{hash},{pass},{},{},{:.9},{},{}",
            t.id,
            t.different_frames,
            e.transport_ticks,
            e.max_speed,
            t.root_issues,
            t.audit.csv()
        )
        .map_err(|e| e.to_string())?;
    }
    csv.flush().map_err(|e| e.to_string())?;
    Ok(())
}

// Direct motor replay is deliberately separate from the navigation runner.
// Both directions start from rest and share the same speed/yaw script.
fn curve_replay(
    species: &CanonicalSpecies,
    sign: f64,
    mut observe: impl FnMut(&FrameReport) -> Result<(), String>,
) -> Result<u64, String> {
    let loaded = species.loaded();
    let mut sim = Simulation::new(
        Body::new(Vec2::ZERO, 0.0),
        BodyLimits {
            max_accel: loaded.nav.max_accel,
            max_decel: loaded.nav.max_decel,
            max_omega: loaded.nav.max_omega,
        },
        loaded.gait.clone(),
        DT,
    )?;
    let mut motor = MotorController::new(loaded.nav.motor.clone().ok_or("motor required")?, &sim)?;
    observe(&sim.initial_frame()?)?;
    for (ticks, v, omega) in [
        (120, 45.0, 0.0),
        (240, 45.0, 0.04 * sign),
        (240, 200.0, 0.0),
        (600, 200.0, 0.04 * sign),
        (240, 200.0, -0.04 * sign),
        (240, 0.0, 0.0),
    ] {
        let intent = if v > 0.0 {
            MotorIntent::Walk { v, omega }
        } else {
            MotorIntent::Stop
        };
        for _ in 0..ticks {
            let frame = motor.step(&mut sim, intent)?;
            observe(&frame)?;
            if !frame.violations.is_empty() {
                return Err(format!(
                    "curve planar violations at {}: {:?}",
                    frame.tick, frame.violations
                ));
            }
        }
    }
    Ok(sim.trajectory_hash())
}

fn scenario_cases(ctx: &Context<'_>, csv: &mut Writer, totals: &mut Totals) -> Result<(), String> {
    let mut paths = fs::read_dir("scenarios/world")
        .map_err(|e| e.to_string())?
        .map(|e| e.map(|v| v.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    paths.sort();
    for path in paths {
        if path.extension().and_then(|s| s.to_str()) != Some("ron") {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid scenario name")?;
        if id == "z_tie_rejected" {
            continue;
        }
        let original = load_scenario(&path)?;
        let mut scenarios = vec![(id.to_owned(), original.clone())];
        if original.run_mirror {
            scenarios.push((
                format!("{id}_mirror"),
                mirror_scenario(
                    &original,
                    spider_bridge::canonical_reach().max(ctx.species.envelope().extent()),
                )?,
            ));
        }
        for (name, s) in scenarios {
            case(ctx, &name, csv, totals, |e| {
                let extent = ctx.species.envelope().extent();
                let baseline = run_scenario_observed(
                    &s,
                    ctx.species.loaded().clone(),
                    extent,
                    |_, _, _, _, _| Ok(()),
                );
                let observed = run_scenario_observed(
                    &s,
                    ctx.species.loaded().clone(),
                    extent,
                    |f, _, _, _, d| e.tick(f, d),
                );
                let (baseline, observed) = match (baseline, observed) {
                    (Ok(a), Ok(b)) => (a, b),
                    (a, b) => {
                        return Err(format!(
                            "scenario baseline: {:?}; observed: {:?}",
                            a.err(),
                            b.err()
                        ))
                    }
                };
                fs::write(
                    ctx.out.join(&name).join("runtime-report.txt"),
                    &observed.report,
                )
                .map_err(|e| e.to_string())?;
                if baseline.metrics != observed.metrics
                    || !observed.metrics.violations.is_empty()
                    || e.trials
                        .iter()
                        .any(|t| t.audit.frames != observed.metrics.ticks)
                {
                    return Err("planar metrics, violations or frame count mismatch".into());
                }
                Ok(observed.metrics.hash)
            })?;
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args.next().unwrap_or_else(|| "artifacts/stage22-b4".into());
    let ticks = args
        .next()
        .map_or(Ok(10000_usize), |v| v.parse())
        .map_err(|e| e.to_string())?;
    let record = args.next().unwrap_or_else(|| "curve-cw".into());
    if ticks == 0 || args.next().is_some() {
        return Err("usage: biomechanics_b4 [out] [fuzz_ticks] [record_id]".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("comparison.csv").exists() {
        return Err("choose a fresh output directory".into());
    }
    let species = CanonicalSpecies::load(Path::new("species/generic.ron"))?;
    let limits = AuditLimits::load(Path::new("species/biomechanics/generic.ron"))?;
    let ctx = Context {
        species: &species,
        limits,
        out,
        record: &record,
    };
    let mut csv = writer(&out.join("comparison.csv"))?;
    writeln!(csv, "case,profile,planar_hash,case_pass,different_frames,transport_ticks,max_body_speed,root_issues,{}", Audit::HEADER).map_err(|e| e.to_string())?;
    let mut totals = Totals::default();
    // Run short curves first so failure/replay evidence exists even on a slow machine.
    for (id, sign) in [("curve-cw", 1.0), ("curve-ccw", -1.0)] {
        case(&ctx, id, &mut csv, &mut totals, |e| {
            let baseline = curve_replay(&species, sign, |_| Ok(()));
            let observed = curve_replay(&species, sign, |f| e.tick(f, Vec2::ZERO));
            let (baseline, observed) = match (baseline, observed) {
                (Ok(a), Ok(b)) => (a, b),
                (a, b) => {
                    return Err(format!(
                        "curve baseline: {:?}; observed: {:?}",
                        a.err(),
                        b.err()
                    ))
                }
            };
            if baseline != observed || e.trials.iter().any(|t| t.audit.frames != 1681) {
                return Err("curve replay hash/count mismatch".into());
            }
            Ok(observed)
        })?;
    }
    scenario_cases(&ctx, &mut csv, &mut totals)?;
    for seed in SEEDS {
        for pace in [Pace::Walk, Pace::Run] {
            case(
                &ctx,
                &format!("fuzz-{pace:?}-{seed}"),
                &mut csv,
                &mut totals,
                |e| {
                    let extent = species.envelope().extent();
                    let baseline = fuzz_with_pace(
                        seed,
                        ticks,
                        species.loaded(),
                        extent,
                        Some(pace),
                        |_, _, _| Ok(()),
                    );
                    let observed = fuzz_with_pace(
                        seed,
                        ticks,
                        species.loaded(),
                        extent,
                        Some(pace),
                        |_, f, _| e.tick(f, Vec2::ZERO),
                    );
                    let (baseline, observed) = match (baseline, observed) {
                        (Ok(a), Ok(b)) => (a, b),
                        (a, b) => {
                            return Err(format!(
                                "fuzz baseline: {:?}; observed: {:?}",
                                a.err(),
                                b.err()
                            ))
                        }
                    };
                    if baseline != observed
                        || e.trials.iter().any(|t| t.audit.frames != ticks as u64)
                    {
                        return Err("fuzz hash/count mismatch".into());
                    }
                    Ok(observed)
                },
            )?;
        }
    }
    let coverage = totals.cases == 26
        && totals.planar_fail == 0
        && totals.transport > 0
        && totals.roll > 0.15
        && totals.speed >= 199.0
        && PROFILES
            .iter()
            .all(|(id, _)| out.join(&record).join(id).join("poses.jsonl").is_file());
    let full = coverage && ticks >= 10000 && totals.pass[0] == totals.cases;
    let selected = if full {
        PROFILES
            .iter()
            .enumerate()
            .skip(1)
            .find(|(i, _)| totals.pass[*i] == totals.cases)
            .map_or("none", |(_, (id, _))| *id)
    } else {
        "none"
    };
    let mut summary = format!("status={}\ncases={}\nplanar_or_structural_failures={}\nfuzz_ticks={}\ntransport_ticks={}\nmax_roll_deg={:.9}\nmax_body_speed={:.9}\nrecord={}\ncoverage={}\nselected_for_review={}\n", if selected != "none" { "PASS_COMPACT_SAMPLED_PENDING_REVIEW" } else if coverage && ticks < 10000 { "DIAGNOSTIC_SHORT" } else { "REVIEW_REQUIRED" }, totals.cases, totals.planar_fail, ticks, totals.transport, totals.roll, totals.speed, record, coverage, selected);
    for (i, (id, _)) in PROFILES.iter().enumerate() {
        summary.push_str(&format!(
            "{id}_pass={}/{}\n{id}_frames={}\n",
            totals.pass[i], totals.cases, totals.frames[i]
        ));
    }
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    if selected == "none" && !(coverage && ticks < 10000 && totals.pass[0] == totals.cases) {
        return Err("B4 requires review; see per-case evidence".into());
    }
    Ok(())
}
