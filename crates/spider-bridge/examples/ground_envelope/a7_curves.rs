//! A7.1: sampled admission of moving arcs on the frozen A6 endpoints.
//! A7.1-R2: preserve distance phase through Walk/Run arcs, retain Creep
//! control. No hidden speed reduction, anchor reset, or continuous claim.
use super::*;

const ARC_ANGLE: f64 = std::f64::consts::PI / 6.0;

#[derive(Clone, Copy)]
struct Trial {
    rate: f64,
    sign: f64,
    exit: bool,
}

fn trials() -> Vec<Trial> {
    let mut result = vec![Trial {
        rate: 0.0,
        sign: 0.0,
        exit: false,
    }];
    for sign in [-1.0, 1.0] {
        for rate in [0.5, 1.0] {
            result.push(Trial {
                rate,
                sign,
                exit: false,
            });
        }
        result.push(Trial {
            rate: 0.5,
            sign,
            exit: true,
        });
    }
    result
}

fn label(pace: &str, trial: Trial) -> String {
    if trial.rate == 0.0 {
        return format!("{pace}-straight");
    }
    format!(
        "{pace}-{}-{}-{}",
        if trial.sign > 0.0 { "cw" } else { "ccw" },
        if trial.rate == 1.0 { "high" } else { "low" },
        if trial.exit { "exit" } else { "stop" }
    )
}

struct Live<'a> {
    probe: Probe<'a>,
    sim: Simulation,
    motor: MotorController,
    prior: Sample,
    stop: TailPreview,
    swing: Option<TailPreview>,
    command: MotorIntent,
    trace: BufWriter<File>,
    proof: BufWriter<File>,
}

impl Live<'_> {
    fn airborne(&self) -> bool {
        self.sim.legs.iter().any(|leg| !leg.has_contact())
    }

    fn settled(&self) -> bool {
        self.sim.rest_ready()
            && self.probe.pose_settled(self.prior.frame.body)
            && self.motor.phase() == MotorPhase::Walking
    }

    // Execute a clone. On rejection the live state and prior Stop remain
    // unchanged; the speculative tail is saved separately for inspection.
    fn tick(&mut self, intent: MotorIntent, phase: &str, directory: &Path) -> Result<()> {
        let mut sim = self.sim.clone();
        let mut motor = self.motor.clone();
        let tick = sim.tick + 1;
        let stopping = intent == MotorIntent::Stop;
        let replay = if stopping {
            Some(&self.stop)
        } else {
            self.swing.as_ref().filter(|plan| {
                self.command == intent && plan.frames.iter().any(|(frame, _, _)| frame.tick == tick)
            })
        };
        if let Some(plan) = replay {
            a2b_stop::apply_edits(&mut sim, &plan.edits, tick)?;
        }
        let frame = motor.step(&mut sim, intent)?;
        if frame.tick != tick || sim.tick != tick {
            return Err("A7 clock mismatch".into());
        }
        if let Some(plan) = replay {
            if !plan
                .frames
                .iter()
                .any(|(expected, _, p)| expected == &frame && *p == motor.phase())
            {
                return Err("A7 certified tail replay mismatch".into());
            }
        }
        let sample = self.probe.sample(&frame, Some(&self.prior.frame))?;
        if !sample.errors.is_empty() {
            record(
                &mut self.trace,
                self.probe.rig,
                &sample,
                &frame,
                intent,
                motor.phase(),
            )?;
            record_planar(&mut self.trace, &self.probe, &frame)?;
            return Err(sample.errors.join(" | ").into());
        }
        let mut stop_proof = None;
        let mut swing_proof = None;
        let keep_swing = !stopping
            && replay.is_some_and(|plan| plan.frames.last().is_some_and(|(f, _, _)| f.tick > tick));
        if !stopping {
            let stop = preview_stop(&self.probe, &sim, &motor, &sample.frame);
            if let Some((at, reason)) = &stop.failure {
                let mut tail = BufWriter::new(File::create(directory.join("walk-stop-tail.tsv"))?);
                record_rejected_preview(
                    &self.probe,
                    &mut tail,
                    &frame,
                    &sample,
                    motor.phase(),
                    intent,
                    &stop,
                )?;
                return Err(format!("Stop reserve {at}: {reason}").into());
            }
            if !keep_swing && sim.legs.iter().any(|leg| leg.mode.is_swing()) {
                let plan = a2b_stop::plan_swing(
                    &self.probe,
                    &sim,
                    &motor,
                    &sample.frame,
                    PreviewMode::Swing {
                        intent,
                        remaining: u64::MAX,
                    },
                );
                if let Some((at, reason)) = &plan.failure {
                    let mut tail =
                        BufWriter::new(File::create(directory.join("walk-swing-tail.tsv"))?);
                    record_rejected_preview(
                        &self.probe,
                        &mut tail,
                        &frame,
                        &sample,
                        motor.phase(),
                        intent,
                        &plan,
                    )?;
                    return Err(format!("swing reserve {at}: {reason}").into());
                }
                swing_proof = Some(plan);
            }
            stop_proof = Some(stop);
        }
        // Write only accepted execution to the proof log. Failed samples
        // can be shown in the trace, but never become the next live state.
        record(
            &mut self.trace,
            self.probe.rig,
            &sample,
            &frame,
            intent,
            motor.phase(),
        )?;
        record_planar(&mut self.trace, &self.probe, &frame)?;
        let reserve = stop_proof.as_ref().map_or(0, |p| p.frames.len());
        let (v, omega) = match intent {
            MotorIntent::Walk { v, omega } => (v, omega),
            MotorIntent::Stop => (0.0, 0.0),
            _ => return Err("unexpected A7 intent".into()),
        };
        writeln!(
            self.proof,
            "{tick}\t{phase}\t{v}\t{omega}\t{}\t{}\t{reserve}",
            sim.body.vel, sim.body.omega
        )?;
        self.sim = sim;
        self.motor = motor;
        self.prior = sample;
        if let Some(stop) = stop_proof {
            self.stop = stop;
        }
        if !keep_swing {
            self.swing = swing_proof;
        }
        self.command = intent;
        Ok(())
    }
}

