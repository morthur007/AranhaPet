//! A3b: reference state governor for straight, nonnegative motion.
//! The existing A2b spatial auditor certifies each transaction. A previous
//! certificate is retained and replayed on Stop or when no Walk is viable.
use super::*;
use spider_core::{
    brake_reach::{BrakeChoice, ReachModel},
    speed_governor::{command_candidates, screen_contacts, DeadlineScreen},
    LegMode,
};

#[path = "a6_transitions.rs"]
mod a6_transitions;

pub(super) struct A6Point<'a> {
    pub(super) probe: Probe<'a>,
    pub(super) sim: Simulation,
    pub(super) motor: MotorController,
    pub(super) speed: f64,
    pub(super) cycle_u: f64,
}

pub(super) fn run_a6(points: &[A6Point<'_>; 3], directory: &Path) -> Result<()> {
    a6_transitions::run(points, directory)
}

const PLANNING_RESERVE: f64 = 10.0;
const MIN_TRACKING: f64 = 0.85;
const MAX_UNREQUESTED_STOP_TICKS: u64 = 3;
const MAX_RESERVE_STOP_FRACTION: f64 = 0.05;

#[derive(Clone)]
struct State {
    sim: Simulation,
    motor: MotorController,
    prior: Sample,
    stop: TailPreview,
    swing: Option<TailPreview>,
    command: f64,
}

#[derive(Clone, Copy)]
enum Resume<'a> {
    Group(&'a str),
    Contact(BrakeChoice),
}

struct WalkTrial {
    sim: Simulation,
    motor: MotorController,
    frame: FrameReport,
    sample: Sample,
    stop: TailPreview,
    swing: Option<TailPreview>,
    keep_swing: bool,
}

struct Decision {
    frame: FrameReport,
    command: f64,
    reason: &'static str,
    screen: Option<DeadlineScreen>,
    rejected: usize,
}

fn valid_sample(
    probe: &Probe<'_>,
    frame: &FrameReport,
    previous: &Frame3D,
) -> std::result::Result<Sample, String> {
    let sample = probe
        .sample(frame, Some(previous))
        .map_err(|e| e.to_string())?;
    if sample.errors.is_empty() {
        Ok(sample)
    } else {
        Err(sample.errors.join(" | "))
    }
}

impl State {
    fn try_walk(
        &self,
        probe: &Probe<'_>,
        command: f64,
        resume: Option<Resume<'_>>,
    ) -> std::result::Result<WalkTrial, String> {
        let mut sim = self.sim.clone();
        let mut motor = self.motor.clone();
        if let Some(resume) = resume {
            match resume {
                Resume::Group(name) => sim.prefer_resume_group(name)?,
                Resume::Contact(choice) => sim.propose_resume_choice(choice)?,
            }
        }
        let tick = sim.tick + 1;
        let intent = MotorIntent::Walk {
            v: command,
            omega: 0.0,
        };
        // A changed command invalidates the old *future* swing schedule,
        // not the already committed trajectory of any airborne leg.
        let replay = self.swing.as_ref().filter(|plan| {
            resume.is_none()
                && (self.command - command).abs() <= EPS
                && plan.frames.iter().any(|(frame, _, _)| frame.tick == tick)
        });
        if let Some(plan) = replay {
            a2b_stop::apply_edits(&mut sim, &plan.edits, tick)?;
        }
        let frame = motor.step(&mut sim, intent)?;
        if frame.tick != tick || sim.tick != tick {
            return Err("governor clock mismatch".into());
        }
        if let Some(plan) = replay {
            if !plan
                .frames
                .iter()
                .any(|(expected, _, phase)| expected == &frame && *phase == motor.phase())
            {
                return Err("governor swing replay mismatch".into());
            }
        }
        let sample = valid_sample(probe, &frame, &self.prior.frame)?;
        let stop = preview_stop(probe, &sim, &motor, &sample.frame);
        if let Some((tick, error)) = &stop.failure {
            return Err(format!("Stop reserve {tick}: {error}"));
        }
        let keep_swing =
            replay.is_some_and(|plan| plan.frames.last().is_some_and(|(f, _, _)| f.tick > tick));
        let swing = if !keep_swing && sim.legs.iter().any(|leg| leg.mode.is_swing()) {
            let mode = PreviewMode::Swing {
                intent,
                remaining: u64::MAX,
            };
            let plan = a2b_stop::plan_swing(probe, &sim, &motor, &sample.frame, mode);
            if let Some((tick, error)) = &plan.failure {
                return Err(format!("swing reserve {tick}: {error}"));
            }
            Some(plan)
        } else {
            None
        };
        Ok(WalkTrial {
            sim,
            motor,
            frame,
            sample,
            stop,
            swing,
            keep_swing,
        })
    }

    fn accept(
        &mut self,
        trial: WalkTrial,
        command: f64,
        reason: &'static str,
        screen: DeadlineScreen,
        rejected: usize,
    ) -> Decision {
        self.sim = trial.sim;
        self.motor = trial.motor;
        self.prior = trial.sample;
        self.stop = trial.stop;
        if !trial.keep_swing {
            self.swing = trial.swing;
        }
        self.command = command;
        Decision {
            frame: trial.frame,
            command,
            reason,
            screen: Some(screen),
            rejected,
        }
    }

    fn brake(
        &mut self,
        probe: &Probe<'_>,
        reason: &'static str,
        rejected: usize,
    ) -> Result<Decision> {
        let mut sim = self.sim.clone();
        let mut motor = self.motor.clone();
        let tick = sim.tick + 1;
        let expected = self
            .stop
            .frames
            .iter()
            .find(|(frame, _, _)| frame.tick == tick);
        if expected.is_some() {
            a2b_stop::apply_edits(&mut sim, &self.stop.edits, tick)?;
        } else if !self.sim.rest_ready()
            || !probe.pose_settled(self.prior.frame.body)
            || self.motor.phase() != MotorPhase::Walking
        {
            return Err("certified Stop exhausted before rest".into());
        }
        let frame = motor.step(&mut sim, MotorIntent::Stop)?;
        if frame.tick != tick || sim.tick != tick {
            return Err("governor Stop clock mismatch".into());
        }
        if let Some((certified, _, phase)) = expected {
            if &frame != certified || motor.phase() != *phase {
                return Err("governor Stop replay mismatch".into());
            }
        }
        let sample = valid_sample(probe, &frame, &self.prior.frame)?;
        if expected.is_none() {
            if !sim.rest_ready() || !probe.pose_settled(sample.frame.body) {
                return Err("settled Stop moved out of rest".into());
            }
            let stop = preview_stop(probe, &sim, &motor, &sample.frame);
            if stop.failure.is_some() {
                return Err("rest does not retain Stop certificate".into());
            }
            self.stop = stop;
        }
        self.sim = sim;
        self.motor = motor;
        self.prior = sample;
        self.swing = None;
        self.command = 0.0;
        Ok(Decision {
            frame,
            command: 0.0,
            reason,
            screen: None,
            rejected,
        })
    }

    fn step(
        &mut self,
        probe: &Probe<'_>,
        models: &[ReachModel],
        cap: f64,
        request: f64,
        log: &mut impl Write,
    ) -> Result<Decision> {
        let values = command_candidates(
            request,
            cap,
            self.sim.body.vel,
            self.sim.body_limits.max_accel * self.sim.dt,
        )?;
        if values.is_empty() {
            return self.brake(probe, "REQUEST_STOP", 0);
        }
        // Compute deadlines before executing a candidate. Prefer commands
        // satisfying the conservative 10 u planning target; if all miss it,
        // allow the spatial authority to evaluate the remaining alternatives.
        // A conservative lower bound below 8 is NOT proof of a collision.
        let mut candidates = Vec::with_capacity(values.len());
        for command in values {
            let screen = screen_contacts(
                &self.sim,
                models,
                command,
                PLANNING_RESERVE,
                probe.limits.min_reach,
            )?;
            candidates.push((command, screen));
        }
        candidates.sort_by(|(a, x), (b, y)| {
            x.nominal_hard_misses
                .cmp(&y.nominal_hard_misses)
                .then(x.planning_misses.cmp(&y.planning_misses))
                .then_with(|| b.total_cmp(a))
        });
        let attempted = candidates.len();
        for (rejected, (command, screen)) in candidates.into_iter().enumerate() {
            match self.try_walk(probe, command, None) {
                Ok(trial) => {
                    let reason = if command < request.min(cap) - EPS {
                        "STATE_LIMIT"
                    } else if request > cap + EPS {
                        "PROFILE_CAP"
                    } else {
                        "TRACK"
                    };
                    return Ok(self.accept(trial, command, reason, screen, rejected));
                }
                Err(error) => writeln!(
                    log,
                    "REJECT\t{}\t{request:.9}\t{command:.9}\t{}",
                    self.sim.tick + 1,
                    clean(&error)
                )?,
            }
        }
        // At rest, different positive speeds may share the first saturated
        // body update and the same bad contact schedule. Try a different
        // admissible schedule, not another identical rejected trajectory.
        if self.motor.phase() == MotorPhase::Walking && self.sim.resume_eligible() {
            let mut rejected = attempted;
            let upper = request.min(cap);
            let dv = self.sim.body_limits.max_accel * self.sim.dt;
            let creep = upper.min(dv);
            // Prefer an ordinary tetrad. Keep the nominal fast command
            // first, then allow a genuine low-speed first contact.
            let groups = self
                .sim
                .gait
                .groups
                .iter()
                .map(|g| g.name.clone())
                .collect::<Vec<_>>();
            for command in [upper, creep] {
                for group in &groups {
                    match self.try_walk(probe, command, Some(Resume::Group(group))) {
                        Ok(trial) => {
                            let screen = screen_contacts(
                                &self.sim,
                                models,
                                command,
                                PLANNING_RESERVE,
                                probe.limits.min_reach,
                            )?;
                            writeln!(
                                log,
                                "RESUME_GROUP\t{}\t{request:.9}\t{command:.9}\t{group}",
                                self.sim.tick + 1
                            )?;
                            return Ok(self.accept(
                                trial,
                                command,
                                "RESUME_GROUP",
                                screen,
                                rejected,
                            ));
                        }
                        Err(error) => {
                            rejected += 1;
                            writeln!(
                                log,
                                "REJECT_RESUME_GROUP\t{}\t{request:.9}\t{command:.9}\t{group}: {}",
                                self.sim.tick + 1,
                                clean(&error)
                            )?;
                        }
                    }
                }
            }
            // If neither whole group can leave, repair a single contact.
            // Rank by posterior displacement in body coordinates. Never
            // erase the actual pose or move an anchored foot by assignment.
            let forward = Vec2::from_angle(self.sim.body.heading);
            let mut order = (0..self.sim.legs.len()).collect::<Vec<_>>();
            let deficit = |i: usize| {
                let leg = &self.sim.legs[i];
                (leg.home_world(self.sim.body.pos, self.sim.body.heading) - leg.foot_world())
                    .dot(forward)
            };
            order.sort_by(|a, b| deficit(*b).total_cmp(&deficit(*a)).then(a.cmp(b)));
            let u = 0.02 * probe.rig.body_length_u;
            // A small but real positive body command; no stationary
            // preparation loophole in the distance or tracking gates.
            let command = creep.min(0.05 * probe.rig.body_length_u);
            for (fraction, offset_x, offset_y, curve_y) in [
                (0.5, 0.0, 1.0, 1.0),
                (0.75, 1.0, 1.0, 1.0),
                (1.0, 0.0, 0.0, 0.0),
                (0.75, 2.0, 2.0, 1.0),
                (0.5, 0.0, -1.0, 0.0),
                (1.0, 3.0, 2.0, 2.0),
            ] {
                for &index in &order {
                    let leg = &self.sim.legs[index];
                    let side = leg.config.hip_local.y.signum();
                    let choice = BrakeChoice {
                        index,
                        fraction,
                        offset_local: Vec2::new(offset_x * u, offset_y * u * side),
                        curve_local: Vec2::new(0.0, curve_y * u * side),
                        height_scale: 0.75,
                        duration_scale: 1.0,
                    };
                    match self.try_walk(probe, command, Some(Resume::Contact(choice))) {
                        Ok(trial) => {
                            let screen = screen_contacts(
                                &self.sim,
                                models,
                                command,
                                PLANNING_RESERVE,
                                probe.limits.min_reach,
                            )?;
                            writeln!(
                                log,
                                "RESUME_CONTACT\t{}\t{request:.9}\t{command:.9}\t{}",
                                self.sim.tick + 1,
                                leg.config.name
                            )?;
                            return Ok(self.accept(
                                trial,
                                command,
                                "RESUME_CONTACT",
                                screen,
                                rejected,
                            ));
                        }
                        Err(error) => {
                            rejected += 1;
                            writeln!(
                                log,
                                "REJECT_RESUME_CONTACT\t{}\t{request:.9}\t{command:.9}\t{}: {}",
                                self.sim.tick + 1,
                                leg.config.name,
                                clean(&error)
                            )?;
                        }
                    }
                }
            }
            return self.brake(probe, "RESERVE_STOP", rejected);
        }
        // No discontinuous velocity write, no freeze, no uncertified step.
        // Keep the previous Stop proof and execute its exact next event.
        self.brake(probe, "RESERVE_STOP", attempted)
    }
}

fn models(probe: &Probe<'_>, sim: &Simulation) -> Result<Vec<ReachModel>> {
    sim.legs
        .iter()
        .map(|leg| {
            let rig = probe
                .rig
                .legs
                .iter()
                .find(|l| l.name == leg.config.name)
                .ok_or("missing governor anatomical leg")?;
            let angle = (3.5 * probe.body_motion).to_radians();
            let root_motion = 2.0 * rig.root.len() * (angle * 0.5).sin();
            let bob = probe.body_motion * probe.rig.body_length_u * 0.01;
            Ok(ReachModel::new(
                rig.root,
                probe.rig.height,
                rig.anatomy,
                root_motion,
                bob,
            )?)
        })
        .collect()
}

#[derive(Default)]
struct Metrics {
    active_ticks: u64,
    tracked_ticks: u64,
    state_limits: u64,
    reserve_stops: u64,
    planning_misses: u64,
    rejected: usize,
    longest_zero_gap: u64,
    zero_velocity_ticks: u64,
    actual_travel: f64,
    reference_travel: f64,
    max_speed: f64,
    minimum_margin: f64,
}

fn experiment(
    probe: &Probe<'_>,
    directory: &Path,
    cap: f64,
    walk_speed: f64,
    run_speed: f64,
    trace: &mut impl Write,
    phase_config: Option<spider_core::walk_phase::WalkPhaseConfig>,
) -> Result<Metrics> {
    let segments = [
        ("fast-start", run_speed, 240_u64, true),
        ("downshift", walk_speed, 180, true),
        ("upshift", run_speed, 240, true),
        ("async-stop", 0.0, 12, false),
        ("restart", run_speed, 300, true),
        ("final-stop", 0.0, 12, false),
    ];
    // This experiment measures contact feasibility on straight ground.
    // Budget the runway for every allowed transition wait and its Stop
    // forecast. Each sampled foot/segment stays inside the same envelope.
    let horizon = segments
        .iter()
        .map(|(_, _, ticks, _)| ticks + 300)
        .sum::<u64>()
        + MAX_STOP_TICKS as u64;
    let screen = probe.world.screen();
    let envelope = probe.world.envelope();
    let world = ContinuousWorld::new(
        Rect::new(
            screen.min,
            Vec2::new(
                screen
                    .max
                    .x
                    .max(cap * DT * horizon as f64 + envelope.margin()),
                screen.max.y,
            ),
        )?,
        envelope,
    )?;
    let probe = &Probe { world, ..*probe };
    let (mut sim, motor) = probe.simulation()?;
    let plan = probe
        .walk_plan(&sim, MotorIntent::Walk { v: cap, omega: 0.0 })?
        .ok_or("missing A3b fast plan")?;
    fs::write(directory.join("walk-window.tsv"), plan.tsv())?;
    plan.apply(&mut sim)?;
    let mut phase_report = if let Some(config) = phase_config {
        sim.enable_walk_phase(config)?;
        let mut report = BufWriter::new(File::create(directory.join("distance-phase.tsv"))?);
        writeln!(
            report,
            "tick\tcycle_phase\tactive_group\tsupports\tstop_preview_ticks"
        )?;
        Some(report)
    } else {
        None
    };
    let initial = sim.initial_frame()?;
    let prior = probe.sample(&initial, None)?;
    if !prior.errors.is_empty() {
        return Err(prior.errors.join(" | ").into());
    }
    record(
        trace,
        probe.rig,
        &prior,
        &initial,
        MotorIntent::Stop,
        motor.phase(),
    )?;
    record_planar(trace, probe, &initial)?;
    let stop = preview_stop(probe, &sim, &motor, &prior.frame);
    if stop.failure.is_some() {
        return Err("initial Stop not certified".into());
    }
    let models = models(probe, &sim)?;
    let mut state = State {
        sim,
        motor,
        prior,
        stop,
        swing: None,
        command: 0.0,
    };
    let mut reference = state.sim.body;
    let mut log = BufWriter::new(File::create(directory.join("governor.tsv"))?);
    let mut rejected_log = BufWriter::new(File::create(directory.join("governor-rejections.tsv"))?);
    writeln!(log, "tick\tsegment\trequested_u_s\tcap_u_s\tcommand_u_s\tactual_u_s\treason\tplanning_margin_u\tnominal_margin_u\tplanning_misses\tlatest_block_ticks\tfirst_planning_limit_tick\trejected")?;
    let mut metrics = Metrics {
        minimum_margin: f64::INFINITY,
        ..Metrics::default()
    };
    let mut zero_gap = 0_u64;
    // Command changes at observed airborne events, not just scheduled ticks.
    // The fast A3a placement window is fixed for this experiment; no claim
    // of certified interpolation between the two A3a profile configurations.
    let mut first_stop_group = None;
    let mut stage_report = BufWriter::new(File::create(directory.join("governor-segments.tsv"))?);
    writeln!(stage_report, "segment\tstart_tick\tend_tick\tend_group\tactual_travel_u\treference_travel_u\tsteady_tracked\tsteady_ticks\tstatus\tbraking_ticks")?;
    let mut quality_failures = Vec::new();
    for (name, request, minimum_ticks, airborne_end) in segments {
        let start_tick = state.sim.tick;
        let mut rest_ticks = 0_u64;
        let mut completed = false;
        let mut stage_steady = 0_u64;
        let mut stage_tracked = 0_u64;
        let mut stage_actual = 0.0;
        let mut stage_reference = 0.0;
        let mut braking_ticks = 0_u64;
        for age in 0..minimum_ticks + 300 {
            let old = state.sim.body;
            let old_ref = reference;
            reference
                .update(request.min(cap), 0.0, state.sim.dt, state.sim.body_limits)
                .map_err(|e| format!("reference body: {e:?}"))?;
            let decision = state.step(probe, &models, cap, request, &mut rejected_log)?;
            let actual = state.sim.body;
            if let Some(report) = &mut phase_report {
                let phase = state
                    .sim
                    .walk_phase_cycles()
                    .ok_or("missing active phase clock")?;
                let group = decision.frame.active_group.as_deref().unwrap_or("-");
                let supports = state
                    .sim
                    .legs
                    .iter()
                    .filter(|leg| leg.has_contact())
                    .count();
                let stop_ticks = state
                    .stop
                    .frames
                    .iter()
                    .filter(|(frame, _, _)| frame.tick > state.sim.tick)
                    .count();
                writeln!(
                    report,
                    "{}\t{phase:.12}\t{group}\t{supports}\t{stop_ticks}",
                    state.sim.tick
                )?;
            }
            let dv = actual.vel - old.vel;
            let limits = state.sim.body_limits;
            if dv > limits.max_accel * DT + EPS
                || -dv > limits.deceleration() * DT + EPS
                || actual.vel < -EPS
                || actual.vel > cap + EPS
            {
                return Err("governor violated body integration bounds".into());
            }
            let applied = if decision.command > EPS {
                MotorIntent::Walk {
                    v: decision.command,
                    omega: 0.0,
                }
            } else {
                MotorIntent::Stop
            };
            record(
                trace,
                probe.rig,
                &state.prior,
                &decision.frame,
                applied,
                state.motor.phase(),
            )?;
            record_planar(trace, probe, &decision.frame)?;
            let screen = decision.screen;
            writeln!(
                log,
                "{}\t{name}\t{request:.9}\t{cap:.9}\t{:.9}\t{:.9}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                state.sim.tick,
                decision.command,
                actual.vel,
                decision.reason,
                opt(screen.map(|s| s.minimum_conservative_margin)),
                opt(screen.map(|s| s.minimum_nominal_margin)),
                screen.map_or(0, |s| s.planning_misses),
                screen.map_or(0, |s| s.maximum_wait_ticks),
                screen
                    .and_then(|s| s.earliest_planning_limit_tick)
                    .map_or_else(|| "-".into(), |v| v.to_string()),
                decision.rejected
            )?;
            metrics.rejected += decision.rejected;
            metrics.planning_misses += u64::from(screen.is_some_and(|s| s.planning_misses > 0));
            metrics.state_limits += u64::from(
                request > EPS
                    && decision.command > EPS
                    && decision.command < request.min(cap) - EPS,
            );
            metrics.reserve_stops += u64::from(decision.reason == "RESERVE_STOP");
            metrics.max_speed = metrics.max_speed.max(actual.vel);
            if let Some(margin) = state.prior.frame.min_reach_margin {
                metrics.minimum_margin = metrics.minimum_margin.min(margin);
            }
            if request > EPS {
                metrics.active_ticks += 1;
                let actual_ds = actual.pos.dist(old.pos);
                let reference_ds = reference.pos.dist(old_ref.pos);
                metrics.actual_travel += actual_ds;
                metrics.reference_travel += reference_ds;
                stage_actual += actual_ds;
                stage_reference += reference_ds;
                let tracked = (actual.vel - request.min(cap)).abs() <= 0.05 * request.min(cap);
                metrics.tracked_ticks += u64::from(tracked);
                // Ignore the acceleration transient only in the tracking
                // count, not in the distance or stall metrics.
                if age >= 90 {
                    stage_steady += 1;
                    stage_tracked += u64::from(tracked);
                }
                metrics.zero_velocity_ticks += u64::from(actual.vel <= EPS);
                zero_gap = if actual.vel <= EPS { zero_gap + 1 } else { 0 };
                metrics.longest_zero_gap = metrics.longest_zero_gap.max(zero_gap);
                // This is already a hard quality failure. Repeating the
                // exact same rest state for hundreds of ticks adds no evidence.
                if zero_gap > MAX_UNREQUESTED_STOP_TICKS {
                    break;
                }
                let active = state.sim.legs.iter().find(
                    |leg| matches!(leg.mode, LegMode::Swing { elapsed, .. } if elapsed >= 0.0),
                );
                let different_group = name != "restart"
                    || active
                        .is_some_and(|leg| first_stop_group.as_ref() != Some(&leg.config.group));
                if age + 1 >= minimum_ticks
                    && (!airborne_end || active.is_some())
                    && different_group
                {
                    if name == "upshift" {
                        first_stop_group = active.map(|leg| leg.config.group.clone());
                    }
                    completed = true;
                    break;
                }
            } else {
                stage_actual += actual.pos.dist(old.pos);
                stage_reference += reference.pos.dist(old_ref.pos);
                braking_ticks += u64::from(old.vel > EPS);
                zero_gap = 0;
                if state.sim.rest_ready() && probe.pose_settled(state.prior.frame.body) {
                    rest_ticks += 1;
                    if rest_ticks >= minimum_ticks {
                        completed = true;
                        break;
                    }
                } else {
                    rest_ticks = 0;
                }
            }
        }
        log.flush()?;
        rejected_log.flush()?;
        let tracking_ok = request <= EPS
            || (stage_reference > EPS
                && stage_actual >= MIN_TRACKING * stage_reference
                && stage_steady > 0
                && stage_tracked * 2 >= stage_steady);
        let end_group = state
            .sim
            .turn_entry()
            .active_group
            .unwrap_or_else(|| "-".into());
        writeln!(stage_report, "{name}\t{start_tick}\t{}\t{end_group}\t{stage_actual}\t{stage_reference}\t{stage_tracked}\t{stage_steady}\t{}\t{}", state.sim.tick, if completed && tracking_ok { "PASS" } else { "FAIL" }, braking_ticks)?;
        stage_report.flush()?;
        if !completed {
            return Err(format!(
                "{name}: transition did not complete from tick {start_tick}; zero_gap={zero_gap}"
            )
            .into());
        }
        if !tracking_ok {
            quality_failures.push(format!("{name}: inadequate command tracking, distance={stage_actual}/{stage_reference}, steady ticks={stage_tracked}/{stage_steady}"));
        }
    }
    if !quality_failures.is_empty() {
        return Err(quality_failures.join(" | ").into());
    }
    if !metrics.minimum_margin.is_finite()
        || metrics.longest_zero_gap > MAX_UNREQUESTED_STOP_TICKS
        || metrics.zero_velocity_ticks * 100 > metrics.active_ticks
        || metrics.reserve_stops as f64 > MAX_RESERVE_STOP_FRACTION * metrics.active_ticks as f64
        || metrics.reference_travel <= EPS
        || metrics.actual_travel < MIN_TRACKING * metrics.reference_travel
        || metrics.minimum_margin < probe.limits.min_reach
    {
        return Err(format!("governor quality gate: travel={}/{}, zero_gap={}, zero_ticks={}, reserve_stops={}/{}, reach={}", metrics.actual_travel, metrics.reference_travel, metrics.longest_zero_gap, metrics.zero_velocity_ticks, metrics.reserve_stops, metrics.active_ticks, metrics.minimum_margin).into());
    }
    Ok(metrics)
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
    let base_stroke = planned(&high, walk_speed)?.stroke_u();
    // Exact A3a Fedora fast points, not interpolated presets. Check the
    // resulting stroke so a changed anatomy/config cannot silently reuse them.
    let (cap_bl, expected_stroke, short) = match name {
        "phidippus_regius" => (0.7425, 45.48761434067151, true),
        "trochosa_ruricola" => (1.22, 92.848, true),
        "latrodectus_occidentalis" => (0.45, 92.848, false),
        _ => return Err("unknown A3a reference species".into()),
    };
    let cap = (cap_bl * probe.rig.body_length_u).min(run_speed);
    let mut variant = Probe {
        window_policy: walk_windows::Policy {
            stroke_cap_u: (name != SPECIES[0]).then_some(base_stroke),
            steady_touchdown: short || name == SPECIES[0],
        },
        ..high
    };
    if short {
        variant.stride.phase_ticks = 0;
        variant.stride.curve_ratio = 0.0;
        variant.stride.swing_max = Some(0.18);
    }
    variant = paced(variant, base_stroke, cap, true);
    variant
        .cadence
        .as_mut()
        .ok_or("missing governor cadence")?
        .planning_reach = Some(PLANNING_RESERVE);
    if (planned(&variant, cap)?.stroke_u() - expected_stroke).abs() > 1e-6
        || !a2b_stop::enabled(&variant)
    {
        return Err("A3a reference plan mismatch or A2b not enabled".into());
    }
    let calibration = out.join("stride-calibration");
    let attempts = calibration.join("a3b-acceleration-attempts");
    fs::create_dir_all(&attempts)?;
    let original_accel = variant.accel;
    // Kinematic responsiveness hypothesis, not a measured force/mass law.
    // The current integrator has one symmetric acceleration limit; every
    // candidate changes both acceleration and braking and must requalify.
    let responsive = original_accel.max(cap / 0.4);
    let mut accelerations = Vec::new();
    for accel in [
        responsive,
        (original_accel + responsive) * 0.5,
        original_accel,
    ] {
        if !accelerations
            .iter()
            .any(|old: &f64| (*old - accel).abs() <= EPS)
        {
            accelerations.push(accel);
        }
    }
    let mut report = BufWriter::new(File::create(out.join("a3b-acceleration.tsv"))?);
    writeln!(
        report,
        "candidate\taccel_bl_s2\tstop_time_s\tstop_distance_bl\tstatus\tselected\treason"
    )?;
    let phase_config = variant.distance_phase(expected_stroke);
    if let Some(config) = phase_config {
        fs::write(
            out.join("distance-phase-config.txt"),
            format!("{config:#?}\n"),
        )?;
    }
    let mut selected = None;
    for (index, &accel) in accelerations.iter().enumerate() {
        let trial_probe = Probe { accel, ..variant };
        if (planned(&trial_probe, cap)?.stroke_u() - expected_stroke).abs() > 1e-6 {
            return Err("acceleration candidate changed the A3a contact window".into());
        }
        let path = attempts.join(format!("accel-{index}"));
        fs::create_dir_all(&path)?;
        rig_metadata(&path, probe.rig)?;
        let mut trace = BufWriter::new(File::create(path.join("walk.tsv"))?);
        let result = experiment(
            &trial_probe,
            &path,
            cap,
            walk_speed,
            run_speed,
            &mut trace,
            phase_config,
        );
        let (status, detail) = match result {
            Ok(m) => ("PASS", format!("active_ticks={}\ntracked_ticks={}\nstate_limits={}\nreserve_stops={}\nplanning_miss_ticks={}\nrejected_candidates={}\nlongest_zero_gap_ticks={}\nzero_velocity_ticks={}\ntracking_distance_ratio={}\npeak_bl_s={}\nmin_reach_u={}\n", m.active_ticks, m.tracked_ticks, m.state_limits, m.reserve_stops, m.planning_misses, m.rejected, m.longest_zero_gap, m.zero_velocity_ticks, m.actual_travel / m.reference_travel, m.max_speed / probe.rig.body_length_u, m.minimum_margin)),
            Err(error) => ("FAIL", format!("reason={}\n", clean(&error.to_string()))),
        };
        writeln!(trace, "S\t{status}\t{}", clean(&detail))?;
        trace.flush()?;
        drop(trace);
        let decel = trial_probe.decel.unwrap_or(accel);
        let stop_distance = spider_core::brake_reach::stop_distance(cap, decel, DT)?;
        let stop_time = (cap / (decel * DT)).ceil() * DT;
        let take = status == "PASS" || index + 1 == accelerations.len();
        writeln!(
            report,
            "{index}\t{}\t{stop_time}\t{}\t{status}\t{}\t{}",
            accel / probe.rig.body_length_u,
            stop_distance / probe.rig.body_length_u,
            if take && status == "PASS" {
                "yes"
            } else {
                "no"
            },
            clean(&detail),
        )?;
        report.flush()?;
        if take {
            selected = Some((path, status, detail, accel, stop_time, stop_distance));
            break;
        }
    }
    let (selected_path, status, detail, accel, stop_time, stop_distance) =
        selected.ok_or("no acceleration candidate executed")?;
    let path = calibration.join("a3b-transitions");
    fs::rename(selected_path, &path)?;
    fs::write(out.join("a3b-governor.txt"), format!("species={name}\nstatus={status}\nrequested_run_bl_s={}\ncap_bl_s={}\nfixed_fast_window=true\naccel_bl_s2={}\noriginal_accel_bl_s2={}\nstop_time_s={stop_time}\nstop_distance_bl={}\n{detail}", run_speed / probe.rig.body_length_u, cap / probe.rig.body_length_u, accel / probe.rig.body_length_u, original_accel / probe.rig.body_length_u, stop_distance / probe.rig.body_length_u))?;
    fs::write(
        calibration.join("selected.txt"),
        if status == "PASS" {
            "a3b-transitions"
        } else {
            "REVIEW_REQUIRED"
        },
    )?;
    fs::write(calibration.join("summary.tsv"), format!("case\tstatus\tspeed_bl_s\tplanned_stroke_u\tmean_stride_bl\tmin_reach_u\tpreview_reach_u\ttarget_yaw_deg\tactual_yaw_deg\na3b-transitions\t{status}\t{}\t{expected_stroke}\t-\t-\t-\t-\t-\n", cap / probe.rig.body_length_u))?;
    copy_case(&path, out, "walk")?;
    Ok(status == "PASS")
}
