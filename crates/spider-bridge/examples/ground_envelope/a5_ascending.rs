//! Isolated ascending Run experiment. No production preset is published.
use super::*;

const SPEEDS: [f64; 3] = [2.4, 3.0, 3.4];
const BASELINE_BRAKE_TICKS: f64 = 5.0;

fn rung_decel(speed_bl: f64, length: f64, scaled: bool) -> f64 {
    let brake_speed = if scaled { speed_bl } else { SPEEDS[0] };
    brake_speed * length / (BASELINE_BRAKE_TICKS * DT)
}

pub(super) fn ascending_run(
    probe: &Probe<'_>,
    out: &Path,
    name: &str,
    scenarios: &[Scenario],
) -> Result<bool> {
    let settings = Settings::load()?;
    let profile = speed_profile(probe)?.ok_or("ascending Run requires expanded profile")?;
    if (profile.rate_factor - 2.0).abs() > EPS
        || (profile.swing_min_s - 4.0 * DT).abs() > EPS
        || (profile.max_foot_speed_u_s - 1800.0).abs() > EPS
        || (profile.max_segment_rate_deg_s - 1440.0).abs() > EPS
        || (DT - 1.0 / 60.0).abs() > EPS
        || (probe.rig.body_length_u - 164.0).abs() > EPS
    {
        return Err("ascending Run requires the frozen expanded A5 profile".into());
    }
    let (_, mut high, _) = endpoints(probe, name)?;
    let MotorIntent::Walk { v: walk_speed, .. } = scenarios[2].intent else {
        return Err("missing Walk speed".into());
    };
    // Same reference stroke as the historical A5 speed calibration.
    let stroke = planned(&high, walk_speed)?.stroke_u();
    // Fixed remains the original experiment. Scaled is a separate control.
    let brake_mode = match std::env::var("ARANHAPET_H4_A5_ASCENDING_BRAKE") {
        Err(std::env::VarError::NotPresent) => "fixed",
        Ok(value) if value == "fixed" => "fixed",
        Ok(value) if value == "scaled" => "scaled",
        _ => return Err("ascending brake mode must be fixed or scaled".into()),
    };
    let scaled = brake_mode == "scaled";
    let baseline_decel = rung_decel(SPEEDS[0], probe.rig.body_length_u, false);
    high.a5_speed = Some(profile);
    high.limits.max_segment_rate_deg_s = profile.max_segment_rate_deg_s;
    let directory = out.join("ascending");
    fs::create_dir_all(&directory)?;
    fs::write(
        directory.join("profile.txt"),
        format!(
            "dt_s={DT}\nbody_length_u={}\nrate_factor={}\nswing_min_s={}\nmax_foot_speed_u_s={}\nmax_segment_rate_deg_s={}\naccel_u_s2={}\nbrake_mode={brake_mode}\nbaseline_decel_u_s2={baseline_decel}\nreference_stroke_u={stroke}\nseed={}\n",
            probe.rig.body_length_u,
            profile.rate_factor,
            profile.swing_min_s,
            profile.max_foot_speed_u_s,
            profile.max_segment_rate_deg_s,
            high.accel,
            settings.seed,
        ),
    )?;
    let mut report = BufWriter::new(File::create(directory.join("points.tsv"))?);
    writeln!(report, "pace\trequested_bl_s\tstatus\tselected\tbaseline_score\tselected_score\tcycle_bl\tall_stance_fraction\tmean_joint_closure_bl\tmin_complete_cycles\tmin_preview_reach_u")?;
    for (index, speed_bl) in SPEEDS.into_iter().enumerate() {
        let path = directory.join(format!("speed-{index:02}"));
        let decel = rung_decel(speed_bl, probe.rig.body_length_u, scaled);
        high.decel = Some(decel);
        fs::create_dir_all(&path)?;
        fs::write(
            path.join("brake.txt"),
            format!("brake_mode={brake_mode}\ndecel_u_s2={decel}\n"),
        )?;
        eprintln!("A5 ascending {name} Run {speed_bl:.2} BL/s brake={brake_mode} decel={decel}");
        // Do not stop at the first failure or overwrite a previous rung.
        let _ = optimize_pace(
            high,
            &path,
            name,
            "run",
            speed_bl * probe.rig.body_length_u,
            stroke,
            settings,
            &mut report,
        )?;
    }
    // Rejected points are valid experimental outcomes, not setup errors.
    // The independent report distinguishes those from incomplete runs.
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a5_ascending_brake_control_keeps_fixed_and_scales_each_rung() {
        for (speed, expected) in SPEEDS.into_iter().zip([4723.2, 5904.0, 6691.2]) {
            assert!((rung_decel(speed, 164.0, false) - 4723.2).abs() < EPS);
            let scaled = rung_decel(speed, 164.0, true);
            assert!((scaled - expected).abs() < EPS);
            assert!((speed * 164.0 / (scaled * DT) - 5.0).abs() < EPS);
        }
    }

    #[test]
    fn a5_ascending_ladder_keeps_control_and_tests_both_targets() {
        assert_eq!(SPEEDS.len(), 3);
        assert!((SPEEDS[0] - 2.4).abs() < EPS);
        assert!((SPEEDS[1] - 3.0).abs() < EPS);
        assert!((SPEEDS[2] - 3.4).abs() < EPS);
        assert!(SPEEDS.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
