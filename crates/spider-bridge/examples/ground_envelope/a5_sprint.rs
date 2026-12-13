//! High-cadence A5 research only: no automatic production admission.
use super::*;

const BRAKE_TICKS: u32 = 5;
const DEFAULT_ACCEL_TIME_S: f64 = 0.20;

fn targets(name: &str) -> Result<(u32, f64, &'static [f64])> {
    match name {
        "phidippus_regius" => Ok((120, 4.0, &[2.4, 3.0, 3.4])),
        "trochosa_ruricola" => Ok((240, 8.0, &[3.0, 6.0, 10.0, 13.8])),
        "latrodectus_occidentalis" => Ok((120, 4.0, &[1.5, 3.0, 4.0, 5.22])),
        _ => Err("unknown sprint species".into()),
    }
}

fn accel_time() -> Result<f64> {
    let time: f64 = match std::env::var("ARANHAPET_H4_A5_ACCEL_TIME_S") {
        Ok(value) => value.parse()?,
        Err(std::env::VarError::NotPresent) => DEFAULT_ACCEL_TIME_S,
        Err(error) => return Err(error.into()),
    };
    if !(0.1..=0.3).contains(&time) {
        return Err("sprint acceleration time must be in 0.1..=0.3 s".into());
    }
    Ok(time)
}

fn rung_profile(name: &str, speed_bl: f64, factor: f64) -> (f64, u32) {
    // 13.8 BL/s at L=164 needs 2263.2 u/s body speed. Even an ideal
    // alternating cubic swing needs peak planar foot speed near 3*v;
    // 7200 u/s leaves little room for elevation, curvature or handoff.
    // This is a new rate hypothesis, NOT a relaxation of geometry gates.
    if name == SPECIES[1] && speed_bl > 10.0 + EPS {
        (10.0, 3)
    } else {
        (factor, 4)
    }
}

pub(super) fn run(
    probe: &Probe<'_>,
    out: &Path,
    name: &str,
    scenarios: &[Scenario],
) -> Result<bool> {
    let (hz, factor, speeds) = targets(name)?;
    if CLOCK_HZ != hz {
        return Err(format!("{name} sprint requires {hz} Hz").into());
    }
    let settings = Settings::load()?;
    let accel_time = accel_time()?;
    let (_, mut high, _) = endpoints(probe, name)?;
    let MotorIntent::Walk { v: walk_speed, .. } = scenarios[2].intent else {
        return Err("missing Walk speed".into());
    };
    let stroke = planned(&high, walk_speed)?.stroke_u();
    let directory = out.join("sprint");
    fs::create_dir_all(&directory)?;
    fs::write(
        directory.join("profile.txt"),
        format!(
            "revision=3\nhz={hz}\ndt_s={DT}\nbody_length_u={}\nbase_rate_factor={factor}\naccel_time_s={accel_time}\nbrake_ticks={BRAKE_TICKS}\nbrake_time_s={}\nrecovery_ticks={RECOVERY_TICKS}\nreference_stroke_u={stroke}\nseed={}\n",
            probe.rig.body_length_u,
            f64::from(BRAKE_TICKS) * DT,
            settings.seed,
        ),
    )?;
    let mut report = BufWriter::new(File::create(directory.join("points.tsv"))?);
    writeln!(report, "pace\trequested_bl_s\tstatus\tselected\tbaseline_score\tselected_score\tcycle_bl\tall_stance_fraction\tmean_joint_closure_bl\tmin_complete_cycles\tmin_preview_reach_u")?;
    let mut final_certified = false;
    for (index, &speed_bl) in speeds.iter().enumerate() {
        let path = directory.join(format!("speed-{index:02}"));
        let speed = speed_bl * probe.rig.body_length_u;
        let (rate_factor, swing_ticks) = rung_profile(name, speed_bl, factor);
        let profile = A5SpeedProfile {
            rate_factor,
            swing_min_s: f64::from(swing_ticks) * DT,
            max_foot_speed_u_s: probe.template.loaded().gait.gait.max_foot_speed * rate_factor,
            max_segment_rate_deg_s: probe.limits.max_segment_rate_deg_s * rate_factor,
        };
        high.a5_speed = Some(profile);
        high.limits.max_segment_rate_deg_s = profile.max_segment_rate_deg_s;
        high.accel = speed / accel_time;
        let decel = speed / (f64::from(BRAKE_TICKS) * DT);
        high.decel = Some(decel);
        fs::create_dir_all(&path)?;
        fs::write(
            path.join("brake.txt"),
            format!(
                "decel_u_s2={decel}\naccel_u_s2={}\naccel_time_s={accel_time}\nrate_factor={rate_factor}\nswing_min_ticks={swing_ticks}\nswing_min_s={}\nmax_foot_speed_u_s={}\nmax_segment_rate_deg_s={}\n",
                high.accel,
                profile.swing_min_s,
                profile.max_foot_speed_u_s,
                profile.max_segment_rate_deg_s,
            ),
        )?;
        eprintln!("A5 sprint {name} {speed_bl:.2} BL/s {hz} Hz {rate_factor}x accel={accel_time}s");
        final_certified = optimize_pace(
            high,
            &path,
            name,
            "run",
            speed,
            stroke,
            settings,
            &mut report,
        )?
        .is_some();
    }
    Ok(final_certified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a5_sprint_targets_and_clock_are_explicit() -> Result<()> {
        for (name, target, expected_hz) in [
            (SPECIES[0], 3.4, 120),
            (SPECIES[1], 13.8, 240),
            (SPECIES[2], 5.22, 120),
        ] {
            let (hz, factor, speeds) = targets(name)?;
            assert_eq!(hz, expected_hz);
            assert!((factor - f64::from(hz) / 30.0).abs() < EPS);
            assert!(speeds.windows(2).all(|p| p[0] < p[1]));
            assert!((speeds.last().ok_or("empty ladder")? - target).abs() < EPS);
            let (rate, swing_ticks) = rung_profile(name, target, factor);
            if name == SPECIES[1] {
                assert!((rate - 10.0).abs() < EPS);
                assert_eq!(swing_ticks, 3);
                assert_eq!(rung_profile(name, 10.0, factor).1, 4);
            } else {
                assert!((rate - factor).abs() < EPS);
                assert_eq!(swing_ticks, 4);
            }
        }
        Ok(())
    }

    #[test]
    fn a5_sprint_acceleration_and_recovery_clock() {
        let (speed, time) = (3.4 * 164.0, DEFAULT_ACCEL_TIME_S);
        let accel = speed / time;
        let steps = (speed / (accel * DT)).ceil();
        assert!((steps * DT - time).abs() <= DT + EPS);
        assert!((RECOVERY_TICKS as f64 * DT - 5.0).abs() < EPS);
    }
}
