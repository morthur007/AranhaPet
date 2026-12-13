//! High-rate A6 admission: the R3 Run is frozen; legacy low paces are seeds.
//! All three live endpoints share the Run clock and limits. No production
//! admission, anchor reset or unchecked switch is implied by a certificate.
use super::*;

#[path = "a7_curves.rs"]
mod a7_curves;

const R3_SOURCE: &str = "178702b63f40da702eb035f7e3856a51662b613d";

fn targets(name: &str) -> Result<(u32, f64, u32, [f64; 3], &'static str)> {
    match name {
        "phidippus_regius" => Ok((120, 4.0, 4, [0.09, 0.54, 3.4], "candidate-001500")),
        "trochosa_ruricola" => Ok((240, 10.0, 3, [0.09, 0.75, 13.8], "candidate-001356")),
        "latrodectus_occidentalis" => Ok((120, 4.0, 4, [0.06, 0.36, 5.22], "candidate-001437")),
        _ => Err("unknown A6 R3 species".into()),
    }
}

fn validate_run(base: &Probe<'_>, point: &Certified, name: &str) -> Result<()> {
    let (hz, factor, swing_ticks, speeds, candidate) = targets(name)?;
    let p = &point.preset;
    let profile = p.speed_profile.ok_or("missing frozen R3 rate profile")?;
    let speed = speeds[2] * base.rig.body_length_u;
    if CLOCK_HZ != hz
        || p.schema != 3
        || p.source_commit != R3_SOURCE
        || p.species != base.rig.scientific_name
        || p.pace != "run"
        || p.candidate != candidate
        || p.gait_trial_id != base.trial.id
        || !equal(p.speed_bl_s, speeds[2])
        || !equal(p.speed_u_s, speed)
        || !equal(p.accel_u_s2, speed / 0.2)
        || !equal(p.decel_u_s2, speed / (5.0 * DT))
        || !equal(profile.rate_factor, factor)
        || !equal(profile.swing_min_s, f64::from(swing_ticks) * DT)
        || !equal(profile.max_foot_speed_u_s, 900.0 * factor)
        || !equal(profile.max_segment_rate_deg_s, 720.0 * factor)
        || !equal(p.hard_reach_u, base.limits.min_reach)
        || !equal(p.hard_gap_u, base.limits.min_gap)
        || !equal(p.body_motion, 0.5)
        || !p.planning_reach_u.is_finite()
        || p.planning_reach_u < p.hard_reach_u
        || !p.cycle_u.is_finite()
        || p.cycle_u <= 0.0
        || !point.minimum_reach_u.is_finite()
        || !point.minimum_preview_reach_u.is_finite()
        || point.minimum_reach_u < p.hard_reach_u
        || point.minimum_preview_reach_u < p.hard_reach_u
        || !sufficient(point.metrics)
        || p.walk_ticks <= p.warmup_ticks
        || p.tuning.is_none()
    {
        return Err(format!("invalid frozen R3 Run: {name}").into());
    }
    validate_tuning(p, "run")
}

fn qualify_low(
    base: Probe<'_>,
    legacy: &Certified,
    frozen: &Certified,
    name: &str,
    directory: &Path,
) -> Result<Certified> {
    fs::create_dir_all(directory)?;
    rig_metadata(directory, base.rig)?;
    let p = &legacy.preset;
    let run = &frozen.preset;
    let profile = run.speed_profile.ok_or("missing common profile")?;
    let mut variant = variant_from_preset(base, p)?;
    // The old certificate is not portable across clocks. Use its exact
    // tuning as a seed, but re-plan and certify with the common profile.
    variant.a5_speed = Some(profile);
    variant.limits.max_segment_rate_deg_s = profile.max_segment_rate_deg_s;
    variant.accel = run.accel_u_s2;
    variant.decel = Some(run.decel_u_s2);
    let seed_path = directory.join("legacy-seed");
    if let Some(certified) = certify_logged(
        variant,
        &seed_path,
        &p.pace,
        "legacy-seed",
        p.speed_u_s,
        p.seed,
    )? {
        copy_case(&seed_path, directory, "walk")?;
        write_ron(&directory.join("certified.ron"), &certified)?;
        fs::write(directory.join("origin.txt"), "legacy tuning recertified\n")?;
        return Ok(certified);
    }
    // If the old tuning is incompatible, search ONLY this low endpoint.
    // No speed derating and no changes to the frozen Run are allowed.
    variant.a5 = None;
    variant.cadence = None;
    variant.window_policy.stroke_cap_u = None;
    let settings = Settings::load()?;
    let search_dir = directory.join("recalibration");
    let mut report = BufWriter::new(File::create(directory.join("points.tsv"))?);
    writeln!(report, "pace\trequested_bl_s\tstatus\tselected\tbaseline_score\tselected_score\tcycle_bl\tall_stance_fraction\tmean_joint_closure_bl\tmin_complete_cycles\tmin_preview_reach_u")?;
    let certified = optimize_pace(
        variant,
        &search_dir,
        name,
        &p.pace,
        p.speed_u_s,
        p.planned_stroke_u,
        settings,
        &mut report,
    )?
    .ok_or_else(|| format!("A6 {} could not be recertified at the new clock", p.pace))?;
    copy_case(&search_dir, directory, "walk")?;
    write_ron(&directory.join("certified.ron"), &certified)?;
    fs::write(directory.join("origin.txt"), "low endpoint recalibrated\n")?;
    Ok(certified)
}

