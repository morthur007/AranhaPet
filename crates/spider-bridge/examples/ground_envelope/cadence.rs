//! H3 stabilization/cadence refinement and H4.1 speed-limit audit.
//! All trials use the same transactional 3D Stop and swing forecasts as H3.
use super::*;
#[path = "a3_admission.rs"]
mod a3;
#[path = "a3_governor.rs"]
mod a3b;
#[path = "a5_search.rs"]
mod a5;

#[derive(Clone, Copy)]
struct Rhythm {
    all_stance_fraction: f64,
    longest_gap_ticks: u64,
    steady_stride_bl: Option<f64>,
    min_complete_cycles: u64,
}

fn rhythm(path: &Path, speed: f64, length: f64) -> Result<Rhythm> {
    let trace = fs::read_to_string(path.join("walk.tsv"))?;
    // Count only accepted steady-speed Walk ticks, not startup or recovery.
    // The first touchdown is an origin, never a complete stride.
    let mut last_contact = std::collections::BTreeMap::<String, bool>::new();
    let mut last_touch = std::collections::BTreeMap::<String, Vec2>::new();
    let mut strides = std::collections::BTreeMap::<String, (f64, u64)>::new();
    let mut samples = 0_u64;
    let mut all_stance = 0_u64;
    let mut gap = 0_u64;
    let mut longest_gap = 0_u64;
    let mut active = false;
    let mut contacts = 0_u64;
    let mut seen = 0_u64;
    for line in trace.lines().chain(std::iter::once("S\tEND")) {
        let fields: Vec<_> = line.split('\t').collect();
        if matches!(fields.first().copied(), Some("F" | "S")) {
            if active && seen == 8 {
                samples += 1;
                if contacts == 8 {
                    all_stance += 1;
                    gap += 1;
                    longest_gap = longest_gap.max(gap);
                } else {
                    gap = 0;
                }
            }
            active = fields.first() == Some(&"F")
                && fields.len() > 13
                && fields[2] == "ok"
                && fields[13].starts_with("Walk")
                && fields[7].parse::<f64>()? >= 0.95 * speed;
            contacts = 0;
            seen = 0;
            if !active {
                last_contact.clear();
                last_touch.clear();
                gap = 0;
            }
        } else if active && fields.first() == Some(&"L") && fields.len() >= 7 {
            if fields[3] != "1" {
                return Err("accepted steady trace has invalid leg".into());
            }
            seen += 1;
            let name = fields[1].to_owned();
            let stance = fields[2] == "1";
            contacts += u64::from(stance);
            let point = Vec2::new(fields[4].parse()?, fields[5].parse()?);
            let touchdown = last_contact
                .insert(name.clone(), stance)
                .is_some_and(|old| !old && stance);
            if let Some(old) = touchdown
                .then(|| last_touch.insert(name.clone(), point))
                .flatten()
            {
                let entry = strides.entry(name).or_default();
                entry.0 += old.dist(point) / length;
                entry.1 += 1;
            }
        }
    }
    if samples == 0 {
        return Err("no accepted steady-speed frames".into());
    }
    let steady_stride_bl = (strides.len() == 8).then(|| {
        strides
            .values()
            .map(|(sum, n)| sum / *n as f64)
            .sum::<f64>()
            / 8.0
    });
    let min_complete_cycles = if strides.len() == 8 {
        strides.values().map(|(_, n)| *n).min().unwrap_or(0)
    } else {
        0
    };
    Ok(Rhythm {
        all_stance_fraction: all_stance as f64 / samples as f64,
        longest_gap_ticks: longest_gap,
        steady_stride_bl,
        min_complete_cycles,
    })
}

