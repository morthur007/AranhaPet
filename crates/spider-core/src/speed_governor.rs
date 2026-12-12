//! A3b: deterministic velocity proposals and contact-deadline screening.
//! A conservative radial estimate is not a full spatial certificate.
use crate::{
    brake_reach::{BodyPath, ReachModel},
    vec3::Vec3,
    LegMode, Simulation,
};

const EPS: f64 = 1e-9;

/// Relative to the current state, the earliest tick at which the existing
/// swing no longer blocks a new group. Pending lifts count as committed.
fn swing_release(mode: LegMode, dt: f64) -> usize {
    match mode {
        LegMode::Stance { .. } => 0,
        LegMode::Swing {
            elapsed, duration, ..
        } => ((duration - elapsed - 1e-12).max(0.0) / dt).ceil() as usize,
    }
}

/// Positive requests only. Zero is handled by replaying the certified Stop.
/// Values are commands, never direct writes to Body::vel. The integrator
/// remains the sole authority for acceleration and deceleration.
pub fn command_candidates(
    requested: f64,
    cap: f64,
    velocity: f64,
    dv: f64,
) -> Result<Vec<f64>, String> {
    if ![requested, cap, velocity, dv].iter().all(|x| x.is_finite())
        || requested < 0.0
        || cap <= 0.0
        || velocity < -EPS
        || dv <= 0.0
    {
        return Err("invalid governor command".into());
    }
    let upper = requested.min(cap);
    if upper <= EPS {
        return Ok(Vec::new());
    }
    let mut values = Vec::with_capacity(9);
    for value in [
        upper,
        0.9 * upper,
        0.75 * upper,
        0.5 * upper,
        (velocity - dv).min(upper),
        velocity.min(upper),
        dv.min(upper),
        (0.5 * dv).min(upper),
        (0.25 * dv).min(upper),
    ] {
        if value > EPS && !values.iter().any(|old: &f64| (*old - value).abs() <= EPS) {
            values.push(value);
        }
    }
    values.sort_by(|a, b| b.total_cmp(a));
    Ok(values)
}

#[derive(Debug, Clone, Copy)]
pub struct DeadlineScreen {
    pub minimum_conservative_margin: f64,
    pub minimum_nominal_margin: f64,
    /// Number of anchors for which the planning reserve is threatened
    /// before (or at) the first potential lift, not a collision verdict.
    pub planning_misses: usize,
    pub nominal_hard_misses: usize,
    pub maximum_wait_ticks: usize,
    pub earliest_planning_limit_tick: Option<usize>,
}

