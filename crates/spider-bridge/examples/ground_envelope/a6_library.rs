//! A6: load the frozen A5 library and reconstruct every point exactly.
//! Certificates are sampled evidence, never authorization to skip a 3D check.
use super::super::a3b::{run_a6, A6Point};
use super::*;
#[path = "a6_r3.rs"]
mod r3;

const SOURCE: &str = "362659707a0cf33f04bc930ced78a7efa84a29df";
const PACES: [&str; 3] = ["creep", "walk", "run"];

fn equal(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-6
}

fn validate(p: &Certified, base: &Probe<'_>, pace: &str, speed_bl: f64) -> Result<()> {
    let s = &p.preset;
    let profile = s
        .speed_profile
        .ok_or("A6 requires the expanded rate profile")?;
    if s.schema != 2
        || s.source_commit != SOURCE
        || s.species != base.rig.scientific_name
        || s.pace != pace
        || s.gait_trial_id != base.trial.id
        || !equal(s.speed_bl_s, speed_bl)
        || !equal(s.speed_u_s, speed_bl * base.rig.body_length_u)
        || !equal(s.accel_u_s2, base.accel)
        || !equal(s.hard_reach_u, base.limits.min_reach)
        || !equal(s.hard_gap_u, base.limits.min_gap)
        || !equal(profile.rate_factor, 2.0)
        || !equal(profile.swing_min_s, 4.0 / 60.0)
        || !equal(profile.max_foot_speed_u_s, 1800.0)
        || !equal(profile.max_segment_rate_deg_s, 1440.0)
        || !equal(s.body_motion, 0.5)
        || !s.decel_u_s2.is_finite()
        || s.decel_u_s2 <= 0.0
        || !s.planning_reach_u.is_finite()
        || s.planning_reach_u < s.hard_reach_u
        || !p.minimum_reach_u.is_finite()
        || !p.minimum_preview_reach_u.is_finite()
        || p.minimum_reach_u < s.hard_reach_u
        || p.minimum_preview_reach_u < s.hard_reach_u
        || !sufficient(p.metrics)
        || s.walk_ticks <= s.warmup_ticks
        || !s.cycle_u.is_finite()
        || s.cycle_u <= 0.0
    {
        return Err(format!("invalid or incompatible A5 certificate: {pace}").into());
    }
    validate_tuning(s, pace)
}

fn validate_tuning(s: &Preset, pace: &str) -> Result<()> {
    if let Some(tune) = s.tuning {
        if !tune.stroke_cap_u.is_finite()
            || tune.stroke_cap_u <= 0.0
            || !tune.cycle_scale.is_finite()
            || tune.cycle_scale <= 0.0
            || tune
                .home_x_bl
                .iter()
                .chain(&tune.home_out_bl)
                .any(|v| !v.is_finite() || v.abs() > 0.07 + EPS)
            || tune.curve_ratio.iter().any(|v| !(-0.25..=0.25).contains(v))
            || tune.height_scale.iter().any(|v| !(0.5..=1.0).contains(v))
            || tune
                .duration_scale
                .iter()
                .any(|v| !(0.75..=1.25).contains(v))
            || s.requested_stroke_cap_u
                .is_none_or(|cap| !equal(cap, tune.stroke_cap_u))
        {
            return Err(format!("invalid A5 tuning: {pace}").into());
        }
    }
    Ok(())
}

fn variant_from_preset<'a>(base: Probe<'a>, p: &Preset) -> Result<Probe<'a>> {
    let profile = p.speed_profile.ok_or("missing rate profile")?;
    let stride_id = match p.stride_id.as_str() {
        "inward-wave" => "inward-wave",
        "wide-envelope-tested" => "wide-envelope-tested",
        _ => return Err("unrecognized A5 stride id".into()),
    };
    let mut variant = Probe {
        accel: p.accel_u_s2,
        decel: Some(p.decel_u_s2),
        body_motion: p.body_motion,
        trial: GaitTrial {
            threshold_a: p.threshold_a,
            threshold_b: p.threshold_b,
            first_b: p.first_b,
            forecast: true,
            ..base.trial
        },
        stride: StrideTrial {
            id: stride_id,
            lookahead: p.lookahead,
            extra_threshold: p.extra_threshold,
            curve_ratio: p.curve_ratio,
            swing_max: Some(p.swing_max_s),
            phase_ticks: p.phase_ticks,
        },
        window_policy: walk_windows::Policy {
            stroke_cap_u: p.requested_stroke_cap_u,
            steady_touchdown: p.steady_touchdown,
        },
        cadence: Some(CadencePolicy {
            swing_k: p.swing_k,
            phase_start: p.phase_start,
            planning_reach: Some(p.planning_reach_u),
        }),
        a5: p.tuning,
        a5_speed: Some(profile),
        ..base
    };
    variant.limits.max_segment_rate_deg_s = profile.max_segment_rate_deg_s;
    Ok(variant)
}

