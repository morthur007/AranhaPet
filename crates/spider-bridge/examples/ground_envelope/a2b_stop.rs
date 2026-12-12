//! A2b-R2: bounded spatial search for Stop and normal swing events.
//! The unedited branch is always first. No change to speed or hard gates.
use super::*;
use spider_core::{brake_reach::BrakeChoice, LegMode};

const MAX_BRANCHES: usize = 128;
const FIRST_ROUND: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    Lift(BrakeChoice),
    Retarget {
        index: usize,
        delta: Vec2,
        arc: Vec2,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TimedEdit {
    tick: u64,
    edit: Edit,
}

pub(super) fn enabled(probe: &Probe<'_>) -> bool {
    probe.cadence.is_some()
        && std::env::var_os("ARANHAPET_H4_A02").is_some()
        && std::env::var_os("ARANHAPET_H4_A2B").is_some()
}

/// The action schedule is shared by the speculative and actual Stop.
/// A failed directive rejects its branch; never silently ignore it.
pub(super) fn apply_edits(
    sim: &mut Simulation,
    edits: &[TimedEdit],
    tick: u64,
) -> std::result::Result<(), String> {
    for action in edits.iter().filter(|a| a.tick == tick) {
        match action.edit {
            Edit::Lift(choice) => sim.propose_brake_choice(choice)?,
            Edit::Retarget { index, delta, arc } => {
                sim.retarget_brake_swing(index, delta, arc)?;
            }
        }
    }
    Ok(())
}

fn faults(preview: &TailPreview) -> Vec<String> {
    preview
        .frames
        .last()
        .map_or_else(Vec::new, |(_, sample, _)| fault_names(&sample.errors))
}

fn ik_failure_leg(error: &str) -> Option<&str> {
    error
        .strip_prefix("ik-failure: ")?
        .split_once(" bounded IK: ")
        .map(|(name, _)| name)
}

fn fault_names(errors: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !names.iter().any(|old| old == name) {
            names.push(name.to_owned());
        }
    };
    for error in errors {
        if let Some(leg) = ik_failure_leg(error) {
            add(leg);
        }
        let pair = error
            .strip_prefix("3d-leg-leg: ")
            .or_else(|| error.strip_prefix("3d-leg-body: "));
        if let Some(pair) = pair.and_then(|s| s.split_whitespace().next()) {
            for token in pair.split('/') {
                if let Some((name, _)) = token.split_once(':') {
                    add(name);
                }
            }
        }
    }
    names
}

fn contact_events(
    first: &Frame3D,
    preview: &TailPreview,
    name: &str,
) -> (bool, Option<u64>, Option<u64>) {
    let mut stance = first
        .legs
        .iter()
        .find(|l| l.name == name)
        .is_some_and(|leg| leg.stance);
    let mut lift = None;
    let mut land = None;
    for (frame, _, _) in &preview.frames {
        let next = frame
            .legs
            .iter()
            .find(|l| l.name == name)
            .is_some_and(|leg| leg.stance);
        if stance && !next {
            lift = Some(frame.tick);
        } else if !stance && next {
            land = Some(frame.tick);
        }
        stance = next;
    }
    (stance, lift, land)
}

fn push_unique(out: &mut Vec<TimedEdit>, item: TimedEdit) {
    if !out.contains(&item) {
        out.push(item);
    }
}