fn walk_intent(v: f64, omega: f64) -> MotorIntent {
    MotorIntent::Walk { v, omega }
}

fn period(point: &A6Point<'_>) -> u64 {
    (point.cycle_u / (point.speed * DT)).ceil().max(1.0) as u64
}

fn run_case_arc(
    point: &A6Point<'_>,
    pace: &str,
    trial: Trial,
    curve_lead: f64,
    directory: &Path,
) -> Result<bool> {
    fs::create_dir_all(directory)?;
    rig_metadata(directory, point.probe.rig)?;
    let speed = point.speed;
    let period = period(point);
    let cap = (15_f64.to_radians() / (period as f64 * DT)).min(point.sim.body_limits.max_omega);
    let omega = trial.sign * trial.rate * cap;
    let arc_ticks = if omega == 0.0 {
        0
    } else {
        (ARC_ANGLE / (omega.abs() * DT)).ceil() as u64
    };
    // A generous bounded course, not a larger relative reach envelope.
    let extent = 3000.0 + speed * DT * (arc_ticks + 10 * period + 10 * u64::from(CLOCK_HZ)) as f64;
    let probe = Probe {
        world: ContinuousWorld::new(
            Rect::new(Vec2::new(-extent, -extent), Vec2::new(extent, extent))?,
            point.probe.world.envelope(),
        )?,
        ..point.probe
    };
    fs::write(directory.join("stride-trial.txt"), format!("A7.1 moving curve control\nspeed_u_s={speed}\nomega_rad_s={omega}\nclock_hz={CLOCK_HZ}\nexit={}\n", trial.exit))?;
    let mut sim = point.sim.clone();
    let curved_phase = pace != "creep" && trial.rate > 0.0;
    let scheduler = if curved_phase {
        sim.enable_curved_walk_phase(curve_lead)?;
        "distance-phase"
    } else {
        "legacy-control"
    };
    fs::write(
        directory.join("a7-curve-policy.txt"),
        format!("scheduler={scheduler}\nlead={curve_lead}\n"),
    )?;
    let motor = point.motor.clone();
    let initial = sim.initial_frame()?;
    let prior = probe.sample(&initial, None)?;
    let mut trace = BufWriter::new(File::create(directory.join("walk.tsv"))?);
    record(
        &mut trace,
        probe.rig,
        &prior,
        &initial,
        MotorIntent::Stop,
        motor.phase(),
    )?;
    record_planar(&mut trace, &probe, &initial)?;
    let stop = preview_stop(&probe, &sim, &motor, &prior.frame);
    let mut proof = BufWriter::new(File::create(directory.join("a7-ticks.tsv"))?);
    writeln!(
        proof,
        "tick\tphase\trequested_u_s\trequested_omega\tactual_u_s\tactual_omega\tstop_preview_ticks"
    )?;
    let mut live = Live {
        probe,
        sim,
        motor,
        prior,
        stop,
        swing: None,
        command: MotorIntent::Stop,
        trace,
        proof,
    };
    let mut arc_start = 0;
    let mut arc_end = 0;
    let mut stop_start = 0;
    let mut braking = 0;
    let result: Result<()> = (|| {
        if !live.prior.errors.is_empty() || live.stop.failure.is_some() {
            return Err("initial pose/Stop not certified".into());
        }
        let acceleration = (speed / (live.sim.body_limits.max_accel * DT)).ceil() as u64;
        for _ in 0..acceleration + 2 * period {
            live.tick(walk_intent(speed, 0.0), "ENTRY", directory)?;
        }
        for _ in 0..period {
            if live.airborne() {
                break;
            }
            live.tick(walk_intent(speed, 0.0), "ENTRY", directory)?;
        }
        if !live.airborne() || (live.sim.body.vel - speed).abs() > 1e-6 {
            return Err("A7 entry did not reach target during swing".into());
        }
        arc_start = live.sim.tick;
        if omega != 0.0 {
            for _ in 0..arc_ticks.max(3 * period) {
                live.tick(walk_intent(speed, omega), "ARC", directory)?;
            }
            // Both curve exit and Stop begin during real swing; no neutral reset.
            for _ in 0..period {
                if live.airborne() {
                    break;
                }
                live.tick(walk_intent(speed, omega), "ARC", directory)?;
            }
            if !live.airborne() {
                return Err("A7 no swing at arc exit".into());
            }
        }
        arc_end = live.sim.tick;
        if trial.exit {
            for _ in 0..2 * period {
                live.tick(walk_intent(speed, 0.0), "EXIT", directory)?;
            }
            for _ in 0..period {
                if live.airborne() {
                    break;
                }
                live.tick(walk_intent(speed, 0.0), "EXIT", directory)?;
            }
        }
        if !live.airborne() {
            return Err("A7 Stop must be asynchronous".into());
        }
        stop_start = live.sim.tick;
        let allowed =
            (live.sim.body.vel / (live.sim.body_limits.deceleration() * DT)).ceil() as u64 + 1;
        for _ in 0..MAX_STOP_TICKS {
            live.tick(MotorIntent::Stop, "STOP", directory)?;
            if live.sim.body.vel.abs() <= EPS && braking == 0 {
                braking = live.sim.tick - stop_start;
            }
            if live.settled() {
                break;
            }
        }
        if !live.settled() || braking == 0 || braking > allowed {
            return Err("A7 Stop recovery/braking gate".into());
        }
        Ok(())
    })();
    let (status, reason) = match result {
        Ok(()) => ("PASS", String::new()),
        Err(error) => ("FAIL", clean(&error.to_string())),
    };
    if status == "FAIL" {
        writeln!(live.trace, "E\t{}\tA7\t{reason}", live.sim.tick + 1)?;
    }
    writeln!(live.trace, "S\t{status}\t{reason}")?;
    live.trace.flush()?;
    live.proof.flush()?;
    fs::write(directory.join("a7-result.txt"), format!("status={status}\nreason={reason}\nspeed_u_s={speed}\nomega_rad_s={omega}\nperiod_ticks={period}\narc_start={arc_start}\narc_end={arc_end}\nstop_start={stop_start}\nend_tick={}\nbraking_ticks={braking}\nexit={}\n", live.sim.tick, trial.exit))?;
    Ok(status == "PASS")
}

