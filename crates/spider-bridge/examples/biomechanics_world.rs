//! Run spatial diagnostics on the exact canonical scenario and fuzz runners.
use spider_bridge::{
    biomechanics::{load_shadow_candidate, AnatomyOverrides},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{biomechanics::Frame3D, vec3::Vec3, FrameReport, Vec2};
use spider_runtime::{
    scenario::{fuzz_with_pace, run_scenario_observed},
    Pace,
};
use spider_world::{load_scenario, mirror::mirror_scenario, ScenarioFile};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

const DT: f64 = 1.0 / 60.0;
const SEEDS: [u64; 3] = [1, 1592598566, 464367618];

type Writer = BufWriter<fs::File>;
fn writer(path: &Path) -> Result<Writer, String> {
    fs::File::create(path)
        .map(BufWriter::new)
        .map_err(|e| format!("{}: {e}", path.display()))
}
fn point(out: &mut impl Write, p: Vec3) -> std::io::Result<()> {
    write!(out, "[{:.9},{:.9},{:.9}]", p.x, p.y, p.z)
}
// Compact, numeric-only JSONL; null geometry is preserved, never fabricated.
fn pose_line(out: &mut impl Write, pose: &Frame3D) -> std::io::Result<()> {
    write!(out, "{{\"tick\":{},\"body\":", pose.tick)?;
    point(out, pose.body.origin)?;
    write!(
        out,
        ",\"angles\":[{:.9},{:.9},{:.9},{:.9},{:.9}],\"issues\":{},\"legs\":[",
        pose.body.yaw,
        pose.body.pitch,
        pose.body.roll,
        pose.body.abdomen_pitch,
        pose.body.abdomen_yaw,
        pose.issues.len()
    )?;
    for (i, leg) in pose.legs.iter().enumerate() {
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

struct Observer {
    a: spider_core::biomechanics::Shadow3D,
    b: spider_core::biomechanics::Shadow3D,
    limits: AuditLimits,
    audit: Audit,
    log: Writer,
    poses: Option<Writer>,
    transport_ticks: u64,
    max_body_speed: f64,
}
impl Observer {
    fn new(
        species: &CanonicalSpecies,
        overrides: AnatomyOverrides,
        limits: AuditLimits,
        out: &Path,
        record: bool,
    ) -> Result<Self, String> {
        fs::create_dir_all(out).map_err(|e| e.to_string())?;
        let a =
            load_shadow_candidate(species, Path::new("species/anatomy/generic.ron"), overrides)?;
        let b = a.clone();
        Ok(Self {
            a,
            b,
            limits,
            audit: Audit::default(),
            log: writer(&out.join("issues.log"))?,
            poses: if record {
                Some(writer(&out.join("poses.jsonl"))?)
            } else {
                None
            },
            transport_ticks: 0,
            max_body_speed: 0.0,
        })
    }
    fn tick(&mut self, frame: &FrameReport, delta: Vec2) -> Result<(), String> {
        let pose = self.a.observe(frame, DT, delta)?;
        if pose != self.b.observe(frame, DT, delta)? {
            return Err(format!("paired shadow divergence at {}", frame.tick));
        }
        if delta.len() > 1e-9 {
            self.transport_ticks += 1;
        }
        self.max_body_speed = self.max_body_speed.max(frame.body.vel.abs());
        self.audit.observe(&pose, self.limits, DT, &mut self.log)?;
        if let Some(w) = &mut self.poses {
            pose_line(w, &pose).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn finish(&mut self, out: &Path) -> Result<(), String> {
        self.log.flush().map_err(|e| e.to_string())?;
        if let Some(w) = &mut self.poses {
            w.flush().map_err(|e| e.to_string())?;
        }
        self.audit.write_joints(writer(&out.join("joints.csv"))?)
    }
}
struct RunContext<'a> {
    species: &'a CanonicalSpecies,
    overrides: AnatomyOverrides,
    limits: AuditLimits,
    out: &'a Path,
    record: &'a str,
}
struct Coverage {
    cases: u64,
    failed: u64,
    transport: u64,
    roll: f64,
    speed: f64,
}
impl Coverage {
    fn add(&mut self, obs: &Observer, pass: bool) {
        self.cases += 1;
        if !pass {
            self.failed += 1;
        }
        self.transport += obs.transport_ticks;
        self.roll = self.roll.max(obs.audit.max_roll);
        self.speed = self.speed.max(obs.max_body_speed);
    }
}
fn row(
    csv: &mut Writer,
    id: &str,
    result: &Result<u64, String>,
    obs: &Observer,
    out: &Path,
    coverage: &mut Coverage,
) -> Result<(), String> {
    let pass = result.is_ok() && obs.audit.passed();
    let hash = result
        .as_ref()
        .map_or_else(|_| String::new(), |h| format!("{h:016x}"));
    if let Err(e) = result {
        fs::write(out.join("runtime-error.txt"), e).map_err(|e| e.to_string())?;
    }
    writeln!(
        csv,
        "{id},{hash},{},{},{:.9},{}",
        if pass { "PASS_SAMPLED" } else { "FAIL" },
        obs.transport_ticks,
        obs.max_body_speed,
        obs.audit.csv()
    )
    .map_err(|e| e.to_string())?;
    csv.flush().map_err(|e| e.to_string())?;
    coverage.add(obs, pass);
    Ok(())
}
fn scenario_case(
    ctx: &RunContext<'_>,
    scenario: &ScenarioFile,
    id: &str,
    csv: &mut Writer,
    coverage: &mut Coverage,
) -> Result<(), String> {
    let out = ctx.out.join(id);
    let mut obs = Observer::new(
        ctx.species,
        ctx.overrides,
        ctx.limits,
        &out,
        id == ctx.record,
    )?;
    let extent = ctx.species.envelope().extent();
    let baseline = run_scenario_observed(
        scenario,
        ctx.species.loaded().clone(),
        extent,
        |_, _, _, _, _| Ok(()),
    );
    let observed = run_scenario_observed(
        scenario,
        ctx.species.loaded().clone(),
        extent,
        |f, _, _, _, d| obs.tick(f, d),
    );
    obs.finish(&out)?;
    let result = match (baseline, observed) {
        (Ok(a), Ok(b)) => {
            fs::write(out.join("runtime-report.txt"), &b.report).map_err(|e| e.to_string())?;
            if a.metrics != b.metrics {
                Err("baseline/observed runtime metrics differ".into())
            } else if !b.metrics.violations.is_empty() {
                Err(format!("planar violations: {:?}", b.metrics.violations))
            } else if obs.audit.frames != b.metrics.ticks {
                Err(format!(
                    "observed {} frames but runner reports {}",
                    obs.audit.frames, b.metrics.ticks
                ))
            } else {
                Ok(b.metrics.hash)
            }
        }
        (a, b) => Err(format!(
            "baseline error: {:?}; observed error: {:?}",
            a.err(),
            b.err()
        )),
    };
    row(csv, id, &result, &obs, &out, coverage)
}
fn fuzz_case(
    ctx: &RunContext<'_>,
    seed: u64,
    ticks: usize,
    pace: Pace,
    csv: &mut Writer,
    coverage: &mut Coverage,
) -> Result<(), String> {
    let id = format!("fuzz-{pace:?}-{seed}");
    let out = ctx.out.join(&id);
    let mut obs = Observer::new(
        ctx.species,
        ctx.overrides,
        ctx.limits,
        &out,
        id == ctx.record,
    )?;
    let extent = ctx.species.envelope().extent();
    let baseline = fuzz_with_pace(
        seed,
        ticks,
        ctx.species.loaded(),
        extent,
        Some(pace),
        |_, _, _| Ok(()),
    );
    // The existing fuzz runner uses a fixed world and empty WorldInput.
    let observed = fuzz_with_pace(
        seed,
        ticks,
        ctx.species.loaded(),
        extent,
        Some(pace),
        |_, f, _| obs.tick(f, Vec2::ZERO),
    );
    obs.finish(&out)?;
    let result = match (baseline, observed) {
        (Ok(a), Ok(b)) if a == b && obs.audit.frames == ticks as u64 => Ok(b),
        (Ok(a), Ok(b)) => Err(format!(
            "hash/count mismatch {a:016x} {b:016x} {}",
            obs.audit.frames
        )),
        (a, b) => Err(format!(
            "baseline error: {:?}; observed error: {:?}",
            a.err(),
            b.err()
        )),
    };
    row(csv, &id, &result, &obs, &out, coverage)
}
fn optional_arg(args: &mut impl Iterator<Item = String>) -> Result<Option<f64>, String> {
    args.next()
        .map(|s| s.parse::<f64>().map_err(|e| e.to_string()))
        .transpose()
}
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args
        .next()
        .unwrap_or_else(|| "artifacts/stage22-world".into());
    let ticks = args
        .next()
        .map_or(Ok(10000), |v| v.parse::<usize>())
        .map_err(|e| e.to_string())?;
    let record = args.next().unwrap_or_else(|| "rail_corner_smooth".into());
    let overrides = AnatomyOverrides {
        length_factor: optional_arg(&mut args)?,
        height: optional_arg(&mut args)?,
        proximal_bend: optional_arg(&mut args)?,
        distal_bend: optional_arg(&mut args)?,
    };
    if ticks == 0 || args.next().is_some() {
        return Err("usage: biomechanics_world [out] [fuzz_ticks] [record_id] [length_factor] [height] [proximal_bend] [distal_bend]".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("world.csv").exists() {
        return Err("choose a new output directory".into());
    }
    let species = CanonicalSpecies::load(Path::new("species/generic.ron"))?;
    let limits = AuditLimits::load(Path::new("species/biomechanics/generic.ron"))?;
    let ctx = RunContext {
        species: &species,
        overrides,
        limits,
        out,
        record: &record,
    };
    let mut csv = writer(&out.join("world.csv"))?;
    writeln!(
        csv,
        "case,planar_hash,status,transport_ticks,max_body_speed,{}",
        Audit::HEADER
    )
    .map_err(|e| e.to_string())?;
    let mut coverage = Coverage {
        cases: 0,
        failed: 0,
        transport: 0,
        roll: 0.0,
        speed: 0.0,
    };
    let mut paths: Vec<PathBuf> = fs::read_dir("scenarios/world")
        .map_err(|e| e.to_string())?
        .map(|e| e.map(|v| v.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    paths.sort();
    for p in paths {
        if p.extension().and_then(|s| s.to_str()) != Some("ron") {
            continue;
        }
        let id = p
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid scenario filename")?;
        // This fixture intentionally rejects invalid z ordering before tick 0.
        if id == "z_tie_rejected" {
            continue;
        }
        let scenario = load_scenario(&p)?;
        scenario_case(&ctx, &scenario, id, &mut csv, &mut coverage)?;
        if scenario.run_mirror {
            let mirror = mirror_scenario(
                &scenario,
                spider_bridge::canonical_reach().max(species.envelope().extent()),
            )?;
            scenario_case(
                &ctx,
                &mirror,
                &format!("{id}_mirror"),
                &mut csv,
                &mut coverage,
            )?;
        }
    }
    for seed in SEEDS {
        for pace in [Pace::Walk, Pace::Run] {
            fuzz_case(&ctx, seed, ticks, pace, &mut csv, &mut coverage)?;
        }
    }
    let coverage_ok = coverage.transport > 0
        && coverage.roll > 1e-6
        && coverage.speed >= 199.0
        && out.join(&record).join("poses.jsonl").is_file();
    let status = if coverage.failed == 0 && coverage_ok && ticks >= 10000 {
        "PASS_SAMPLED_SHADOW"
    } else if coverage.failed == 0 && coverage_ok {
        "DIAGNOSTIC_SHORT"
    } else {
        "FAIL_SHADOW_OR_COVERAGE"
    };
    let summary=format!("status={status}\ncases={}\nfailed={}\nfuzz_ticks_per_case={ticks}\ntransport_ticks={}\nmax_roll_deg={:.9}\nmax_body_speed={:.9}\nrecord={record}\noverrides={overrides:?}\nnegative_fixture=excluded\n",coverage.cases,coverage.failed,coverage.transport,coverage.roll,coverage.speed);
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    if coverage.failed > 0 || !coverage_ok {
        return Err("spatial sampled gate or coverage failed; see outputs".into());
    }
    Ok(())
}
