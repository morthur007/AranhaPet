//! H3.2 closure and H3.3a: finite, evidence-backed pace envelope.
//! An endpoint or midpoint is not a certificate for the continuous interval.
mod cadence;
use super::*;
pub(super) use cadence::advance_cadence;

#[derive(Clone, Copy)]
struct Envelope<'a> {
    low: Probe<'a>,
    high: Probe<'a>,
    creep_speed: f64,
    walk_speed: f64,
    low_stroke: f64,
    high_stroke: f64,
}

fn interpolate(a: f64, b: f64, fraction: f64) -> f64 {
    a + (b - a) * fraction
}

impl<'a> Envelope<'a> {
    // Geometric stroke in u, not the mean displacement measured at touchdown.
    // At the endpoints preserve the exact tested scheduler configurations.
    fn at(self, fraction: f64) -> Result<(Probe<'a>, f64)> {
        if !(0.0..=1.0).contains(&fraction) {
            return Err("stride fraction must be finite and in [0, 1]".into());
        }
        if fraction <= 0.0 {
            return Ok((self.low, self.creep_speed));
        }
        if fraction >= 1.0 {
            return Ok((self.high, self.walk_speed));
        }
        let lo = self.low.stride;
        let hi = self.high.stride;
        let generic = &self.low.template.loaded().gait.gait;
        let max_swing = |p: Probe<'_>| {
            p.stride
                .swing_max
                .or(p.trial.swing_max)
                .unwrap_or(generic.swing_dur_max)
        };
        let stride = StrideTrial {
            id: "wide-envelope-interpolated",
            lookahead: Some(interpolate(
                lo.lookahead.unwrap_or(generic.foot_lookahead),
                hi.lookahead.unwrap_or(generic.foot_lookahead),
                fraction,
            )),
            extra_threshold: interpolate(lo.extra_threshold, hi.extra_threshold, fraction),
            curve_ratio: interpolate(lo.curve_ratio, hi.curve_ratio, fraction),
            swing_max: Some(interpolate(
                max_swing(self.low),
                max_swing(self.high),
                fraction,
            )),
            phase_ticks: lo.phase_ticks,
        };
        let probe = Probe {
            stride,
            window_policy: walk_windows::Policy {
                stroke_cap_u: Some(interpolate(self.low_stroke, self.high_stroke, fraction)),
                steady_touchdown: self.high.window_policy.steady_touchdown,
            },
            ..self.low
        };
        Ok((
            probe,
            interpolate(self.creep_speed, self.walk_speed, fraction),
        ))
    }
}

fn planned(probe: &Probe<'_>, speed: f64) -> Result<walk_windows::Plan> {
    let (sim, _) = probe.simulation()?;
    probe
        .walk_plan(
            &sim,
            MotorIntent::Walk {
                v: speed,
                omega: 0.0,
            },
        )?
        .ok_or_else(|| "expected longitudinal window".into())
}

fn endpoints<'a>(probe: &Probe<'a>, name: &str) -> Result<(Probe<'a>, Probe<'a>, Probe<'a>)> {
    // These exact points were exercised by the Fedora R2 sweep. They are
    // selected by evidence, not by the old arbitrary +20% qualification.
    let (lookahead, extra, short_swing, upper) = match name {
        "phidippus_regius" => (0.32, 0.0, None, 2.4),
        "trochosa_ruricola" => (0.44, 4.0, None, 1.6),
        "latrodectus_occidentalis" => (0.44, 4.0, Some(0.20), 2.4),
        _ => return Err("unknown stride envelope species".into()),
    };
    let trial = GaitTrial {
        forecast: true,
        ..probe.trial
    };
    let low = Probe {
        body_motion: 0.5,
        trial,
        stride: StrideTrial {
            id: "inward-wave",
            lookahead: Some(lookahead),
            extra_threshold: extra,
            curve_ratio: -0.15,
            swing_max: short_swing,
            phase_ticks: 1,
        },
        ..*probe
    };
    let high = Probe {
        stride: StrideTrial {
            id: "wide-envelope-tested",
            lookahead: Some(upper),
            curve_ratio: -0.25,
            swing_max: Some(0.38),
            ..low.stride
        },
        ..low
    };
    // Identical to the successful pure-yaw control used in the R2 sweep.
    let turn = Probe {
        stride: StrideTrial {
            id: "control-h32a",
            curve_ratio: if name == SPECIES[0] { 0.10 } else { 0.15 },
            phase_ticks: 0,
            ..low.stride
        },
        ..low
    };
    Ok((low, high, turn))
}

struct Case {
    stroke_u: Option<f64>,
    evidence: Option<RunEvidence>,
}