fn leg_proposals(
    probe: &Probe<'_>,
    sim: &Simulation,
    first: &Frame3D,
    preview: &TailPreview,
    index: usize,
    mode: PreviewMode,
) -> Vec<TimedEdit> {
    let leg = &sim.legs[index];
    let (stance_at_failure, lift, land) = contact_events(first, preview, &leg.config.name);
    let mut actions = Vec::new();
    let Some((failure, _)) = preview.failure.as_ref() else {
        return actions;
    };
    let entry = sim.tick + 1;
    let outward = leg.config.hip_local.y.signum();
    // Local offsets in BL, invariant to the rendering scale. Try both
    // sides of the nominal contact; the joint gate decides feasibility.
    let u = probe.rig.body_length_u * 0.02;
    let y = Vec2::new(0.0, outward * u);
    let x = Vec2::new(u, 0.0);
    let offsets = [
        (y, y),
        (Vec2::ZERO, y),
        (-y, -y),
        (Vec2::ZERO, y * 2.0),
        (y * 2.0, y * 2.0),
        (-x + y, y),
        (x + y, y),
        (Vec2::ZERO, y * -2.0),
        (y * 3.0, Vec2::ZERO),
        (x * -2.0, y * 2.0),
        // Interference near the landing often needs a longitudinal correction,
        // rather than an arc that vanishes at touchdown.
        (-x * 4.0 + y * 2.0, y * 3.0),
        (-x * 6.0 + y * 4.0, y * 4.0),
        (y * 4.0, y * 4.0),
        (Vec2::ZERO, y * 4.0),
        (-x * 4.0, y * 2.0),
        (x * 2.0 + y * 4.0, y * 4.0),
        (y * 6.0, y * 6.0),
        (-x * 8.0 + y * 4.0, y * 4.0),
    ];
    // Retarget an in-flight swing at the first available frame, preserving
    // the position/velocity at the edit and the original touchdown tick.
    // A new anchor can also avert a collision after touchdown. Prefer
    // the already active swing over a later lift of the same foot.
    if !stance_at_failure || leg.mode.is_swing() || lift.is_some() {
        let active = matches!(leg.mode, LegMode::Swing { elapsed, .. } if elapsed >= 0.0);
        let at = if active {
            Some(entry)
        } else {
            lift.map(|tick| tick + 1)
        };
        if let Some(tick) = at.filter(|tick| tick < failure) {
            for (delta, arc) in offsets {
                push_unique(
                    &mut actions,
                    TimedEdit {
                        tick,
                        edit: Edit::Retarget {
                            index,
                            delta: delta.rotate(sim.body.heading),
                            arc: arc.rotate(sim.body.heading),
                        },
                    },
                );
            }
        }
    }
    // Normal walking cannot use a Stop-only lift directive. Changing the
    // timing/anchor of an unstarted gait group belongs to the calibration
    // search, not an illicit brake operation in a Walk tick.
    if !matches!(mode, PreviewMode::Stop) {
        return actions;
    }
    // For interference while anchored or from an A2a emergency lift,
    // schedule a new candidate before the first violating tick. The
    // core still enforces eligibility, support, radial reserve and speed.
    let mut times = Vec::new();
    if let Some(tick) = lift.filter(|tick| *tick >= entry) {
        times.push(tick);
    }
    if leg.has_contact() {
        times.push(entry);
        if let Some(last) = leg.last_transition_tick {
            times.push(entry.max(last.saturating_add(sim.gait.cooldown_ticks)));
        }
    }
    if let Some(tick) = land {
        times.push(tick.saturating_add(sim.gait.cooldown_ticks));
    }
    if preview.frames.last().is_some_and(|(_, sample, _)| {
        sample
            .errors
            .iter()
            .any(|error| ik_failure_leg(error) == Some(leg.config.name.as_str()))
    }) {
        // Another leg's touchdown may be what makes this release possible.
        // Stop updates existing contacts before testing the explicit lift,
        // so that exact touchdown tick is also a feasible proposal time.
        let mut supported: Vec<_> = first
            .legs
            .iter()
            .filter(|leg| leg.stance)
            .map(|leg| leg.name.as_str())
            .collect();
        for (frame, _, _) in &preview.frames {
            let new_support: Vec<_> = frame
                .legs
                .iter()
                .filter(|leg| leg.stance)
                .map(|leg| leg.name.as_str())
                .collect();
            if new_support.iter().any(|name| !supported.contains(name)) {
                times.push(frame.tick);
            }
            supported = new_support;
        }
        times.sort_unstable();
        times.dedup();
    }
    times.push(failure.saturating_sub(12).max(entry));
    times.push(entry + 3);
    let variants = [
        (0.5, y, y, 0.75, 1.0),
        (0.75, y * 2.0, y, 0.75, 1.0),
        (1.0, y, Vec2::ZERO, 0.5, 1.0),
        (0.5, -y, Vec2::ZERO, 0.5, 1.0),
        (0.75, y - x, y, 0.75, 1.0),
        (0.5, y + x, y, 0.5, 1.0),
        (0.5, Vec2::ZERO, y, 0.5, 1.0),
        (0.75, y * 3.0, y * 2.0, 1.0, 1.25),
        (1.0, Vec2::ZERO, Vec2::ZERO, 0.5, 1.0),
        (0.5, y * 2.0, Vec2::ZERO, 1.0, 1.25),
        (0.5, y * 4.0 - x * 2.0, y * 3.0, 0.5, 1.0),
        (0.75, y * 4.0 + x * 2.0, y * 3.0, 0.5, 1.0),
        (0.5, y * 6.0, y * 3.0, 0.25, 1.0),
        (0.75, -y * 2.0 - x * 2.0, -y, 0.5, 1.0),
    ];
    for (fraction, offset_local, curve_local, height_scale, duration_scale) in variants {
        for &tick in &times {
            if tick < entry || tick >= *failure {
                continue;
            }
            push_unique(
                &mut actions,
                TimedEdit {
                    tick,
                    edit: Edit::Lift(BrakeChoice {
                        index,
                        fraction,
                        offset_local,
                        curve_local,
                        height_scale,
                        duration_scale,
                    }),
                },
            );
        }
    }
    actions
}

fn proposals(
    probe: &Probe<'_>,
    sim: &Simulation,
    first: &Frame3D,
    preview: &TailPreview,
    mode: PreviewMode,
) -> Vec<TimedEdit> {
    let mut sets = faults(preview)
        .iter()
        .filter_map(|name| sim.legs.iter().position(|leg| &leg.config.name == name))
        .map(|index| leg_proposals(probe, sim, first, preview, index, mode).into_iter())
        .collect::<Vec<_>>();
    let mut result = Vec::new();
    // Interleave colliding legs; the first participant must not consume
    // the whole budget while the other participant has a valid solution.
    loop {
        let before = result.len();
        for set in &mut sets {
            if let Some(action) = set.next() {
                result.push(action);
            }
        }
        if result.len() == before || result.len() >= MAX_BRANCHES * 2 {
            break;
        }
    }
    result
}

