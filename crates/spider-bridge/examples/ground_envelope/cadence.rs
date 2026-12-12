//! H3 stabilization/cadence refinement and H4.1 speed-limit audit.
//! All trials use the same transactional 3D Stop and swing forecasts as H3.
use super::*;

#[derive(Clone, Copy)]
struct Rhythm {
    all_stance_fraction: f64,
    longest_gap_ticks: u64,
    steady_stride_bl: Option<f64>,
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
    Ok(Rhythm {
        all_stance_fraction: all_stance as f64 / samples as f64,
        longest_gap_ticks: longest_gap,
        steady_stride_bl,
    })
}

fn paced(probe: Probe<'_>, stroke: f64, speed: f64, phase_start: bool) -> Probe<'_> {
    let gait = &probe.template.loaded().gait.gait;
    let delay = 3.0 * f64::from(probe.stride.phase_ticks) * DT;
    // Desired interval between group launches = half a cycle. Leave one
    // tick for the handoff. The actual path-speed limit can lengthen swing.
    let swing = (stroke / (2.0 * speed) - delay - DT).clamp(
        gait.swing_dur_min,
        probe.stride.swing_max.unwrap_or(gait.swing_dur_max),
    );
    Probe {
        cadence: Some(CadencePolicy {
            swing_k: speed * swing,
            phase_start,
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

pub(crate) fn advance_cadence(
    probe: &Probe<'_>,
    out: &Path,
    name: &str,
    scenarios: &[Scenario],
    run_speed: f64,
) -> Result<bool> {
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

    let delay = 3.0 * f64::from(high.stride.phase_ticks) * DT;
    let gait = &high.template.loaded().gait.gait;
    let reference_swing = (gait.k / walk_speed).clamp(gait.swing_dur_min, gait.swing_dur_max);
    let faster = pace_target(chosen_stroke, reference_swing, delay, walk_speed, run_speed);
    let fast = paced(chosen_probe, chosen_stroke, faster, true);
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