fn reconstruct<'a>(base: Probe<'a>, point: &Certified) -> Result<A6Point<'a>> {
    let p = &point.preset;
    let mut variant = variant_from_preset(base, p)?;
    // Identical course for all endpoints, including the fastest R3 Run.
    // Only the test runway grows; the relative physical envelope does not.
    let top = if CLOCK_HZ == 60 { 3.0 } else { 13.8 };
    variant = runway(variant, top * base.rig.body_length_u, 30_000)?;
    let (sim, motor, stroke, phase) = windows_and_clock(&variant, p.speed_u_s)?;
    if !equal(stroke, p.planned_stroke_u)
        || !equal(phase.cycle_u, p.cycle_u)
        || !equal(phase.duty_factor, p.duty_factor)
        || phase
            .lift_offsets
            .iter()
            .zip(p.lift_offsets)
            .any(|(a, b)| !equal(*a, b))
        || !equal(sim.body_limits.deceleration(), p.decel_u_s2)
    {
        return Err(format!("reconstructed A5 plan differs: {}", p.pace).into());
    }
    // Recheck each neutral starting pose using the real anatomy.
    let mut check = sim.clone();
    let initial = check.initial_frame()?;
    let sample = variant.sample(&initial, None)?;
    if !sample.errors.is_empty() {
        return Err(format!("invalid reconstructed initial pose: {:?}", sample.errors).into());
    }
    Ok(A6Point {
        probe: variant,
        sim,
        motor,
        speed: p.speed_u_s,
        cycle_u: point.metrics.cycle_bl * base.rig.body_length_u,
    })
}

pub(super) fn advance(base: &Probe<'_>, out: &Path, name: &str) -> Result<bool> {
    if !["ARANHAPET_H4_A02", "ARANHAPET_H4_A2B", "ARANHAPET_H4_A4"]
        .iter()
        .all(|key| std::env::var_os(key).is_some())
    {
        return Err("A6 requires A02, A2B and A4".into());
    }
    if std::env::var_os("ARANHAPET_H4_A6_R3").is_some() {
        return r3::advance(base, out, name);
    }
    let targets = match name {
        "phidippus_regius" => [0.09, 0.54, 2.4],
        "trochosa_ruricola" => [0.09, 0.75, 3.0],
        "latrodectus_occidentalis" => [0.06, 0.36, 1.5],
        _ => return Err("unknown A6 species".into()),
    };
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../species/gaits/a6")
        .join(format!("{name}.ron"));
    let text = fs::read_to_string(&file)?;
    let certified: Vec<Certified> = ron::from_str(&text)?;
    if certified.len() != PACES.len() {
        return Err("A6 library requires exactly three ordered points".into());
    }
    let mut points = Vec::with_capacity(3);
    let mut report = BufWriter::new(File::create(out.join("a6-library.tsv"))?);
    writeln!(
        report,
        "pace\tspeed_bl_s\tcycle_u\tplanned_stroke_u\tdecel_u_s2\tcandidate\tstatus"
    )?;
    for ((point, pace), speed_bl) in certified.iter().zip(PACES).zip(targets) {
        validate(point, base, pace, speed_bl)?;
        if !equal(
            point.preset.decel_u_s2,
            targets[2] * base.rig.body_length_u / (5.0 * DT),
        ) {
            return Err("A6 braking profile differs from the five-tick A5 run".into());
        }
        let reconstructed = reconstruct(*base, point)?;
        let p = &point.preset;
        writeln!(
            report,
            "{pace}\t{speed_bl}\t{}\t{}\t{}\t{}\tPASS",
            p.cycle_u, p.planned_stroke_u, p.decel_u_s2, p.candidate
        )?;
        points.push(reconstructed);
    }
    report.flush()?;
    let points: [A6Point<'_>; 3] = points.try_into().map_err(|_| "incomplete A6 library")?;
    fs::copy(file, out.join("a6-library.ron"))?;
    let path = out.join("stride-calibration/a6-transitions");
    fs::create_dir_all(&path)?;
    rig_metadata(&path, base.rig)?;
    fs::write(
        path.join("stride-trial.txt"),
        "A6 frozen A5 library; four speculative interpolation stages per directed edge.\n",
    )?;
    let result = run_a6(&points, &path);
    if path.join("a6-transitions.tsv").is_file() {
        fs::copy(
            path.join("a6-transitions.tsv"),
            out.join("stride-calibration/summary.tsv"),
        )?;
    }
    let (status, reason) = match result {
        Ok(()) => ("PASS", String::new()),
        Err(e) => ("FAIL", clean(&e.to_string())),
    };
    fs::write(
        out.join("a6-summary.txt"),
        format!("status={status}\nreason={reason}\n"),
    )?;
    fs::write(
        out.join("stride-calibration/selected.txt"),
        if status == "PASS" {
            "a6-transitions"
        } else {
            "REVIEW_REQUIRED"
        },
    )?;
    copy_case(&path, out, "walk")?;
    Ok(status == "PASS")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a6_frozen_library_decodes_all_nine_points() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/gaits/a6");
        for name in SPECIES {
            let points: Vec<Certified> =
                ron::from_str(&fs::read_to_string(root.join(format!("{name}.ron")))?)?;
            assert_eq!(points.len(), 3);
            for (point, pace) in points.iter().zip(PACES) {
                assert_eq!(point.preset.pace, pace);
                assert_eq!(point.preset.schema, 2);
                assert_eq!(point.preset.source_commit, SOURCE);
                assert!(sufficient(point.metrics));
            }
            assert!(points
                .windows(2)
                .all(|w| w[0].preset.speed_u_s < w[1].preset.speed_u_s));
        }
        Ok(())
    }
}
