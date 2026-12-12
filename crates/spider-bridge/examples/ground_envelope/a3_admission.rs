//! A3a: sampled admission envelope, with a planning reserve separate from
//! the unchanged anatomical audit. No interpolation or runtime guarantee.
use super::*;

const PLANNING_REACH: f64 = 10.0;
const MIN_COMPLETE_CYCLES: u64 = 5;

// Only sampled, completely audited operating points may be admitted.
// A request below the smallest point is unsupported, not silently accelerated.
fn admit_speed(points: &[f64], requested: f64) -> Option<f64> {
    if !requested.is_finite() || requested <= 0.0 {
        return None;
    }
    points
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= requested)
        .max_by(f64::total_cmp)
}

pub(super) fn advance(
    probe: &Probe<'_>,
    out: &Path,
    name: &str,
    scenarios: &[Scenario],
    run_speed: f64,
) -> Result<bool> {
    let (_, high, _) = endpoints(probe, name)?;
    let MotorIntent::Walk { v: walk_speed, .. } = scenarios[2].intent else {
        return Err("missing Walk target".into());
    };
    if !run_speed.is_finite()
        || !walk_speed.is_finite()
        || walk_speed <= 0.0
        || run_speed <= walk_speed
    {
        return Err("invalid A3 pace interval".into());
    }
    // Retain the A2b amplitude reference, but let the new planning reserve
    // shrink the proposed window if needed. Report the actual new stroke.
    let base_stroke = planned(&high, walk_speed)?.stroke_u();
    let directory = out.join("stride-calibration");
    fs::create_dir_all(&directory)?;
    let mut table = BufWriter::new(File::create(directory.join("summary.tsv"))?);
    let mut report = BufWriter::new(File::create(out.join("a3-points.tsv"))?);
    writeln!(table, "case\tstatus\tspeed_bl_s\tplanned_stroke_u\tmean_stride_bl\tmin_reach_u\tpreview_reach_u\ttarget_yaw_deg\tactual_yaw_deg")?;
    writeln!(report, "case\trequested_bl_s\tplanning_reach_u\tplanned_stroke_u\tticks\tmin_complete_cycles\tsteady_stride_bl\tall_stance_fraction\tlongest_gap_ticks\tmechanical_status\tadmission_status\treason")?;
    let mut certified = Vec::new();
    let mut best: Option<(f64, String)> = None;
    let mut walk_pass = false;
    let speeds = [
        run_speed,
        walk_speed + 0.75 * (run_speed - walk_speed),
        walk_speed + 0.5 * (run_speed - walk_speed),
        walk_speed + 0.25 * (run_speed - walk_speed),
        walk_speed,
    ];
    for (index, speed) in speeds.into_iter().enumerate() {
        let is_walk = index == speeds.len() - 1;
        // Descend until a valid fast point is found. Always test Walk as
        // a separate point; never infer validity of skipped intermediate speeds.
        if !is_walk && best.is_some() {
            continue;
        }
        for short in [false, true] {
            let label = format!("a3-{index:02}-{}", if short { "short" } else { "nominal" });
            let gait = &high.template.loaded().gait.gait;
            let mut variant = Probe {
                window_policy: walk_windows::Policy {
                    stroke_cap_u: (name != SPECIES[0]).then_some(base_stroke),
                    steady_touchdown: short || name == SPECIES[0],
                },
                ..high
            };
            if short {
                // Reuse the short, synchronous, straight candidate family
                // that passed both fast wolf trials in A2b.
                variant.stride.phase_ticks = 0;
                variant.stride.curve_ratio = 0.0;
                variant.stride.swing_max = Some(0.18_f64.clamp(
                    gait.swing_dur_min,
                    high.stride.swing_max.unwrap_or(gait.swing_dur_max),
                ));
            }
            variant = paced(variant, base_stroke, speed, true);
            let policy = variant.cadence.as_mut().ok_or("missing A3 cadence")?;
            policy.planning_reach = Some(PLANNING_REACH);
            let reserve = PLANNING_REACH.max(probe.limits.min_reach);
            let requested_bl = speed / probe.rig.body_length_u;
            let stroke = match planned(&variant, speed) {
                Ok(plan) => plan.stroke_u(),
                Err(error) => {
                    writeln!(report, "{label}\t{requested_bl}\t{reserve}\t-\t0\t0\t-\t-\t-\tNOT_RUN\tREJECTED\t{}", clean(&error.to_string()))?;
                    report.flush()?;
                    continue;
                }
            };
            // Enough time for five complete *steady* touchdown cycles,
            // plus acceleration and startup. The measured count is the gate.
            let ticks = ((8.0
                * (stroke / speed + variant.stride.swing_max.unwrap_or(gait.swing_dur_max))
                / DT)
                .ceil() as u64)
                .clamp(480, 2400);
            let scenario = Scenario {
                ticks,
                ..walk("walk", speed)
            };
            let path = directory.join(&label);
            let case = run_case(&variant, &path, scenario, None)?;
            row(&mut table, &label, scenario, &case, None)?;
            table.flush()?;
            fs::write(path.join("a3-config.txt"), format!("planning_reach_u={reserve}\naudit_reach_u={}\nrequested_speed_u_s={speed}\nnominal_stroke_u={stroke}\nswing_k={}\nphase_start=true\nfirst_b={}\nphase_ticks={}\ncurve_ratio={}\nswing_max={:?}\nsteady_touchdown={}\n", probe.limits.min_reach, variant.cadence.ok_or("missing A3 cadence")?.swing_k, variant.trial.first_b, variant.stride.phase_ticks, variant.stride.curve_ratio, variant.stride.swing_max, variant.window_policy.steady_touchdown))?;
            let measured = if case.passed() {
                rhythm(&path, speed, probe.rig.body_length_u).ok()
            } else {
                None
            };
            let cycles = measured.map_or(0, |r| r.min_complete_cycles);
            let valid = case.passed()
                && cycles >= MIN_COMPLETE_CYCLES
                && measured.is_some_and(|r| r.steady_stride_bl.is_some())
                && case.stroke_u.is_some_and(|s| (s - stroke).abs() <= 1e-6);
            let reason = if valid {
                "complete"
            } else if !case.passed() {
                "mechanical failure: see walk.tsv"
            } else {
                "insufficient steady cycles or inconsistent plan"
            };
            writeln!(report, "{label}\t{requested_bl}\t{reserve}\t{stroke}\t{ticks}\t{cycles}\t{}\t{}\t{}\t{}\t{}\t{reason}", opt(measured.and_then(|r| r.steady_stride_bl)), opt(measured.map(|r| r.all_stance_fraction)), measured.map_or_else(|| "-".to_owned(), |r| r.longest_gap_ticks.to_string()), if case.passed() { "PASS" } else { "FAIL" }, if valid { "CERTIFIED_POINT" } else { "REJECTED" })?;
            report.flush()?;
            if valid {
                certified.push(speed);
                if best.as_ref().is_none_or(|(old, _)| speed > *old) {
                    best = Some((speed, label));
                }
                walk_pass |= is_walk;
                break;
            }
        }
    }
    let admitted = admit_speed(&certified, run_speed);
    let target_pass = admitted.is_some_and(|v| (v - run_speed).abs() <= EPS);
    let verdict = if target_pass {
        "TARGET_PASS"
    } else if admitted.is_some() {
        "DERATED"
    } else {
        "NO_CERTIFIED_POINT"
    };
    let selected = best
        .as_ref()
        .map_or("REVIEW_REQUIRED", |(_, label)| label.as_str());
    fs::write(directory.join("selected.txt"), selected)?;
    if let Some((_, label)) = &best {
        copy_case(&directory.join(label), out, "walk")?;
    }
    fs::write(out.join("a3-envelope.txt"), format!("species={name}\nplanning_reach_u={}\naudit_reach_u={}\nrequested_run_bl_s={}\nadmitted_bl_s={}\nrun_status={verdict}\nwalk_status={}\nselected={selected}\npoint_only=true\ninterpolation_certified=false\nruntime_governor_certified=false\n", PLANNING_REACH.max(probe.limits.min_reach), probe.limits.min_reach, run_speed / probe.rig.body_length_u, opt(admitted.map(|v| v / probe.rig.body_length_u)), if walk_pass { "PASS" } else { "FAIL" }))?;
    Ok(walk_pass && admitted.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a3_admission_never_extrapolates_or_invents_a_speed() {
        let points = [0.27, 0.42, 0.60];
        assert!(admit_speed(&points, 0.25).is_none());
        assert!(admit_speed(&points, f64::NAN).is_none());
        assert!(admit_speed(&[], 0.9).is_none());
        assert!(admit_speed(&points, 0.50).is_some_and(|v| (v - 0.42).abs() < EPS));
        assert!(admit_speed(&points, 0.90).is_some_and(|v| (v - 0.60).abs() < EPS));
    }
}