fn failure_tick(preview: &TailPreview) -> u64 {
    preview.failure.as_ref().map_or(u64::MAX, |(tick, _)| *tick)
}

/// A repaired normal swing is admitted only if its entire future remains
/// stoppable. Replay the exact candidate on clones and check each Stop
/// branch, not just the original root. Do not recurse into swing search.
fn swing_stops_ok(
    probe: &Probe<'_>,
    sim: &Simulation,
    motor: &MotorController,
    preview: &TailPreview,
) -> bool {
    let mut sim = sim.clone();
    let mut motor = motor.clone();
    for (expected, sample, phase) in &preview.frames {
        let tick = sim.tick + 1;
        if apply_edits(&mut sim, &preview.edits, tick).is_err() {
            return false;
        }
        let Ok(frame) = motor.step(&mut sim, preview.mode.intent()) else {
            return false;
        };
        if &frame != expected || motor.phase() != *phase {
            return false;
        }
        if plan_stop(probe, &sim, &motor, &sample.frame)
            .failure
            .is_some()
        {
            return false;
        }
    }
    true
}

/// Try the original trajectory first, then a bounded, deterministic
/// collection of one- and two-event alternatives. A branch that gets
/// farther is useful diagnostics, never a successful certificate.
fn plan_motion(
    probe: &Probe<'_>,
    sim: &Simulation,
    motor: &MotorController,
    first: &Frame3D,
    mode: PreviewMode,
) -> TailPreview {
    let mut best = preview_branch_with_edits(probe, sim, motor, first, mode, &[]);
    if best.failure.is_none() {
        return best;
    }
    let original = failure_tick(&best);
    let choices = proposals(probe, sim, first, &best, mode);
    let mut attempts = 0;
    // Retain the original proposal list. If a first pass cannot advance
    // the failure tick, spend the remaining budget on untried single edits
    // instead of erroneously abandoning the search.
    let mut single = choices.into_iter();
    for round in 0..2 {
        let base_edits = if round == 0 {
            Vec::new()
        } else {
            best.edits.clone()
        };
        let extra = if round == 1 && !base_edits.is_empty() {
            proposals(probe, sim, first, &best, mode)
        } else {
            Vec::new()
        };
        let mut extra = extra.into_iter();
        let limit = if round == 0 {
            FIRST_ROUND
        } else {
            MAX_BRANCHES
        };
        while attempts < limit {
            let choice = if round == 1 && !base_edits.is_empty() {
                extra.next()
            } else {
                single.next()
            };
            let Some(choice) = choice else { break };
            if base_edits.iter().any(|old| old.tick == choice.tick) {
                continue;
            }
            let mut schedule = base_edits.clone();
            schedule.push(choice);
            schedule.sort_by_key(|a| a.tick);
            attempts += 1;
            let trial = preview_branch_with_edits(probe, sim, motor, first, mode, &schedule);
            if trial.failure.is_none() {
                let end = trial.frames.last().map_or(sim.tick, |(f, _, _)| f.tick);
                if schedule.iter().all(|edit| edit.tick <= end)
                    && (matches!(mode, PreviewMode::Stop)
                        || swing_stops_ok(probe, sim, motor, &trial))
                {
                    println!(
                        "A2B_REPAIR {} mode={} root={} original_failure={} attempts={} edits={schedule:?}",
                        probe.rig.scientific_name, mode.name(), sim.tick, original, attempts,
                    );
                    return trial;
                }
            } else if failure_tick(&trial) > failure_tick(&best) && !faults(&trial).is_empty() {
                best = trial;
            }
        }
    }
    if attempts > 0 {
        println!(
            "A2B_UNRESOLVED {} mode={} root={} original_failure={} best_failure={} attempts={attempts}",
            probe.rig.scientific_name,
            mode.name(),
            sim.tick,
            original,
            failure_tick(&best),
        );
    }
    best
}

pub(super) fn plan_stop(
    probe: &Probe<'_>,
    sim: &Simulation,
    motor: &MotorController,
    first: &Frame3D,
) -> TailPreview {
    plan_motion(probe, sim, motor, first, PreviewMode::Stop)
}

pub(super) fn plan_swing(
    probe: &Probe<'_>,
    sim: &Simulation,
    motor: &MotorController,
    first: &Frame3D,
    mode: PreviewMode,
) -> TailPreview {
    plan_motion(probe, sim, motor, first, mode)
}

#[cfg(test)]
mod tests {
    #[test]
    fn stop_search_includes_the_leg_in_the_frozen_reach_failure() {
        let errors = [
            "ik-failure: L4 bounded IK: Constraint".to_owned(),
            "L4 unbounded diagnostic: reach=7.971199".to_owned(),
            "3d-audit: 74 invalid L4".to_owned(),
        ];
        assert_eq!(super::fault_names(&errors), ["L4"]);
    }
}
