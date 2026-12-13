//! A6 reference executor. All blend trials are speculative; a failed one
//! leaves the prior configuration AND its certified Stop intact.
use super::*;
#[path = "a6_restart.rs"]
mod restart;

const PACES: [&str; 3] = ["creep", "walk", "run"];
const STAGES: u32 = 4;
const CLOCK_SCALE: u64 = CLOCK_HZ as u64 / 60;
const MAX_ZERO_GAP: u64 = 3 * CLOCK_SCALE;

fn tracks(actual: f64, request: f64) -> bool {
    let tolerance = if CLOCK_HZ == 60 { 0.05 * request } else { 0.0 };
    (actual - request).abs() <= tolerance + EPS
}

#[derive(Clone, Default)]
struct Stats {
    ticks: u64,
    zero_ticks: u64,
    zero_gap: u64,
    max_zero_gap: u64,
    reserve_stops: u64,
    tracked: u64,
    min_reach: Option<f64>,
}

// File-backed for the live trace; byte buffers for speculative stages.
struct Executor<'a, 'p, W: Write> {
    state: State,
    probe: &'p Probe<'a>,
    models: Vec<ReachModel>,
    trace: W,
    log: W,
    rejected: W,
    report: W,
    proofs: W,
}

#[derive(Clone, Copy)]
struct StagePolicy {
    slot_fraction: f64,
    hold: StageHold,
}

#[derive(Clone, Copy, Debug)]
enum StageHold {
    Immediate,
    OldSwing,
    RenewContacts,
}

impl<'a, 'p, W: Write> Executor<'a, 'p, W> {
    fn record_tick(
        &mut self,
        old: Body,
        request: f64,
        decision: Decision,
        stats: &mut Stats,
    ) -> Result<()> {
        let body = self.state.sim.body;
        let limits = self.state.sim.body_limits;
        let dv = body.vel - old.vel;
        if !body.vel.is_finite()
            || body.vel < -EPS
            || dv > limits.max_accel * DT + EPS
            || -dv > limits.deceleration() * DT + EPS
            || decision.frame.tick != self.state.sim.tick
            || self.state.prior.frame.tick != self.state.sim.tick
            || (body.vel > EPS && self.state.stop.frames.is_empty())
        {
            return Err("A6 integrator/clock/Stop certificate mismatch".into());
        }
        stats.ticks += 1;
        if request > EPS {
            if body.vel <= EPS {
                stats.zero_ticks += 1;
                stats.zero_gap += 1;
                stats.max_zero_gap = stats.max_zero_gap.max(stats.zero_gap);
            } else {
                stats.zero_gap = 0;
            }
            stats.reserve_stops += u64::from(decision.reason == "RESERVE_STOP");
            stats.tracked += u64::from(tracks(body.vel, request));
        }
        if let Some(reach) = self.state.prior.frame.min_reach_margin {
            minimum(&mut stats.min_reach, reach);
        }
        let intent = if decision.command > EPS {
            MotorIntent::Walk {
                v: decision.command,
                omega: 0.0,
            }
        } else {
            MotorIntent::Stop
        };
        record(
            &mut self.trace,
            self.probe.rig,
            &self.state.prior,
            &decision.frame,
            intent,
            self.state.motor.phase(),
        )?;
        record_planar(&mut self.trace, self.probe, &decision.frame)?;
        writeln!(
            self.log,
            "{}\t{request}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.state.sim.tick,
            decision.command,
            body.vel,
            decision.reason,
            self.state.stop.frames.len(),
            decision.rejected,
            opt(stats.min_reach)
        )?;
        self.log.flush()?;
        if request > EPS && stats.max_zero_gap > MAX_ZERO_GAP {
            return Err("A6 repeated involuntary immobility".into());
        }
        Ok(())
    }

