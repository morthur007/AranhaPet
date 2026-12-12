//! Distance clock for the opt-in forward tetrapod scheduler.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WalkPhaseConfig {
    /// Body travel between consecutive touchdowns of the same foot in
    /// steady gait, in canonical units.
    pub cycle_u: f64,
    pub duty_factor: f64,
    /// Nonnegative lift-off offsets in cycles, in simulation leg order.
    pub lift_offsets: [f64; 8],
}

impl WalkPhaseConfig {
    pub(crate) fn validate(self) -> Result<(), String> {
        if !self.cycle_u.is_finite()
            || self.cycle_u <= 0.0
            || !(0.5..1.0).contains(&self.duty_factor)
            || self.lift_offsets.iter().any(|&offset| {
                !offset.is_finite() || offset < 0.0 || offset > self.duty_factor - 0.5
            })
        {
            return Err("invalid distance phase parameters".into());
        }
        Ok(())
    }

    pub(crate) fn swing_duration(self, speed: f64) -> f64 {
        (1.0 - self.duty_factor) * self.cycle_u / speed
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WalkPhase {
    pub(crate) config: WalkPhaseConfig,
    pub(crate) travel: f64,
    pub(crate) next_at: f64,
    pub(crate) group: usize,
    pub(crate) pending: [Option<f64>; 8],
}

impl WalkPhase {
    pub(crate) fn new(config: WalkPhaseConfig) -> Self {
        Self {
            config,
            travel: 0.0,
            next_at: 0.0,
            group: 0,
            pending: [None; 8],
        }
    }

    pub(crate) fn launched(&mut self) {
        self.group = 1 - self.group;
        let half = self.config.cycle_u * 0.5;
        self.next_at += half;
        // Do not launch a burst to catch up after a blocked half cycle.
        if self.next_at <= self.travel {
            self.next_at = self.travel + half;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;

    #[test]
    fn late_slot_does_not_trigger_a_catchup_burst() {
        let mut clock = WalkPhase::new(WalkPhaseConfig {
            cycle_u: 40.0,
            duty_factor: 0.6,
            lift_offsets: [0.0; 8],
        });
        clock.travel = 21.0;
        clock.launched();
        assert_eq!(clock.group, 1);
        assert!(approx_eq(clock.next_at, 41.0, 1e-12));
    }
}