fn paced(probe: Probe<'_>, stroke: f64, speed: f64, phase_start: bool) -> Probe<'_> {
    let gait = &probe.template.loaded().gait.gait;
    let delay = 3.0 * f64::from(probe.stride.phase_ticks) * DT;
    // Desired interval between group launches = half a cycle. Leave one
    // tick for the handoff. The actual path-speed limit can lengthen swing.
    let swing = (stroke / (2.0 * speed) - delay - DT).clamp(
        probe
            .a5_speed
            .map_or(gait.swing_dur_min, |profile| profile.swing_min_s),
        probe.stride.swing_max.unwrap_or(gait.swing_dur_max),
    );
    Probe {
        cadence: Some(CadencePolicy {
            swing_k: speed * swing,
            phase_start,
            planning_reach: None,
        }),
        ..probe
    }
}

fn pace_target(stroke: f64, swing: f64, delay: f64, old_speed: f64, run_speed: f64) -> f64 {
    // Quantize the existing scheduler's swing duration to the simulation tick.
    let swing = (swing / DT).ceil() * DT;
    (stroke / (2.0 * (swing + delay + DT))).clamp(old_speed, run_speed)
}

struct Candidate {
    label: &'static str,
    case: Case,
    rhythm: Option<Rhythm>,
    speed: f64,
}

/// A timing infeasibility cannot be corrected by changing a foot that
/// has already reached its lift-off deadline. Search calibrated group
/// durations, phase lags and swing curvature at the SAME requested speed
/// and nominal stroke. Retain the original failure and every attempted
/// configuration. This is a bounded search, not a claim of feasibility.
fn repair_case(
    probe: &Probe<'_>,
    path: &Path,
    scenario: Scenario,
    baseline: Case,
    speed: f64,
) -> Result<Case> {
    let Some(stroke) = baseline.stroke_u else {
        return Ok(baseline);
    };
    if baseline.passed() || !crate::a2b_stop::enabled(probe) {
        return Ok(baseline);
    }
    let parent = path.parent().ok_or("missing case directory")?;
    let name = path.file_name().ok_or("missing case name")?;
    let attempts = parent
        .parent()
        .ok_or("missing species directory")?
        .join("stride-repairs")
        .join(name);
    fs::create_dir_all(&attempts)?;
    let mut report = BufWriter::new(File::create(attempts.join("search.tsv"))?);
    writeln!(
        report,
        "attempt\tphase_ticks\tcurve\tswing_cap_s\tsteady_touchdown\tphase_start\tfirst_b\tplanned_stroke_u\tstatus"
    )?;
    let gait = &probe.template.loaded().gait.gait;
    let low = gait.swing_dur_min;
    let high = probe.stride.swing_max.unwrap_or(gait.swing_dur_max);
    // Begin with the shorter startup swing and remove the three delayed
    // liftoffs; for collision-limited species try straight/outward arcs.
    // Caps are bounded by the original gait's permissible swing duration.
    let options = [
        (0, 0.0, 0.18, true, true, false),
        (0, 0.10, 0.20, true, true, false),
        (0, -0.10, 0.18, true, true, false),
        (0, 0.15, 0.24, true, true, false),
        (0, 0.0, 0.24, true, true, false),
        (1, 0.10, 0.24, true, true, false),
        (1, 0.0, 0.28, true, true, false),
        (0, -0.05, 0.16, true, true, false),
        (0, 0.0, 0.16, true, true, false),
        (0, 0.20, 0.28, false, true, false),
        (1, 0.15, 0.32, false, true, false),
        (1, -0.10, 0.32, false, true, false),
        (0, 0.0, 0.20, false, true, true),
        (0, 0.10, 0.24, true, true, true),
        (1, 0.10, 0.28, true, true, true),
        (0, -0.15, 0.20, true, true, true),
        (0, 0.0, 0.28, false, false, false),
        (1, 0.15, 0.38, false, false, false),
        (0, 0.25, 0.32, true, true, false),
        (1, 0.25, 0.38, true, true, false),
        (0, -0.25, 0.22, true, true, false),
        (2, 0.10, 0.32, true, true, false),
        (0, 0.0, 0.38, false, true, false),
        (1, 0.0, 0.38, false, true, true),
    ];
    for (i, (phase, curve, cap, touchdown, startup, mirror)) in options.into_iter().enumerate() {
        let cap = f64::clamp(cap, low, high);
        let variant = Probe {
            stride: StrideTrial {
                phase_ticks: phase,
                curve_ratio: curve,
                swing_max: Some(cap),
                ..probe.stride
            },
            trial: GaitTrial {
                first_b: probe.trial.first_b ^ mirror,
                ..probe.trial
            },
            window_policy: walk_windows::Policy {
                stroke_cap_u: Some(stroke),
                steady_touchdown: touchdown,
            },
            ..*probe
        };
        let variant = paced(variant, stroke, speed, startup);
        let trial_name = format!("candidate-{i:02}");
        let trial_path = attempts.join(&trial_name);
        let actual = match planned(&variant, speed) {
            Ok(plan) => plan.stroke_u(),
            Err(error) => {
                writeln!(report, "{trial_name}\t{phase}\t{curve}\t{cap}\t{touchdown}\t{startup}\t{}\t-\tPLAN_REJECTED: {}", variant.trial.first_b, clean(&error.to_string()))?;
                report.flush()?;
                continue;
            }
        };
        if (actual - stroke).abs() > 1e-6 {
            writeln!(report, "{trial_name}\t{phase}\t{curve}\t{cap}\t{touchdown}\t{startup}\t{}\t{actual}\tSTROKE_MISMATCH", variant.trial.first_b)?;
            report.flush()?;
            continue;
        }
        let trial = run_case(&variant, &trial_path, scenario, None)?;
        let steady = trial.passed()
            && rhythm(&trial_path, speed, probe.rig.body_length_u)
                .is_ok_and(|r| r.steady_stride_bl.is_some());
        let valid = steady && trial.stroke_u.is_some_and(|s| (s - stroke).abs() <= 1e-6);
        let verdict = if valid { "PASS" } else { "FAIL" };
        writeln!(report, "{trial_name}\t{phase}\t{curve}\t{cap}\t{touchdown}\t{startup}\t{}\t{actual}\t{verdict}", variant.trial.first_b)?;
        report.flush()?;
        fs::write(
            trial_path.join("repair-config.txt"),
            format!("speed_u_s={speed}\nnominal_stroke_u={stroke}\nswing_k={}\nphase_start={startup}\nfirst_b={}\n",
                variant.cadence.ok_or("missing repair cadence")?.swing_k,
                variant.trial.first_b),
        )?;
        if valid {
            // Publish only a completely certified original-duration trial.
            // The baseline trace remains available, not overwritten.
            fs::rename(path, attempts.join("original"))?;
            fs::rename(&trial_path, path)?;
            fs::write(attempts.join("selected.txt"), &trial_name)?;
            return Ok(trial);
        }
    }
    fs::write(attempts.join("selected.txt"), "REVIEW_REQUIRED")?;
    Ok(baseline)
}

fn evaluate(
    probe: &Probe<'_>,
    directory: &Path,
    label: &'static str,
    speed: f64,
    table: &mut impl Write,
    rhythm_table: &mut impl Write,
) -> Result<Candidate> {
    // Eight seconds of motion, then the full Stop/recenter tail.
    // Every tick still has its original Stop preflight.
    let scenario = Scenario {
        ticks: 480,
        ..walk("walk", speed)
    };
    let path = directory.join(label);
    let case = run_case(probe, &path, scenario, None)?;
    let case = repair_case(probe, &path, scenario, case, speed)?;
    row(table, label, scenario, &case, None)?;
    let measured = if case.passed() {
        match rhythm(&path, speed, probe.rig.body_length_u) {
            Ok(value) => Some(value),
            Err(error) => {
                fs::write(path.join("rhythm-error.txt"), error.to_string())?;
                None
            }
        }
    } else {
        None
    };
    writeln!(
        rhythm_table,
        "{label}\t{}\t{}\t{}\t{}\t{}",
        speed / probe.rig.body_length_u,
        opt(measured.map(|r| r.all_stance_fraction)),
        opt(measured.map(|r| r.longest_gap_ticks as f64 * DT)),
        opt(measured.and_then(|r| r.steady_stride_bl)),
        if case.passed() { "PASS" } else { "FAIL" },
    )?;
    rhythm_table.flush()?;
    Ok(Candidate {
        label,
        case,
        rhythm: measured,
        speed,
    })
}

fn fast_profile<'a>(
    probe: Probe<'a>,
    name: &str,
    stroke: f64,
    base_stroke: f64,
    walk_speed: f64,
    run_speed: f64,
) -> (Probe<'a>, f64) {
    let delay = 3.0 * f64::from(probe.stride.phase_ticks) * DT;
    let gait = &probe.template.loaded().gait.gait;
    let reference_swing = (gait.k / walk_speed).clamp(gait.swing_dur_min, gait.swing_dur_max);
    let faster = pace_target(stroke, reference_swing, delay, walk_speed, run_speed);
    let fast = paced(probe, stroke, faster, true);
    let fast = Probe {
        window_policy: walk_windows::Policy {
            stroke_cap_u: if name == SPECIES[0] {
                None
            } else {
                Some(base_stroke)
            },
            steady_touchdown: name == SPECIES[0],
        },
        ..fast
    };
    (fast, faster)
}