impl Case {
    fn passed(&self) -> bool {
        self.evidence.is_some()
    }

    fn mean_stride(&self) -> Option<f64> {
        let legs = &self.evidence.as_ref()?.motion.legs;
        let values: Vec<_> = legs.iter().filter_map(|leg| leg.mean_stride_bl).collect();
        (values.len() == 8).then(|| values.iter().sum::<f64>() / 8.0)
    }
}

fn improves(candidate: &Case, baseline: &Case) -> bool {
    candidate.passed()
        && candidate
            .stroke_u
            .zip(baseline.stroke_u)
            .is_some_and(|(a, b)| a > b + EPS)
        && candidate
            .mean_stride()
            .zip(baseline.mean_stride())
            .is_some_and(|(a, b)| a > b + EPS)
}

fn trace_path(path: &Path, scenario: Scenario, suffix: &str) -> std::path::PathBuf {
    path.join(format!("{}{}.tsv", scenario.name, suffix))
}

fn run_case(
    probe: &Probe<'_>,
    path: &Path,
    scenario: Scenario,
    expected_yaw: Option<f64>,
) -> Result<Case> {
    fs::create_dir_all(path)?;
    rig_metadata(path, probe.rig)?;
    fs::write(
        path.join("stride-trial.txt"),
        format!(
            "{}\nlookahead={:?}\nextra_threshold={}\ncurve_ratio={}\nswing_max={:?}\nphase_ticks={}\npolicy={:?}\n",
            probe.stride.id,
            probe.stride.lookahead,
            probe.stride.extra_threshold,
            probe.stride.curve_ratio,
            probe.stride.swing_max,
            probe.stride.phase_ticks,
            probe.window_policy,
        ),
    )?;
    let stroke_u = if let MotorIntent::Walk { v, omega } = scenario.intent {
        if omega.abs() <= EPS {
            match planned(probe, v) {
                Ok(plan) => {
                    fs::write(
                        path.join(format!("{}-window.tsv", scenario.name)),
                        plan.tsv(),
                    )?;
                    Some(plan.stroke_u())
                }
                Err(e) => {
                    fs::write(
                        path.join(format!("{}-window-error.txt", scenario.name)),
                        e.to_string(),
                    )?;
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };
    let mut trace = BufWriter::new(File::create(trace_path(path, scenario, ""))?);
    let stop_path = trace_path(path, scenario, "-stop-tail");
    let swing_path = trace_path(path, scenario, "-swing-tail");
    let mut stop = BufWriter::new(File::create(&stop_path)?);
    let mut swing = BufWriter::new(File::create(&swing_path)?);
    let mut result = run(probe, scenario, &mut trace, &mut stop, &mut swing);
    stop.flush()?;
    swing.flush()?;
    drop(stop);
    drop(swing);
    for file in [stop_path, swing_path] {
        if fs::metadata(&file)?.len() == 0 {
            fs::remove_file(file)?;
        }
    }
    // Exact angle at 60 Hz, to within one angular tick. The previous
    // screening criterion of 75% is insufficient for 90/180-degree turns.
    if let (Ok(evidence), Some(angle)) = (&result, expected_yaw) {
        let omega = match scenario.intent {
            MotorIntent::Turn { omega } | MotorIntent::Walk { omega, .. } => omega,
            MotorIntent::Stop => 0.0,
        };
        if (evidence.yaw_rad - angle).abs() > omega.abs() * DT + EPS {
            result = Err(format!(
                "turn target {angle:.9} rad, actual {:.9} rad",
                evidence.yaw_rad,
            )
            .into());
        }
    }
    let evidence = match result {
        Ok(value) => {
            writeln!(trace, "S\tPASS\t")?;
            if matches!(scenario.intent, MotorIntent::Walk { .. }) {
                let mut per_leg = BufWriter::new(File::create(
                    path.join(format!("{}-strides.tsv", scenario.name)),
                )?);
                writeln!(
                    per_leg,
                    "leg\ttouchdowns\tmean_stride_bl\tcadence_hz\tstance_fraction"
                )?;
                for leg in &value.motion.legs {
                    writeln!(
                        per_leg,
                        "{}\t{}\t{}\t{}\t{}",
                        leg.name,
                        leg.touchdowns,
                        opt(leg.mean_stride_bl),
                        leg.cadence_hz,
                        leg.stance_fraction,
                    )?;
                }
                per_leg.flush()?;
            }
            Some(value)
        }
        Err(e) => {
            let error = clean(&e.to_string());
            writeln!(trace, "S\tFAIL\t{error}")?;
            eprintln!("{} {}: {error}", probe.rig.scientific_name, path.display());
            None
        }
    };
    trace.flush()?;
    Ok(Case { stroke_u, evidence })
}

fn row(
    table: &mut impl Write,
    label: &str,
    scenario: Scenario,
    case: &Case,
    expected_yaw: Option<f64>,
) -> Result<()> {
    let speed = match scenario.intent {
        MotorIntent::Walk { v, .. } => v / REFERENCE_L,
        _ => 0.0,
    };
    let e = case.evidence.as_ref();
    writeln!(
        table,
        "{label}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        if case.passed() { "PASS" } else { "FAIL" },
        speed,
        opt(case.stroke_u),
        opt(case.mean_stride()),
        opt(e.and_then(|x| x.min_reach)),
        opt(e.and_then(|x| x.min_preview_reach)),
        opt(expected_yaw.map(f64::to_degrees)),
        opt(e.map(|x| x.yaw_rad.to_degrees())),
    )?;
    table.flush()?;
    Ok(())
}

fn copy_case(path: &Path, out: &Path, scenario: &str) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let filename = entry.file_name();
        let name = filename.to_string_lossy();
        if entry.file_type()?.is_file()
            && (name == format!("{scenario}.tsv")
                || name.starts_with(&format!("{scenario}-"))
                || (scenario == "walk" && name == "stride-trial.txt"))
        {
            fs::copy(entry.path(), out.join(filename))?;
        }
    }
    Ok(())
}

fn walk(name: &'static str, speed: f64) -> Scenario {
    Scenario {
        name,
        intent: MotorIntent::Walk {
            v: speed,
            omega: 0.0,
        },
        ticks: 360,
    }
}

fn turn(name: &'static str, angle: f64, speed: f64) -> Scenario {
    Scenario {
        name,
        intent: MotorIntent::Turn {
            omega: speed.copysign(angle),
        },
        ticks: (angle.abs() / (speed * DT)).round() as u64,
    }
}

pub(super) fn advance(
    probe: &Probe<'_>,
    out: &Path,
    name: &str,
    scenarios: &[Scenario],
    moving_yaw: f64,
) -> Result<bool> {
    let directory = out.join("stride-calibration");
    fs::create_dir_all(&directory)?;
    let mut table = BufWriter::new(File::create(directory.join("summary.tsv"))?);
    writeln!(
        table,
        "case\tstatus\tspeed_bl_s\tplanned_stroke_u\tmean_stride_bl\tmin_reach_u\tpreview_reach_u\ttarget_yaw_deg\tactual_yaw_deg"
    )?;
    let (low, high, turn_probe) = endpoints(probe, name)?;
    let MotorIntent::Walk { v: creep_speed, .. } = scenarios[1].intent else {
        return Err("expected creep scenario".into());
    };
    let MotorIntent::Walk { v: walk_speed, .. } = scenarios[2].intent else {
        return Err("expected walk scenario".into());
    };
    let MotorIntent::Turn { omega: yaw } = scenarios[3].intent else {
        return Err("expected stationary yaw scenario".into());
    };
    let low_case = run_case(&low, &directory.join("min-creep"), scenarios[1], None)?;
    row(&mut table, "min-creep", scenarios[1], &low_case, None)?;
    copy_case(&directory.join("min-creep"), out, "creep")?;
    let high_case = run_case(&high, &directory.join("max-tested"), scenarios[2], None)?;
    row(&mut table, "max-tested", scenarios[2], &high_case, None)?;

    let mut selected = "max-tested";
    let mut selected_probe = high;
    let mut best = high_case;
    // Only the salticid saturated the old planning criterion long before
    // the requested amplitude. Try the touchdown-aware geometric ceiling,
    // then at most one midpoint. A rejection is evidence, not a bug and
    // not permission to relax a 3D gate or claim an untested maximum.
    if let Some(base_stroke) = best
        .stroke_u
        .filter(|_| name == SPECIES[0] && best.passed())
    {
        let candidate = Probe {
            window_policy: walk_windows::Policy {
                steady_touchdown: true,
                stroke_cap_u: None,
            },
            ..high
        };
        if let Some(ceiling) = planned(&candidate, walk_speed)
            .ok()
            .map(|p| p.stroke_u())
            .filter(|s| *s > base_stroke + 0.5)
        {
            let larger = run_case(
                &candidate,
                &directory.join("max-touchdown"),
                scenarios[2],
                None,
            )?;
            row(&mut table, "max-touchdown", scenarios[2], &larger, None)?;
            if improves(&larger, &best) {
                selected = "max-touchdown";
                selected_probe = candidate;
                best = larger;
            } else {
                let intermediate = Probe {
                    window_policy: walk_windows::Policy {
                        stroke_cap_u: Some(interpolate(base_stroke, ceiling, 0.5)),
                        ..candidate.window_policy
                    },
                    ..candidate
                };
                let trial = run_case(
                    &intermediate,
                    &directory.join("max-touchdown-mid"),
                    scenarios[2],
                    None,
                )?;
                row(&mut table, "max-touchdown-mid", scenarios[2], &trial, None)?;
                if improves(&trial, &best) {
                    selected = "max-touchdown-mid";
                    selected_probe = intermediate;
                    best = trial;
                }
            }
        }
    }
    copy_case(&directory.join(selected), out, "walk")?;
    let mut passed = low_case.passed() && best.passed();
    if let Some((lo, hi)) = low_case.stroke_u.zip(best.stroke_u).filter(|_| passed) {
        if hi >= lo {
            let envelope = Envelope {
                low,
                high: selected_probe,
                creep_speed,
                walk_speed,
                low_stroke: lo,
                high_stroke: hi,
            };
            let (mid, speed) = envelope.at(0.5)?;
            let scenario = walk("walk", speed);
            let case = run_case(&mid, &directory.join("mid"), scenario, None)?;
            row(&mut table, "mid", scenario, &case, None)?;
            passed &= case.passed();
            fs::write(
                out.join("stride-envelope.tsv"),
                format!(
                    "endpoint\tcase\tspeed_bl_s\tplanned_stroke_u\tmean_stride_bl\tcurve_ratio\tlookahead_s\tphase_ticks\tsteady_touchdown\nmin\tmin-creep\t{}\t{lo}\t{}\t{}\t{}\t{}\t{}\nmax\t{selected}\t{}\t{hi}\t{}\t{}\t{}\t{}\t{}\n",
                    creep_speed / REFERENCE_L,
                    opt(low_case.mean_stride()),
                    low.stride.curve_ratio,
                    opt(low.stride.lookahead),
                    low.stride.phase_ticks,
                    low.window_policy.steady_touchdown,
                    walk_speed / REFERENCE_L,
                    opt(best.mean_stride()),
                    selected_probe.stride.curve_ratio,
                    opt(selected_probe.stride.lookahead),
                    selected_probe.stride.phase_ticks,
                    selected_probe.window_policy.steady_touchdown,
                ),
            )?;
        } else {
            passed = false;
        }
    } else {
        passed = false;
    }
    fs::write(
        directory.join("selected.txt"),
        if passed { selected } else { "REVIEW REQUIRED" },
    )?;

    // H3.3a: independent larger angles and slow arc. No teleportation,
    // no restarting the body during a trial, and no weakened stop preflight.
    let idle = Scenario {
        ticks: 120,
        ..scenarios[0]
    };
    let case = run_case(&turn_probe, &directory.join("idle"), idle, None)?;
    row(&mut table, "idle", idle, &case, None)?;
    copy_case(&directory.join("idle"), out, "idle")?;
    passed &= case.passed();

    for (label, trace, angle) in [
        ("turn-90-cw", "turn-cw", std::f64::consts::FRAC_PI_2),
        ("turn-180-ccw", "turn-ccw", -std::f64::consts::PI),
    ] {
        let scenario = turn(trace, angle, yaw);
        let case = run_case(&turn_probe, &directory.join(label), scenario, Some(angle))?;
        row(&mut table, label, scenario, &case, Some(angle))?;
        copy_case(&directory.join(label), out, trace)?;
        passed &= case.passed();
    }
    for (label, omega) in [("creep-arc-cw", moving_yaw), ("creep-arc-ccw", -moving_yaw)] {
        let scenario = Scenario {
            name: "walk",
            intent: MotorIntent::Walk {
                v: creep_speed,
                omega,
            },
            ticks: 360,
        };
        let angle = omega * DT * scenario.ticks as f64;
        let case = run_case(&turn_probe, &directory.join(label), scenario, Some(angle))?;
        row(&mut table, label, scenario, &case, Some(angle))?;
        passed &= case.passed();
    }
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometric_amplitude_interpolates_without_overshoot() {
        assert!((interpolate(20.0, 80.0, 0.0) - 20.0).abs() < EPS);
        assert!((interpolate(20.0, 80.0, 0.5) - 50.0).abs() < EPS);
        assert!((interpolate(20.0, 80.0, 1.0) - 80.0).abs() < EPS);
    }

    #[test]
    fn stationary_angle_is_quantized_to_at_most_one_tick() {
        let scenario = turn("turn-cw", std::f64::consts::FRAC_PI_2, 0.1);
        let MotorIntent::Turn { omega } = scenario.intent else {
            panic!("expected turn");
        };
        assert!(
            (omega * DT * scenario.ticks as f64 - std::f64::consts::FRAC_PI_2).abs()
                <= omega.abs() * DT
        );
    }
}