pub(super) fn advance(base: &Probe<'_>, out: &Path, name: &str) -> Result<bool> {
    let (hz, _, _, speeds, _) = targets(name)?;
    let curve_lead: f64 = std::env::var("ARANHAPET_H4_A7_CURVE_LEAD")
        .unwrap_or_else(|_| "1.0".to_owned())
        .parse()?;
    if !(0.0..=1.0).contains(&curve_lead) {
        return Err("A7 curve lead must be in [0, 1]".into());
    }
    fs::write(
        out.join("a7-curve-profile.txt"),
        format!("lead={curve_lead}\n"),
    )?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/gaits/a7");
    let file = root.join(format!("{name}.ron"));
    let library: Vec<Certified> = ron::from_str(&fs::read_to_string(&file)?)?;
    if library.len() != 3 || CLOCK_HZ != hz {
        return Err("invalid A7 frozen library/clock".into());
    }
    validate_run(base, &library[2], name)?;
    let run = &library[2].preset;
    let profile = run.speed_profile.ok_or("missing A7 rate profile")?;
    fs::copy(file, out.join("a7-library.ron"))?;
    fs::write(out.join("a7-profile.txt"), format!("hz={hz}\nbody_length_u={}\naccel_u_s2={}\ndecel_u_s2={}\nmax_foot_speed_u_s={}\nmax_segment_rate_deg_s={}\n", base.rig.body_length_u, run.accel_u_s2, run.decel_u_s2, profile.max_foot_speed_u_s, profile.max_segment_rate_deg_s))?;
    let mut report = BufWriter::new(File::create(out.join("a7-cases.tsv"))?);
    writeln!(report, "case\tpace\tstatus")?;
    let mut all = true;
    for ((cert, pace), speed) in library.iter().zip(PACES).zip(speeds) {
        let p = &cert.preset;
        let rates = p.speed_profile.ok_or("missing A7 endpoint profile")?;
        if p.schema != 3
            || p.pace != pace
            || !equal(p.speed_bl_s, speed)
            || !equal(p.speed_u_s, speed * base.rig.body_length_u)
            || p.species != base.rig.scientific_name
            || !equal(p.accel_u_s2, run.accel_u_s2)
            || !equal(p.decel_u_s2, run.decel_u_s2)
            || !equal(rates.rate_factor, profile.rate_factor)
            || !equal(rates.swing_min_s, profile.swing_min_s)
            || !equal(rates.max_foot_speed_u_s, profile.max_foot_speed_u_s)
            || !equal(rates.max_segment_rate_deg_s, profile.max_segment_rate_deg_s)
            || !sufficient(cert.metrics)
            || !equal(p.hard_reach_u, base.limits.min_reach)
            || !equal(p.hard_gap_u, base.limits.min_gap)
        {
            return Err(format!("incompatible A7 endpoint {pace}").into());
        }
        let point = reconstruct(*base, cert)?;
        for trial in trials() {
            let case = label(pace, trial);
            eprintln!("A7 START {name} {case}");
            let path = out.join("curves").join(&case);
            let passed = run_case_arc(&point, pace, trial, curve_lead, &path)?;
            all &= passed;
            let status = if passed { "PASS" } else { "FAIL" };
            writeln!(report, "{case}\t{pace}\t{status}")?;
            report.flush()?;
            eprintln!("A7 END {name} {case} {status}");
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a7_curve_matrix_has_seven_distinct_trials() {
        let ids: std::collections::BTreeSet<_> =
            trials().into_iter().map(|t| label("run", t)).collect();
        assert_eq!(ids.len(), 7);
        assert!(ids.contains("run-cw-low-exit"));
        assert!(ids.contains("run-ccw-high-stop"));
    }
}