    fn tick(&mut self, request: f64, stats: &mut Stats) -> Result<()> {
        let old = self.state.sim.body;
        let decision = if request <= EPS {
            self.state.brake(self.probe, "REQUEST_STOP", 0)?
        } else {
            // Prefer exact speed as in A5; the A3 screen orders fallbacks.
            let exact = self.state.try_walk(self.probe, request, None);
            match exact {
                Ok(trial) => {
                    let screen = screen_contacts(
                        &self.state.sim,
                        &self.models,
                        request,
                        PLANNING_RESERVE,
                        self.probe.limits.min_reach,
                    )?;
                    self.state.accept(trial, request, "TRACK", screen, 0)
                }
                Err(reason) => {
                    writeln!(
                        self.rejected,
                        "EXACT\t{}\t{request}\t{}",
                        self.state.sim.tick + 1,
                        clean(&reason)
                    )?;
                    self.state.step(
                        self.probe,
                        &self.models,
                        request,
                        request,
                        &mut self.rejected,
                    )?
                }
            }
        };
        self.record_tick(old, request, decision, stats)
    }

    fn try_blend(
        &mut self,
        target: &Simulation,
        alpha: f64,
        request: f64,
        stats: &mut Stats,
    ) -> Result<bool> {
        let mut candidate = self.state.sim.clone();
        if let Err(reason) = candidate.blend_walk_from(target, alpha) {
            writeln!(
                self.rejected,
                "BLEND_CONFIG\t{}\t{alpha}\t{request}\t{}",
                self.state.sim.tick,
                clean(&reason)
            )?;
            return Ok(false);
        }
        let screen = screen_contacts(
            &candidate,
            &self.models,
            request,
            PLANNING_RESERVE,
            self.probe.limits.min_reach,
        )?;
        // try_walk takes &self. Swap only the proposed configuration and
        // disable replay of the OLD future swing certificate. Restore both
        // even on Err. The old Stop is never executed under new tuning.
        let original = std::mem::replace(&mut self.state.sim, candidate);
        let previous_swing = self.state.swing.take();
        let result = self.state.try_walk(self.probe, request, None);
        self.state.sim = original;
        self.state.swing = previous_swing;
        match result {
            Ok(trial) => {
                let old = self.state.sim.body;
                let decision = self.state.accept(trial, request, "BLEND", screen, 0);
                self.record_tick(old, request, decision, stats)?;
                Ok(true)
            }
            Err(reason) => {
                writeln!(
                    self.rejected,
                    "BLEND_REJECT\t{}\t{alpha}\t{request}\t{}",
                    self.state.sim.tick,
                    clean(&reason)
                )?;
                self.rejected.flush()?;
                Ok(false)
            }
        }
    }

    // No governor derating inside a speculative handoff. Every committed
    // tick still carries the exact physical, swing and Stop proof.
    fn tick_exact(&mut self, request: f64, reason: &'static str, stats: &mut Stats) -> Result<()> {
        let old = self.state.sim.body;
        let trial = self
            .state
            .try_walk(self.probe, request, None)
            .map_err(|error| format!("tick {}: {error}", self.state.sim.tick + 1))?;
        let screen = screen_contacts(
            &self.state.sim,
            &self.models,
            request,
            PLANNING_RESERVE,
            self.probe.limits.min_reach,
        )?;
        let decision = self.state.accept(trial, request, reason, screen, 0);
        self.record_tick(old, request, decision, stats)
    }

