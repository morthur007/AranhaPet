//! B5: active guard in the original scenario and fuzz runners, paired with legacy.
use spider_bridge::{
    spatial_audit::{Audit, AuditLimits},
    spatial_runtime::SpatialRuntime,
    CanonicalSpecies,
};
use spider_runtime::{
    scenario::{fuzz_with_driver, fuzz_with_pace, run_scenario_observed, run_scenario_with_driver},
    Pace,
};
use spider_world::{load_scenario, mirror::mirror_scenario};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Default)]
struct Totals {
    cases: u64,
    passed: u64,
    frames: u64,
    transport: u64,
    max_speed: f64,
    max_roll: f64,
    brakes: u64,
    holds: u64,
    rejected: u64,
}

fn case(
    id: &str,
    species: &CanonicalSpecies,
    limits: AuditLimits,
    out: &Path,
    totals: &mut Totals,
    csv: &mut impl Write,
    run: impl FnOnce(&mut SpatialRuntime) -> Result<u64, String>,
) -> Result<(), String> {
    let mut active =
        SpatialRuntime::new(species, Path::new("species/anatomy/generic.ron"), limits)?;
    let started = std::time::Instant::now();
    let result = run(&mut active);
    let elapsed = started.elapsed().as_secs_f64();
    let gaps = active.body_clearance();
    let policy = active.policy();
    let audit = active.audit();
    let pass = result.is_ok()
        && audit.passed()
        && policy.accepted == audit.frames
        && policy.brakes == 0
        && policy.holds == 0
        && policy.rejected == 0
        && gaps.is_some_and(|g| g.min_leg_gap > 0.0 && g.min_floor_gap >= -1e-8);
    let hash = result
        .as_ref()
        .map_or_else(|_| String::new(), |h| format!("{h:016x}"));
    if let Err(error) = &result {
        fs::write(out.join(format!("{id}-error.txt")), error).map_err(|e| e.to_string())?;
    }
    totals.cases += 1;
    totals.passed += u64::from(pass);
    totals.frames += audit.frames;
    totals.transport += active.transport_ticks();
    totals.max_speed = totals.max_speed.max(active.max_body_speed());
    totals.max_roll = totals.max_roll.max(audit.max_roll);
    totals.brakes += policy.brakes;
    totals.holds += policy.holds;
    totals.rejected += policy.rejected;
    writeln!(
        csv,
        "{id},{hash},{pass},{},{},{},{},{},{:.9},{},{},{elapsed:.6},{}",
        policy.accepted,
        policy.brakes,
        policy.holds,
        policy.rejected,
        active.transport_ticks(),
        active.max_body_speed(),
        gaps.map_or_else(String::new, |g| format!("{:.9}", g.min_leg_gap)),
        gaps.map_or_else(String::new, |g| format!("{:.9}", g.min_floor_gap)),
        audit.csv()
    )
    .map_err(|e| e.to_string())?;
    csv.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let output = args.next().unwrap_or_else(|| "artifacts/stage22-b5".into());
    let ticks = args
        .next()
        .map_or(Ok(10000_usize), |v| v.parse())
        .map_err(|e| e.to_string())?;
    if ticks == 0 || args.next().is_some() {
        return Err("usage: biomechanics_b5 [out] [fuzz_ticks]".into());
    }
    let out = Path::new(&output);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("active.csv").exists() {
        return Err("choose a fresh output directory".into());
    }
    let species = CanonicalSpecies::load(Path::new("species/generic.ron"))?;
    let limits = AuditLimits::load(Path::new("species/biomechanics/generic.ron"))?;
    let extent = species.envelope().extent();
    let mut totals = Totals::default();
    let mut csv =
        BufWriter::new(fs::File::create(out.join("active.csv")).map_err(|e| e.to_string())?);
    writeln!(csv, "case,planar_hash,case_pass,requested,brakes,holds,rejected,transport_ticks,max_body_speed,min_body_gap,min_body_floor_gap,paired_elapsed_s,{}", Audit::HEADER).map_err(|e| e.to_string())?;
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
                mirror_scenario(&original, spider_bridge::canonical_reach().max(extent))?,
            ));
        }
        for (id, scenario) in scenarios {
            case(&id, &species, limits, out, &mut totals, &mut csv, |guard| {
                let baseline = run_scenario_observed(
                    &scenario,
                    species.loaded().clone(),
                    extent,
                    |_, _, _, _, _| Ok(()),
                )?;
                let observed = run_scenario_with_driver(
                    &scenario,
                    species.loaded().clone(),
                    extent,
                    None,
                    |_, _, _, _, _| Ok(()),
                    |runtime, ctx| guard.tick(runtime, ctx).map(|(f, _)| f),
                )?;
                if baseline.metrics != observed.metrics
                    || !observed.metrics.violations.is_empty()
                    || guard.audit().frames != observed.metrics.ticks
                {
                    return Err(
                        "active/legacy scenario metrics, hash, or frame count differ".into(),
                    );
                }
                Ok(observed.metrics.hash)
            })?;
        }
    }
    for seed in [1, 1592598566, 464367618] {
        for pace in [Pace::Walk, Pace::Run] {
            case(
                &format!("fuzz-{pace:?}-{seed}"),
                &species,
                limits,
                out,
                &mut totals,
                &mut csv,
                |guard| {
                    let baseline = fuzz_with_pace(
                        seed,
                        ticks,
                        species.loaded(),
                        extent,
                        Some(pace),
                        |_, _, _| Ok(()),
                    )?;
                    let active = fuzz_with_driver(
                        seed,
                        ticks,
                        species.loaded(),
                        extent,
                        Some(pace),
                        |_, _, _| Ok(()),
                        |runtime, ctx| guard.tick(runtime, ctx).map(|(f, _)| f),
                    )?;
                    if baseline != active || guard.audit().frames != ticks as u64 {
                        return Err("active/legacy fuzz hash or frame count differ".into());
                    }
                    Ok(active)
                },
            )?;
        }
    }
    let coverage = totals.cases == 24
        && totals.transport > 0
        && totals.max_speed >= 199.0
        && totals.max_roll > 0.0;
    let pass = coverage && totals.passed == totals.cases;
    let status = if pass && ticks >= 10000 {
        "PASS_ACTIVE_SAMPLED_PENDING_REVIEW"
    } else if pass {
        "DIAGNOSTIC_SHORT"
    } else {
        "REVIEW_REQUIRED"
    };
    let summary = format!("status={status}\nprofile=compact145-110\ncases={}\npassed={}\nframes={}\ntransport_ticks={}\nmax_body_speed={:.9}\nmax_roll_deg={:.9}\nbrakes={}\nholds={}\nrejected={}\ncoverage={coverage}\nfuzz_ticks={ticks}\n", totals.cases, totals.passed, totals.frames, totals.transport, totals.max_speed, totals.max_roll, totals.brakes, totals.holds, totals.rejected);
    fs::write(out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    if !pass {
        return Err("B5 requires review; see active.csv and errors".into());
    }
    Ok(())
}
