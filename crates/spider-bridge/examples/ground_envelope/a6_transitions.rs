//! A6 reference executor. All blend trials are speculative; a failed one
//! leaves the prior configuration AND its certified Stop intact.
use super::*;

const PACES: [&str; 3] = ["creep", "walk", "run"];
const STAGES: u32 = 4;
const MAX_ZERO_GAP: u64 = 3;

#[derive(Default)]
struct Stats {
    ticks: u64,
    zero_ticks: u64,
    zero_gap: u64,
    max_zero_gap: u64,
    reserve_stops: u64,
    tracked: u64,
    min_reach: Option<f64>,
}

struct Executor<'a, 'p> {
    state: State,
    probe: &'p Probe<'a>,
    models: Vec<ReachModel>,
    trace: BufWriter<File>,
    log: BufWriter<File>,
    rejected: BufWriter<File>,
    report: BufWriter<File>,
}

impl Executor<'_, '_> {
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
            stats.tracked += u64::from((body.vel - request).abs() <= 0.05 * request + EPS);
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
        let budget = (delta.abs() / (rate * DT)).ceil() as u64 + 2 * period + 60;
        let mut consecutive = 0;
        for _ in 0..budget {
            self.tick(request, stats)?;
            if (self.state.sim.body.vel - request).abs() <= 0.05 * request + EPS {
                consecutive += 1;
                if consecutive >= 6 {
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
        let count = (3 * period + 12).max(120);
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
            for _ in 0..=(2 * period).clamp(60, 360) {
                attempts += 1;
                if self.try_blend(&target.sim, alpha, request, &mut stats)? {
                    accepted += 1;
                    switched = true;
                    current = request;
                    break;
                }
                // Stay on the last certified tuning/command until another
                // contact configuration permits the next interpolation.
                self.tick(current, &mut stats)?;
            }
            if !switched {
                return Err(format!(
                    "A6 {}->{} blend {stage} unavailable",
                    PACES[from], PACES[to]
                )
                .into());
            }
            self.settle_speed(current, period, &mut stats)?;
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

    fn stop_restart(&mut self, point: &A6Point<'_>, pace: usize) -> Result<()> {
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
        for _ in 0..12 {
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
        let mut resumed = Stats::default();
        self.dwell(point, &mut resumed)?;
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
        rejected: BufWriter::new(File::create(directory.join("governor-rejections.tsv"))?),
    };
    // Eulerian path covers all six directed edges in a single live state.
    // No construction of a new body, neutral pose, or fresh tick at a switch.
    let result: Result<()> = (|| {
        let mut startup = Stats::default();
        executor.dwell(&points[0], &mut startup)?;
        executor.stop_restart(&points[0], 0)?;
        let mut visited = [true, false, false];
        for (from, to) in [(0, 1), (1, 2), (2, 0), (0, 2), (2, 1), (1, 0)] {
            executor.transition(points, from, to)?;
            if !visited[to] {
                executor.stop_restart(&points[to], to)?;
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