    // A valid next tick is not a viable transition. Prove the first two
    // group handoffs and actual contact renewal at the intermediate speed
    // before committing ANY frame of a blend. The rejected branch never
    // touches live anchors, clocks, state or its previous Stop certificate.
    #[allow(clippy::too_many_arguments)]
    fn stage_trial(
        &self,
        target: &Simulation,
        alpha: f64,
        current: f64,
        request: f64,
        period: u64,
        stats: &Stats,
        policy: StagePolicy,
    ) -> Result<(Executor<'a, 'p, Vec<u8>>, Stats, u64)> {
        let mut branch = Executor {
            state: self.state.clone(),
            probe: self.probe,
            models: self.models.clone(),
            trace: Vec::new(),
            log: Vec::new(),
            rejected: Vec::new(),
            report: Vec::new(),
            proofs: Vec::new(),
        };
        let mut measured = stats.clone();
        // Include pending lifts in the old group, not just airborne feet.
        let handoff_counts = branch
            .state
            .sim
            .legs
            .iter()
            .map(|leg| {
                let old = if !leg.mode.is_swing() {
                    0
                } else if leg.has_contact() {
                    2
                } else {
                    1
                };
                match policy.hold {
                    StageHold::Immediate => None,
                    StageHold::OldSwing => (old > 0).then_some(leg.transition_count + old),
                    StageHold::RenewContacts => Some(leg.transition_count + old + 2),
                }
            })
            .collect::<Vec<_>>();
        branch.state.sim.blend_walk_from(target, alpha)?;
        branch
            .state
            .sim
            .shorten_next_walk_slot(policy.slot_fraction)?;
        branch.state.swing = None;
        let limits = branch.state.sim.body_limits;
        let rate = if request >= current {
            limits.max_accel
        } else {
            limits.deceleration()
        };
        let ramp = ((request - current).abs() / (rate * DT)).ceil() as u64;
        let budget = 6 * period + ramp + 60 * CLOCK_SCALE;
        let mut consecutive = 0;
        let mut steady_counts = Vec::new();
        let mut first_launch = false;
        for i in 0..budget {
            let holding = branch
                .state
                .sim
                .legs
                .iter()
                .zip(&handoff_counts)
                .any(|(leg, count)| count.is_some_and(|n| leg.transition_count < n));
            let command = if holding { current } else { request };
            let before = branch
                .state
                .sim
                .legs
                .iter()
                .map(|leg| leg.mode.is_swing())
                .collect::<Vec<_>>();
            branch.tick_exact(
                command,
                if i == 0 {
                    "BLEND"
                } else if holding {
                    "HANDOFF"
                } else {
                    "TRACK"
                },
                &mut measured,
            )?;
            // The next opposite group still has contacts inherited from the
            // source. Give it an earlier slot too, once only. Its scheduler
            // and all safety gates remain mandatory. Requalify the future
            // swing and Stop on the next tick before committing the branch.
            if !first_launch
                && branch
                    .state
                    .sim
                    .legs
                    .iter()
                    .zip(before)
                    .any(|(leg, was_swing)| !was_swing && leg.mode.is_swing())
            {
                first_launch = true;
                if policy.slot_fraction < 1.0 {
                    branch
                        .state
                        .sim
                        .shorten_next_walk_slot(policy.slot_fraction)?;
                    branch.state.swing = None;
                    consecutive = 0;
                    continue;
                }
            }
            if !holding && tracks(branch.state.sim.body.vel, request) {
                if consecutive == 0 {
                    steady_counts = branch
                        .state
                        .sim
                        .legs
                        .iter()
                        .map(|leg| leg.transition_count)
                        .collect();
                }
                consecutive += 1;
            } else {
                consecutive = 0;
            }
            // Require contact renewal at the new speed itself, not just
            // during the old-speed handoff or acceleration ramp.
            if consecutive >= 6 * CLOCK_SCALE
                && branch
                    .state
                    .sim
                    .legs
                    .iter()
                    .zip(&steady_counts)
                    .all(|(leg, count)| leg.transition_count.saturating_sub(*count) >= 4)
            {
                let steady_start = branch.state.sim.tick - consecutive + 1;
                return Ok((branch, measured, steady_start));
            }
        }
        Err(format!("stage contact renewal timed out after {budget} ticks").into())
    }