fn verify_replay(frozen: &Certified, replay: &Certified) -> Result<()> {
    let a = &frozen.preset;
    let b = &replay.preset;
    let x = frozen.metrics;
    let y = replay.metrics;
    if b.schema != 3
        || a.candidate != b.candidate
        || a.walk_ticks != b.walk_ticks
        || a.warmup_ticks != b.warmup_ticks
        || !equal(a.planned_stroke_u, b.planned_stroke_u)
        || !equal(a.cycle_u, b.cycle_u)
        || !equal(x.cycle_bl, y.cycle_bl)
        || x.min_complete_cycles != y.min_complete_cycles
        || !equal(x.duty_factor, y.duty_factor)
        || !equal(frozen.minimum_reach_u, replay.minimum_reach_u)
        || !equal(
            frozen.minimum_preview_reach_u,
            replay.minimum_preview_reach_u,
        )
    {
        return Err("frozen Run recertification differs from R3 evidence".into());
    }
    Ok(())
}

fn execute(base: &Probe<'_>, out: &Path, name: &str) -> Result<()> {
    let (hz, _, _, speeds, _) = targets(name)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/gaits");
    let frozen_file = root.join("a6-r3").join(format!("{name}.ron"));
    let frozen: Certified = ron::from_str(&fs::read_to_string(&frozen_file)?)?;
    validate_run(base, &frozen, name)?;
    let p = &frozen.preset;
    let profile = p.speed_profile.ok_or("missing common profile")?;
    fs::copy(&frozen_file, out.join("a5-r3-run.ron"))?;
    fs::write(
        out.join("a6-profile.txt"),
        format!("schema=3\nhz={hz}\ndt_s={DT}\nbody_length_u={}\nrate_factor={}\nswing_min_s={}\nmax_foot_speed_u_s={}\nmax_segment_rate_deg_s={}\naccel_u_s2={}\ndecel_u_s2={}\nrun_speed_u_s={}\n", base.rig.body_length_u, profile.rate_factor, profile.swing_min_s, profile.max_foot_speed_u_s, profile.max_segment_rate_deg_s, p.accel_u_s2, p.decel_u_s2, p.speed_u_s),
    )?;
    let old: Vec<Certified> = ron::from_str(&fs::read_to_string(
        root.join("a6").join(format!("{name}.ron")),
    )?)?;
    if old.len() != 3 {
        return Err("missing legacy A6 seeds".into());
    }
    for i in 0..2 {
        validate(&old[i], base, PACES[i], speeds[i])?;
    }
    // Reproduce the exact Run before spending time on lower-speed seeds.
    let run_dir = out.join("endpoints/run");
    fs::create_dir_all(&run_dir)?;
    let _ = reconstruct(*base, &frozen)?;
    let replay = certify_logged(
        variant_from_preset(*base, p)?,
        &run_dir,
        "run",
        &p.candidate,
        p.speed_u_s,
        p.seed,
    )?
    .ok_or("frozen Run did not recertify")?;
    verify_replay(&frozen, &replay)?;
    fs::write(run_dir.join("origin.txt"), "frozen R3 Run reproduced\n")?;
    let mut library = Vec::with_capacity(3);
    for i in 0..2 {
        let pace = PACES[i];
        eprintln!("A6 R3 {name}: qualifying {pace} at {hz} Hz");
        library.push(qualify_low(
            *base,
            &old[i],
            &frozen,
            name,
            &out.join("endpoints").join(pace),
        )?);
    }
    library.push(frozen);
    let mut points = Vec::with_capacity(3);
    let mut report = BufWriter::new(File::create(out.join("a6-library.tsv"))?);
    writeln!(
        report,
        "pace\tspeed_bl_s\tcycle_u\tplanned_stroke_u\tdecel_u_s2\tcandidate\tstatus"
    )?;
    for ((point, pace), speed_bl) in library.iter().zip(PACES).zip(speeds) {
        let p = &point.preset;
        let common = &library[2].preset;
        let rates = p.speed_profile.ok_or("missing endpoint rate profile")?;
        if p.schema != 3
            || p.pace != pace
            || !equal(p.speed_bl_s, speed_bl)
            || !equal(p.speed_u_s, speed_bl * base.rig.body_length_u)
            || p.accel_u_s2.to_bits() != common.accel_u_s2.to_bits()
            || p.decel_u_s2.to_bits() != common.decel_u_s2.to_bits()
            || !equal(rates.rate_factor, profile.rate_factor)
            || rates.swing_min_s.to_bits() != profile.swing_min_s.to_bits()
            || rates.max_foot_speed_u_s.to_bits() != profile.max_foot_speed_u_s.to_bits()
            || rates.max_segment_rate_deg_s.to_bits() != profile.max_segment_rate_deg_s.to_bits()
        {
            return Err(format!("A6 common clock/profile mismatch: {pace}").into());
        }
        points.push(reconstruct(*base, point)?);
        writeln!(
            report,
            "{pace}\t{speed_bl}\t{}\t{}\t{}\t{}\tPASS",
            p.cycle_u, p.planned_stroke_u, p.decel_u_s2, p.candidate
        )?;
    }
    report.flush()?;
    let points: [A6Point<'_>; 3] = points.try_into().map_err(|_| "incomplete R3 library")?;
    write_ron(&out.join("a6-library.ron"), &library)?;
    let path = out.join("stride-calibration/a6-transitions");
    fs::create_dir_all(&path)?;
    rig_metadata(&path, base.rig)?;
    fs::write(path.join("stride-trial.txt"), "A6 R3: common clock/profile; six live directed edges, three Stop/restarts, four speculative blends per edge.\n")?;
    let result = run_a6(&points, &path);
    if path.join("a6-transitions.tsv").is_file() {
        fs::copy(
            path.join("a6-transitions.tsv"),
            out.join("stride-calibration/summary.tsv"),
        )?;
    }
    copy_case(&path, out, "walk")?;
    result
}

pub(super) fn advance(base: &Probe<'_>, out: &Path, name: &str) -> Result<bool> {
    if std::env::var_os("ARANHAPET_H4_A7_CURVES").is_some() {
        return a7_curves::advance(base, out, name);
    }
    let result = execute(base, out, name);
    let (status, reason) = match &result {
        Ok(()) => ("PASS", String::new()),
        Err(error) => ("FAIL", clean(&error.to_string())),
    };
    fs::write(
        out.join("a6-summary.txt"),
        format!("status={status}\nreason={reason}\n"),
    )?;
    let selected = out.join("stride-calibration");
    fs::create_dir_all(&selected)?;
    fs::write(
        selected.join("selected.txt"),
        if result.is_ok() {
            "a6-transitions"
        } else {
            "REVIEW_REQUIRED"
        },
    )?;
    if let Err(error) = result {
        eprintln!("A6 R3 {name}: {error}");
    }
    Ok(status == "PASS")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a6_r3_frozen_runs_decode() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/gaits/a6-r3");
        for name in SPECIES {
            let (hz, factor, swing_ticks, speeds, candidate) = targets(name)?;
            let c: Certified =
                ron::from_str(&fs::read_to_string(root.join(format!("{name}.ron")))?)?;
            let p = c.preset;
            let rate = p.speed_profile.ok_or("missing rate profile")?;
            assert_eq!(p.schema, 3);
            assert_eq!(p.candidate, candidate);
            assert_eq!(p.source_commit, R3_SOURCE);
            assert!(equal(p.speed_bl_s, speeds[2]));
            assert!(equal(rate.rate_factor, factor));
            assert!(equal(
                rate.swing_min_s,
                f64::from(swing_ticks) / f64::from(hz)
            ));
            assert!(equal(p.accel_u_s2, p.speed_u_s / 0.2));
            assert!(equal(p.decel_u_s2, p.speed_u_s * f64::from(hz) / 5.0));
            assert!(sufficient(c.metrics));
        }
        Ok(())
    }
}