pub(crate) fn advance_cadence(
    probe: &Probe<'_>,
    out: &Path,
    name: &str,
    scenarios: &[Scenario],
    run_speed: f64,
) -> Result<bool> {
    if std::env::var_os("ARANHAPET_H4_A6").is_some() {
        return a5::advance_library(probe, out, name);
    }
    if std::env::var_os("ARANHAPET_H4_A5").is_some() {
        return a5::advance(probe, out, name, scenarios, run_speed);
    }
    if std::env::var_os("ARANHAPET_H4_A3B").is_some() {
        return a3b::advance(probe, out, name, scenarios, run_speed);
    }
    if std::env::var_os("ARANHAPET_H4_A3").is_some() {
        return a3::advance(probe, out, name, scenarios, run_speed);
    }
    let directory = out.join("stride-calibration");
    fs::create_dir_all(&directory)?;
    let mut table = BufWriter::new(File::create(directory.join("summary.tsv"))?);
    let mut rhythms = BufWriter::new(File::create(directory.join("rhythm.tsv"))?);
    writeln!(
        table,
        "case\tstatus\tspeed_bl_s\tplanned_stroke_u\tmean_stride_bl\tmin_reach_u\tpreview_reach_u\ttarget_yaw_deg\tactual_yaw_deg"
    )?;
    writeln!(
        rhythms,
        "case\tspeed_bl_s\tall_stance_fraction\tlongest_gap_s\tsteady_stride_bl\tstatus"
    )?;
    let (_, high, _) = endpoints(probe, name)?;
    let MotorIntent::Walk { v: walk_speed, .. } = scenarios[2].intent else {
        return Err("missing walk speed".into());
    };
    // Preserve the actual H3.3a window. A new speed must replan and pass;
    // a previously passing stroke is not a proof at higher velocity.
    let base_stroke = planned(&high, walk_speed)?.stroke_u();
    if std::env::var_os("ARANHAPET_H4_BRAKE_BOUNDARY").is_some() {
        let (fast, _) = fast_profile(high, name, base_stroke, base_stroke, walk_speed, run_speed);
        let run = paced(fast, base_stroke, run_speed, true);
        let scenario = Scenario {
            ticks: 480,
            ..walk("walk", run_speed)
        };
        let case = run_case(&run, &directory.join("run-target"), scenario, None)?;
        row(&mut table, "run-target", scenario, &case, None)?;
        return Ok(case.passed());
    }
    let mut chosen_probe = high;
    let mut chosen_stroke = base_stroke;
    let mut candidates = Vec::new();
    let fixed_regressions = std::env::var_os("ARANHAPET_H4_A02").is_some();

    // Isolate the exact previous max-touchdown failure: keep its old
    // startup and timing, change only the stopped recenter procedure.
    if name == SPECIES[0] {
        let candidate = Probe {
            cadence: Some(CadencePolicy {
                swing_k: high.template.loaded().gait.gait.k,
                phase_start: false,
                planning_reach: None,
            }),
            window_policy: walk_windows::Policy {
                steady_touchdown: true,
                stroke_cap_u: None,
            },
            ..high
        };
        let trial = evaluate(
            &candidate,
            &directory,
            "wide-recovery",
            walk_speed,
            &mut table,
            &mut rhythms,
        )?;
        if let Some(stroke) = trial
            .case
            .stroke_u
            .filter(|s| !fixed_regressions && trial.case.passed() && *s > base_stroke)
        {
            chosen_probe = candidate;
            chosen_stroke = stroke;
        }
        candidates.push(trial);
    }

    let phase = paced(chosen_probe, chosen_stroke, walk_speed, true);
    let trial = evaluate(
        &phase,
        &directory,
        "phase-only",
        walk_speed,
        &mut table,
        &mut rhythms,
    )?;
    candidates.push(trial);

    let (fast, faster) = fast_profile(
        chosen_probe,
        name,
        chosen_stroke,
        base_stroke,
        walk_speed,
        run_speed,
    );
    let trial = evaluate(
        &fast,
        &directory,
        "pull-paced",
        faster,
        &mut table,
        &mut rhythms,
    )?;
    candidates.push(trial);

    // H4.1: run target is a boundary probe, not a certified skill.
    // If it equals pull-paced, the same executed trace already answers it.
    if run_speed > faster + EPS {
        let run = paced(fast, chosen_stroke, run_speed, true);
        let trial = evaluate(
            &run,
            &directory,
            "run-target",
            run_speed,
            &mut table,
            &mut rhythms,
        )?;
        candidates.push(trial);
    }
    // Optional boundary refinement only if the faster pace was rejected.
    // One midpoint, not an exhaustive sweep or an assumption of monotonicity.
    if (fixed_regressions
        || faster >= run_speed - EPS
        || candidates
            .iter()
            .any(|c| c.label == "pull-paced" && !c.case.passed()))
        && faster > walk_speed + EPS
    {
        let speed = (walk_speed + faster) * 0.5;
        let mid = paced(fast, chosen_stroke, speed, true);
        let trial = evaluate(
            &mid,
            &directory,
            "pull-mid",
            speed,
            &mut table,
            &mut rhythms,
        )?;
        candidates.push(trial);
    }

    // Same estimator on the supplied H3.3a max-tested accepted traces:
    // >=95% command speed, complete active touchdown-to-touchdown strides.
    let (old_gap, old_mean) = match name {
        "phidippus_regius" => (77.0 / 343.0, 0.202_392_857_142_857),
        "trochosa_ruricola" => (245.0 / 347.0, 0.567),
        "latrodectus_occidentalis" => (249.0 / 345.0, 0.567),
        _ => return Err("unknown H3.3a baseline".into()),
    };
    // Select only safe candidates with less static time and no reduction
    // of the measured stride beyond 5%. Keep Run as a separate H4 audit.
    let selected = candidates
        .iter()
        .filter(|c| c.speed < run_speed - EPS)
        .filter(|c| {
            c.rhythm.is_some_and(|r| {
                r.all_stance_fraction < old_gap
                    && r.steady_stride_bl.is_some_and(|s| s >= 0.95 * old_mean)
            })
        })
        .min_by(|a, b| {
            let a = a.rhythm.expect("filtered rhythm");
            let b = b.rhythm.expect("filtered rhythm");
            a.all_stance_fraction.total_cmp(&b.all_stance_fraction)
        });
    let choice = selected.map_or("REVIEW_REQUIRED", |c| c.label);
    fs::write(directory.join("selected.txt"), choice)?;
    if let Some(candidate) = selected {
        copy_case(&directory.join(candidate.label), out, "walk")?;
    } else if let Some(candidate) = candidates.iter().find(|c| c.case.passed()) {
        // Display actual accepted evidence, without labelling it selected.
        copy_case(&directory.join(candidate.label), out, "walk")?;
    } else {
        copy_case(&directory.join("phase-only"), out, "walk")?;
    }
    fs::write(
        out.join("cadence-review.txt"),
        format!(
            "reference_h33_all_stance_fraction={old_gap}\nreference_h33_mean_stride_bl={old_mean}\n\
             planned_h33_stroke_u={base_stroke}\nwalk_speed_bl_s={}\n\
             calculated_pace_bl_s={}\nrun_target_bl_s={}\nselected={choice}\n\
             run_target_case={}\nrun_target_is_diagnostic_only=true\n",
            walk_speed / probe.rig.body_length_u,
            faster / probe.rig.body_length_u,
            run_speed / probe.rig.body_length_u,
            if run_speed > faster + EPS { "run-target" } else { "pull-paced" },
        ),
    )?;
    // An expected mechanical Run boundary does not fail the audit. But a
    // missing cadence improvement still requires review; no false closure.
    Ok(selected.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computed_pace_respects_functional_interval() {
        assert_eq!(pace_target(1.0, 0.25, 0.05, 40.0, 100.0), 40.0);
        assert_eq!(pace_target(1000.0, 0.25, 0.05, 40.0, 100.0), 100.0);
        let speed = pace_target(80.0, 0.25, 0.05, 40.0, 200.0);
        assert!((2.0 * speed * (0.25 + 0.05 + DT) - 80.0).abs() < EPS);
    }
}