    #[allow(clippy::too_many_arguments)]
    fn try_stage(
        &mut self,
        target: &Simulation,
        alpha: f64,
        current: f64,
        request: f64,
        period: u64,
        stats: &mut Stats,
        attempts: &mut u64,
    ) -> Result<bool> {
        let increasing = request > current;
        let fractions = if increasing {
            [0.5, 0.0, 1.0]
        } else {
            [1.0, 0.5, 0.0]
        };
        let holds = if increasing {
            [
                StageHold::OldSwing,
                StageHold::RenewContacts,
                StageHold::Immediate,
            ]
        } else {
            [
                StageHold::Immediate,
                StageHold::OldSwing,
                StageHold::RenewContacts,
            ]
        };
        for hold in holds {
            for slot_fraction in fractions {
                let policy = StagePolicy {
                    slot_fraction,
                    hold,
                };
                *attempts += 1;
                eprintln!("A6 STAGE TRY tick={} alpha={alpha} request={request} slot={slot_fraction} hold={hold:?}", self.state.sim.tick);
                match self.stage_trial(target, alpha, current, request, period, stats, policy) {
                    Ok((branch, measured, steady_start)) => {
                        // Only certified actual frames enter the live replay.
                        // They were generated from the original live state,
                        // not from a new neutral simulation.
                        let start = self.state.sim.tick;
                        let end = branch.state.sim.tick;
                        self.trace.write_all(&branch.trace)?;
                        self.log.write_all(&branch.log)?;
                        self.trace.flush()?;
                        self.log.flush()?;
                        self.state = branch.state;
                        *stats = measured;
                        writeln!(self.proofs, "{start}\t{steady_start}\t{end}\t{alpha}\t{request}\t{slot_fraction}\t{hold:?}")?;
                        self.proofs.flush()?;
                        eprintln!("A6 STAGE PASS {start}->{end} alpha={alpha} request={request} slot={slot_fraction} hold={hold:?}");
                        return Ok(true);
                    }
                    Err(error) => {
                        writeln!(
                            self.rejected,
                            "STAGE_REJECT\t{}\t{alpha}\t{request}\t{slot_fraction}\t{hold:?}\t{}",
                            self.state.sim.tick,
                            clean(&error.to_string())
                        )?;
                        self.rejected.flush()?;
                    }
                }
            }
        }
        Ok(false)
    }

    fn airborne(&self) -> bool {
        self.state.sim.legs.iter().any(|leg| !leg.has_contact())
    }

    fn settle_speed(&mut self, request: f64, period: u64, stats: &mut Stats) -> Result<()> {
        let limits = self.state.sim.body_limits;
        let delta = request - self.state.sim.body.vel;
        let rate = if delta >= 0.0 {
            limits.max_accel
        } else {
            limits.deceleration()
        };
        let budget = (delta.abs() / (rate * DT)).ceil() as u64 + 2 * period + 60 * CLOCK_SCALE;
        let mut consecutive = 0;
        for _ in 0..budget {
            self.tick(request, stats)?;
            if tracks(self.state.sim.body.vel, request) {
                consecutive += 1;
                if consecutive >= 6 * CLOCK_SCALE {
                    return Ok(());
                }
            } else {
                consecutive = 0;
            }
        }
        Err("A6 cannot attain requested speed".into())
    }

    fn dwell(&mut self, point: &A6Point<'_>, stats: &mut Stats) -> Result<()> {
        let period = period_ticks(point);
        self.settle_speed(point.speed, period, stats)?;
        let start = self
            .state
            .sim
            .legs
            .iter()
            .map(|l| l.transition_count)
            .collect::<Vec<_>>();
        let mut steady = Stats::default();
        let count = (3 * period + 12 * CLOCK_SCALE).max(120 * CLOCK_SCALE);
        for _ in 0..count {
            self.tick(point.speed, &mut steady)?;
        }
        if steady.tracked * 100 < steady.ticks * 95
            || steady.zero_ticks > 0
            || steady.reserve_stops * 100 > steady.ticks * 5
            || self
                .state
                .sim
                .legs
                .iter()
                .zip(start)
                .any(|(l, old)| l.transition_count.saturating_sub(old) < 4)
        {
            return Err("A6 endpoint tracking/cycle gate".into());
        }
        stats.ticks += steady.ticks;
        stats.tracked += steady.tracked;
        stats.reserve_stops += steady.reserve_stops;
        stats.max_zero_gap = stats.max_zero_gap.max(steady.max_zero_gap);
        if let Some(reach) = steady.min_reach {
            minimum(&mut stats.min_reach, reach);
        }
        // Switch/Stop requests are deliberately made during a real swing.
        // The wait is bounded by a measured period, not an infinite loop.
        for _ in 0..=period {
            if self.airborne() {
                return Ok(());
            }
            self.tick(point.speed, stats)?;
        }
        Err("A6 no airborne event at endpoint".into())
    }