/// Screen fixed contacts only. The earliest legal release accounts for
/// pending lift delay, the exclusive normal tetrad, and contact cooldown.
/// This is a necessary lookahead, NOT proof that a future lift is feasible:
/// a scheduler may defer it and support/IK/collision constraints still apply.
/// `models` must be in the same order as sim.legs.
pub fn screen_contacts(
    sim: &Simulation,
    models: &[ReachModel],
    command: f64,
    planning_reserve: f64,
    hard_reserve: f64,
) -> Result<DeadlineScreen, String> {
    if models.len() != sim.legs.len()
        || models.is_empty()
        || ![command, planning_reserve, hard_reserve, sim.dt]
            .iter()
            .all(|x| x.is_finite())
        || command < 0.0
        || hard_reserve <= 0.0
        || planning_reserve < hard_reserve
        || sim.dt <= 0.0
    {
        return Err("invalid governor reach screen".into());
    }
    // The analytical screen refreshes each tick. Limit the distance-phase
    // addition to one second of forecast; swing/physical cooldowns still
    // retain their full horizons. Travel at the larger endpoint velocity
    // bounds how early an event can occur during a longitudinal ramp.
    let max_speed = sim.body.vel.max(command);
    let phase_horizon = (1.0 / sim.dt).ceil() as usize;
    let phase_wait = |distance: f64| {
        ((distance.max(0.0) / (max_speed * sim.dt).max(EPS) - EPS).ceil() as usize)
            .min(phase_horizon)
    };
    let group_release = sim
        .legs
        .iter()
        .enumerate()
        .map(|(index, leg)| {
            sim.walk_phase
                .and_then(|phase| phase.pending[index].map(|at| phase_wait(at - phase.travel)))
                .map_or_else(
                    || swing_release(leg.mode, sim.dt),
                    |wait| wait.saturating_sub(1) + swing_release(leg.mode, sim.dt),
                )
        })
        .max()
        .unwrap_or(0);
    let mut waits = Vec::with_capacity(sim.legs.len());
    for (index, leg) in sim.legs.iter().enumerate() {
        if !leg.has_contact() {
            waits.push(None);
            continue;
        }
        let cooldown = leg.last_transition_tick.map_or(0, |last| {
            last.saturating_add(sim.gait.cooldown_ticks)
                .saturating_sub(sim.tick) as usize
        });
        let wait = match leg.mode {
            LegMode::Swing { elapsed, .. } => sim
                .walk_phase
                .and_then(|phase| phase.pending[index].map(|at| phase_wait(at - phase.travel)))
                .unwrap_or_else(|| (-elapsed / sim.dt - EPS).max(0.0).ceil() as usize)
                .max(1),
            LegMode::Stance { .. } => {
                let scheduled = sim.walk_phase.map_or(0, |phase| {
                    let next = &sim.gait.groups[phase.group].name;
                    let separation = if &leg.config.group == next { 0.0 } else { 0.5 };
                    let slot = phase.next_at + separation * phase.config.cycle_u;
                    phase_wait(
                        slot - phase.travel
                            + phase.config.lift_offsets[index] * phase.config.cycle_u,
                    )
                });
                group_release.max(cooldown).max(scheduled).max(1)
            }
        };
        waits.push(Some(wait));
    }
    let horizon = waits.iter().flatten().copied().max().unwrap_or(1);
    let path = BodyPath::command(sim.body, sim.body_limits, sim.dt, command, 0.0, horizon)?;
    let mut result = DeadlineScreen {
        minimum_conservative_margin: f64::INFINITY,
        minimum_nominal_margin: f64::INFINITY,
        planning_misses: 0,
        nominal_hard_misses: 0,
        maximum_wait_ticks: horizon,
        earliest_planning_limit_tick: None,
    };
    for ((leg, model), wait) in sim.legs.iter().zip(models).zip(waits) {
        let Some(wait) = wait else { continue };
        let anchor = Vec3::from_xy(leg.foot_world(), 0.0);
        let mut planning_miss = false;
        let mut hard_miss = false;
        for tick in 0..=wait {
            let body = path.at(tick);
            let conservative = model.conservative_margin(body, anchor);
            let nominal = model.nominal_margin(body, anchor);
            if !conservative.is_finite() || !nominal.is_finite() {
                return Err("nonfinite governor reach screen".into());
            }
            result.minimum_conservative_margin =
                result.minimum_conservative_margin.min(conservative);
            result.minimum_nominal_margin = result.minimum_nominal_margin.min(nominal);
            if conservative < planning_reserve {
                planning_miss = true;
                result.earliest_planning_limit_tick = Some(
                    result
                        .earliest_planning_limit_tick
                        .map_or(tick, |old| old.min(tick)),
                );
            }
            hard_miss |= nominal < hard_reserve;
        }
        result.planning_misses += usize::from(planning_miss);
        result.nominal_hard_misses += usize::from(hard_miss);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vec2;

    #[test]
    fn governor_caps_commands_and_preserves_positive_order() {
        let values = command_candidates(147.6, 121.77, 120.0, 2.46).expect("commands");
        assert!((values[0] - 121.77).abs() < EPS);
        assert!(values.windows(2).all(|w| w[0] > w[1]));
        assert!(values.iter().all(|v| *v > 0.0 && *v <= 121.77));
        assert!(command_candidates(0.0, 121.77, 120.0, 2.46)
            .expect("Stop")
            .is_empty());
        assert!(command_candidates(f64::NAN, 121.77, 0.0, 2.46).is_err());
        assert!(command_candidates(10.0, 0.0, 0.0, 2.46).is_err());
    }

    #[test]
    fn governor_rest_has_distinct_unsaturated_positive_commands() {
        let values = command_candidates(120.0, 100.0, 0.0, 2.0).expect("commands");
        assert!(values.iter().any(|v| (*v - 1.0).abs() < EPS));
        assert!(values.iter().any(|v| (*v - 0.5).abs() < EPS));
        assert!(values.iter().all(|v| *v > 0.0 && *v <= 100.0));
    }

    #[test]
    fn governor_pending_lift_blocks_group_until_touchdown() {
        let dt = 1.0 / 60.0;
        let swing = |elapsed| LegMode::Swing {
            start: Vec2::ZERO,
            end: Vec2::new(10.0, 0.0),
            elapsed,
            duration: 0.2,
            h_max: 5.0,
        };
        assert_eq!(swing_release(swing(-3.0 * dt), dt), 15);
        assert_eq!(swing_release(swing(6.0 * dt), dt), 6);
        assert_eq!(
            swing_release(
                LegMode::Stance {
                    foot_world: Vec2::ZERO
                },
                dt
            ),
            0
        );
    }
}
