//! R5: restart from the actual stopped contacts, not the neutral A5 pose.
use super::*;

#[derive(Clone, Copy)]
struct Policy {
    group: Option<&'static str>,
    slot_fraction: f64,
    ramp_steps: u32,
}

// These are requested startup commands, not governor fallbacks. The shortest
// (direct Run) policy is tried first. A staged entry may take longer than A5's
// neutral-pose acceleration; its measured duration is published in the proof.
fn ramp_fraction(steps: u32, stage: u32) -> f64 {
    if steps == 2 && stage == 1 {
        0.25
    } else {
        f64::from(stage) / f64::from(steps)
    }
}

fn trial<'a, 'p, W: Write>(
    live: &Executor<'a, 'p, W>,
    point: &A6Point<'_>,
    policy: Policy,
) -> Result<(Executor<'a, 'p, Vec<u8>>, Stats, u64)> {
    let mut branch = Executor {
        state: live.state.clone(),
        probe: live.probe,
        models: live.models.clone(),
        trace: Vec::new(),
        log: Vec::new(),
        rejected: Vec::new(),
        report: Vec::new(),
        proofs: Vec::new(),
    };
    // The first group must be chosen while all eight feet are still planted.
    // No path, anchor, body position, or transition count is reset.
    if let Some(group) = policy.group {
        branch.state.sim.prefer_resume_group(group)?;
        branch.state.swing = None;
    }
    let mut stats = Stats::default();
    let mut current = 0.0;
    let mut final_steady_start = None;
    for stage in 1..=policy.ramp_steps {
        let request = point.speed * ramp_fraction(policy.ramp_steps, stage);
        let final_stage = stage == policy.ramp_steps;
        let period = (point.cycle_u / (request * DT)).ceil().max(1.0) as u64;
        let min_steady = if final_stage {
            (3 * period + 12 * CLOCK_SCALE).max(120 * CLOCK_SCALE) + 6 * CLOCK_SCALE
        } else {
            6 * CLOCK_SCALE
        };
        let min_changes = if final_stage { 4 } else { 2 };
        let ramp =
            ((request - current) / (branch.state.sim.body_limits.max_accel * DT)).ceil() as u64;
        let budget = min_steady + 6 * period + ramp + 60 * CLOCK_SCALE;
        // When changing the requested speed, finish the active/pending swing
        // inherited from the preceding ramp stage under its existing command.
        let inherited = branch
            .state
            .sim
            .legs
            .iter()
            .map(|leg| {
                let changes = if !leg.mode.is_swing() {
                    0
                } else if leg.has_contact() {
                    2
                } else {
                    1
                };
                leg.transition_count + changes
            })
            .collect::<Vec<_>>();
        let mut consecutive = 0_u64;
        let mut steady_counts = Vec::new();
        let mut first_launch = false;
        let mut completed = false;
        for _ in 0..budget {
            let holding = branch
                .state
                .sim
                .legs
                .iter()
                .zip(&inherited)
                .any(|(leg, count)| leg.transition_count < *count);
            let command = if holding { current } else { request };
            let before = branch
                .state
                .sim
                .legs
                .iter()
                .map(|leg| leg.mode.is_swing())
                .collect::<Vec<_>>();
            // Every tick recomputes or replays the real swing and Stop
            // certificates. Never call the governor's derating/Stop fallback.
            branch.tick_exact(command, "RESTART", &mut stats)?;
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
                // The opposite group may still be standing on old anchors.
                // Only bring forward its next UNRESERVED distance slot.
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
            if consecutive >= min_steady
                && branch
                    .state
                    .sim
                    .legs
                    .iter()
                    .zip(&steady_counts)
                    .all(|(leg, count)| leg.transition_count.saturating_sub(*count) >= min_changes)
                && (!final_stage || branch.airborne())
            {
                completed = true;
                if final_stage {
                    final_steady_start = Some(branch.state.sim.tick - consecutive + 1);
                }
                break;
            }
        }
        if !completed {
            return Err(
                format!("restart stage {stage} at {request} timed out ({budget} ticks)").into(),
            );
        }
        current = request;
    }
    if stats.zero_ticks != 0 || stats.reserve_stops != 0 {
        return Err("restart relied on involuntary immobility".into());
    }
    Ok((
        branch,
        stats,
        final_steady_start.ok_or("missing restart proof")?,
    ))
}

pub(super) fn certify<'a, 'p, W: Write>(
    live: &mut Executor<'a, 'p, W>,
    point: &A6Point<'_>,
    pace: &str,
    proof: &mut impl Write,
) -> Result<Stats> {
    if !live.state.sim.rest_ready()
        || !live.state.sim.resume_eligible()
        || live.state.sim.body.vel.abs() > EPS
        || !live.probe.pose_settled(live.state.prior.frame.body)
    {
        return Err("restart requires a certified settled pose".into());
    }
    let limiting_leg = live
        .state
        .prior
        .frame
        .legs
        .iter()
        .filter_map(|leg| {
            leg.geometry
                .as_ref()
                .ok()
                .map(|g| (leg.name.as_str(), g.reach_margin))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .ok_or("missing resting anatomical reach")?;
    let group = live
        .state
        .sim
        .legs
        .iter()
        .find(|leg| leg.config.name == limiting_leg.0)
        .ok_or("missing resting leg")?
        .config
        .group
        .as_str();
    let groups = match group {
        "A" => ["A", "B"],
        "B" => ["B", "A"],
        _ => return Err("invalid restart tetrad".into()),
    };
    // Preserve a working nominal restart. Otherwise prioritize the group
    // with least reach reserve, then try the opposite group. Only if a
    // direct restart fails do we request a bounded staged entry.
    let nominal = Policy {
        group: None,
        slot_fraction: 1.0,
        ramp_steps: 1,
    };
    let policies = std::iter::once(nominal).chain([1, 2, 4].into_iter().flat_map(|ramp_steps| {
        groups.into_iter().flat_map(move |group| {
            [0.5, 0.0, 1.0]
                .into_iter()
                .map(move |slot_fraction| Policy {
                    group: Some(group),
                    slot_fraction,
                    ramp_steps,
                })
        })
    }));
    let start = live.state.sim.tick;
    for policy in policies {
        let label = policy.group.unwrap_or("nominal");
        let slot = policy.slot_fraction;
        let steps = policy.ramp_steps;
        eprintln!("A6 RESTART TRY {pace} tick={start} group={label} slot={slot} steps={steps}");
        match trial(live, point, policy) {
            Ok((branch, stats, steady_start)) => {
                let end = branch.state.sim.tick;
                live.trace.write_all(&branch.trace)?;
                live.log.write_all(&branch.log)?;
                live.trace.flush()?;
                live.log.flush()?;
                live.state = branch.state;
                writeln!(
                    proof,
                    "{pace}\t{start}\t{steady_start}\t{end}\t{label}\t{slot}\t{steps}\t{}",
                    point.speed
                )?;
                proof.flush()?;
                eprintln!("A6 RESTART PASS {pace} {start}->{end} group={label} slot={slot} steps={steps} ramp_s={}", (steady_start - start) as f64 * DT);
                return Ok(stats);
            }
            Err(error) => {
                writeln!(
                    live.rejected,
                    "RESTART_REJECT\t{start}\t{pace}\t{label}\t{slot}\t{steps}\t{}",
                    clean(&error.to_string())
                )?;
                live.rejected.flush()?;
            }
        }
    }
    // No motion from a rejected trial was incorporated into the live trace.
    Err(format!("A6 {pace} restart unavailable from certified rest at tick {start}").into())
}