    fn transition(&mut self, points: &[A6Point<'_>; 3], from: usize, to: usize) -> Result<()> {
        if !self.airborne() {
            return Err("A6 transition did not start asynchronously".into());
        }
        let start = self.state.sim.tick;
        let mut stats = Stats::default();
        let mut accepted = 0_u32;
        let mut attempts = 0_u64;
        let mut current = points[from].speed;
        let target = &points[to];
        let period = period_ticks(&points[from]).max(period_ticks(target));
        for stage in 1..=STAGES {
            // Relative increments yield exactly 1/4, 1/2, 3/4, 1
            // of the ORIGINAL endpoint difference. No moving target.
            let alpha = 1.0 / f64::from(STAGES + 1 - stage);
            let request = points[from].speed
                + (target.speed - points[from].speed) * f64::from(stage) / f64::from(STAGES);
            let mut switched = false;
            let budget = (2 * period).clamp(60 * CLOCK_SCALE, 360 * CLOCK_SCALE);
            // Sample distinct contact phases instead of repeating the same
            // expensive speculative multi-cycle proof at every single tick.
            let wait = if CLOCK_HZ == 60 {
                1
            } else {
                (period / 16).max(1)
            };
            for elapsed in (0..=budget).step_by(wait as usize) {
                let admitted = if CLOCK_HZ == 60 {
                    attempts += 1;
                    self.try_blend(&target.sim, alpha, request, &mut stats)?
                } else {
                    self.try_stage(
                        &target.sim,
                        alpha,
                        current,
                        request,
                        period,
                        &mut stats,
                        &mut attempts,
                    )?
                };
                if admitted {
                    accepted += 1;
                    switched = true;
                    current = request;
                    break;
                }
                // Keep the previous certified tuning on failure. Never use
                // a reserve Stop to force an intermediate geometry through.
                let advance = if CLOCK_HZ == 60 {
                    1
                } else {
                    wait.min(budget - elapsed)
                };
                for _ in 0..advance {
                    if CLOCK_HZ == 60 {
                        self.tick(current, &mut stats)?;
                    } else {
                        self.tick_exact(current, "TRACK", &mut stats)?;
                    }
                }
            }
            if !switched {
                return Err(format!(
                    "A6 {}->{} blend {stage} unavailable",
                    PACES[from], PACES[to]
                )
                .into());
            }
            if CLOCK_HZ == 60 {
                self.settle_speed(current, period, &mut stats)?;
            }
            eprintln!(
                "A6 {}->{} blend {stage}/{STAGES} tick={}",
                PACES[from], PACES[to], self.state.sim.tick
            );
        }
        if stats.reserve_stops * 100 > stats.ticks * 5 || stats.max_zero_gap > MAX_ZERO_GAP {
            return Err("A6 transition relied on repeated reserve stops".into());
        }
        let transition_end = self.state.sim.tick;
        let transition_speed = self.state.sim.body.vel;
        self.dwell(target, &mut stats)?;
        if stats.reserve_stops * 100 > stats.ticks * 5 {
            return Err("A6 endpoint relied on reserve stops".into());
        }
        writeln!(self.report, "TRANSITION\t{}\t{}\t{start}\t{transition_end}\t{accepted}\t{attempts}\t{}\t{transition_speed}\t{}\t{}\t0\tPASS",
            PACES[from], PACES[to], target.speed, stats.max_zero_gap, stats.reserve_stops)?;
        self.report.flush()?;
        Ok(())
    }

    fn stop_restart(
        &mut self,
        point: &A6Point<'_>,
        pace: usize,
        restart_proofs: &mut impl Write,
    ) -> Result<()> {
        if !self.airborne() || self.state.sim.body.vel <= EPS {
            return Err("A6 Stop was not asynchronous".into());
        }
        let start = self.state.sim.tick;
        let initial = self.state.sim.body.vel;
        let allowed =
            (initial / (self.state.sim.body_limits.deceleration() * DT)).ceil() as u64 + 1;
        let mut stats = Stats::default();
        let mut braking = None;
        for _ in 0..=MAX_STOP_TICKS {
            self.tick(0.0, &mut stats)?;
            if self.state.sim.body.vel.abs() <= EPS && braking.is_none() {
                braking = Some(self.state.sim.tick - start);
            }
            if self.state.sim.rest_ready() && self.probe.pose_settled(self.state.prior.frame.body) {
                break;
            }
        }
        let braking = braking.ok_or("A6 body never stopped")?;
        if braking > allowed
            || !self.state.sim.rest_ready()
            || !self.probe.pose_settled(self.state.prior.frame.body)
        {
            return Err("A6 Stop failed to settle within certified limits".into());
        }
        let stopped = self.state.sim.tick;
        let body = self.state.sim.body;
        let anchors = self
            .state
            .sim
            .legs
            .iter()
            .map(|l| (l.foot_world(), l.transition_count))
            .collect::<Vec<_>>();
        for _ in 0..12 * CLOCK_SCALE {
            self.tick(0.0, &mut stats)?;
            if self.state.sim.body != body
                || self
                    .state
                    .sim
                    .legs
                    .iter()
                    .zip(&anchors)
                    .any(|(l, (foot, count))| {
                        l.foot_world().dist(*foot) > EPS || l.transition_count != *count
                    })
            {
                return Err("A6 rest moved an anchor".into());
            }
        }
        let resumed = if CLOCK_HZ == 60 {
            let mut stats = Stats::default();
            self.dwell(point, &mut stats)?;
            stats
        } else {
            restart::certify(self, point, PACES[pace], restart_proofs)?
        };
        if resumed.reserve_stops * 100 > resumed.ticks * 5 {
            return Err("A6 restart relied on repeated reserve stops".into());
        }
        writeln!(
            self.report,
            "STOP_RESTART\t{}\t{}\t{start}\t{stopped}\t0\t0\t{}\t{}\t{}\t{}\t{braking}\tPASS",
            PACES[pace],
            PACES[pace],
            point.speed,
            self.state.sim.body.vel,
            resumed.max_zero_gap,
            resumed.reserve_stops
        )?;
        self.report.flush()?;
        Ok(())
    }
}

fn period_ticks(point: &A6Point<'_>) -> u64 {
    (point.cycle_u / (point.speed * DT)).ceil().max(1.0) as u64
}

pub(super) fn run(points: &[A6Point<'_>; 3], directory: &Path) -> Result<()> {
    let probe = &points[0].probe;
    let mut sim = points[0].sim.clone();
    let motor = points[0].motor.clone();
    let initial = sim.initial_frame()?;
    let prior = probe.sample(&initial, None)?;
    if !prior.errors.is_empty() {
        return Err(prior.errors.join(" | ").into());
    }
    let stop = preview_stop(probe, &sim, &motor, &prior.frame);
    if stop.failure.is_some() {
        return Err("A6 initial Stop not certified".into());
    }
    let mut trace = BufWriter::new(File::create(directory.join("walk.tsv"))?);
    record(
        &mut trace,
        probe.rig,
        &prior,
        &initial,
        MotorIntent::Stop,
        motor.phase(),
    )?;
    record_planar(&mut trace, probe, &initial)?;
    let models = models(probe, &sim)?;
    let mut log = BufWriter::new(File::create(directory.join("governor.tsv"))?);
    writeln!(log, "tick\trequested_u_s\tcommand_u_s\tactual_u_s\treason\tstop_preview_ticks\trejected\tminimum_reach_u")?;
    let mut report = BufWriter::new(File::create(directory.join("a6-transitions.tsv"))?);
    writeln!(report, "kind\tfrom\tto\tstart_tick\tend_tick\taccepted_blends\tattempts\ttarget_u_s\tend_speed_u_s\tmax_zero_gap\treserve_stops\tbraking_ticks\tstatus")?;
    let mut proofs = BufWriter::new(File::create(directory.join("a6-stage-proofs.tsv"))?);
    writeln!(
        proofs,
        "start_tick\tsteady_start_tick\tend_tick\talpha\ttarget_u_s\tslot_fraction\thold"
    )?;
    let mut executor = Executor {
        state: State {
            sim,
            motor,
            prior,
            stop,
            swing: None,
            command: 0.0,
        },
        probe,
        models,
        trace,
        log,
        report,
        proofs,
        rejected: BufWriter::new(File::create(directory.join("governor-rejections.tsv"))?),
    };
    let mut restart_proofs = BufWriter::new(File::create(directory.join("a6-restart-proofs.tsv"))?);
    writeln!(restart_proofs, "pace\tstart_tick\tsteady_start_tick\tend_tick\tgroup\tslot_fraction\tramp_steps\ttarget_u_s")?;
    // Eulerian path covers all six directed edges in a single live state.
    // No construction of a new body, neutral pose, or fresh tick at a switch.
    let result: Result<()> = (|| {
        let mut startup = Stats::default();
        executor.dwell(&points[0], &mut startup)?;
        executor.stop_restart(&points[0], 0, &mut restart_proofs)?;
        let mut visited = [true, false, false];
        for (from, to) in [(0, 1), (1, 2), (2, 0), (0, 2), (2, 1), (1, 0)] {
            executor.transition(points, from, to)?;
            if !visited[to] {
                executor.stop_restart(&points[to], to, &mut restart_proofs)?;
                visited[to] = true;
            }
        }
        // End in a certified Stop, rather than leaving a trace in flight.
        let mut final_stop = Stats::default();
        let start = executor.state.sim.tick;
        let initial = executor.state.sim.body.vel;
        let allowed =
            (initial / (executor.state.sim.body_limits.deceleration() * DT)).ceil() as u64 + 1;
        let mut braking = None;
        for _ in 0..=MAX_STOP_TICKS {
            executor.tick(0.0, &mut final_stop)?;
            if executor.state.sim.body.vel.abs() <= EPS && braking.is_none() {
                braking = Some(executor.state.sim.tick - start);
            }
            if executor.state.sim.rest_ready()
                && probe.pose_settled(executor.state.prior.frame.body)
            {
                let braking = braking.ok_or("missing final brake duration")?;
                if braking > allowed {
                    return Err("final braking exceeded integrator bound".into());
                }
                writeln!(
                    executor.report,
                    "FINAL_STOP\tcreep\tstop\t{start}\t{}\t0\t0\t0\t{}\t0\t0\t{braking}\tPASS",
                    executor.state.sim.tick, executor.state.sim.body.vel
                )?;
                return Ok(());
            }
        }
        Err("A6 final Stop did not settle".into())
    })();
    let (status, detail) = match &result {
        Ok(()) => ("PASS", String::new()),
        Err(e) => ("FAIL", clean(&e.to_string())),
    };
    writeln!(executor.trace, "S\t{status}\t{detail}")?;
    executor.trace.flush()?;
    executor.log.flush()?;
    executor.report.flush()?;
    executor.rejected.flush()?;
    result
}
