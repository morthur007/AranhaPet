use crate::{Action, Pace};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Senses {
    pub visual_radius: f64,
    pub half_fov_deg: f64,
    pub vibration_radius: f64,
    pub motion_threshold: f64,
    pub track_decay: f64,
    pub noise: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rates {
    pub hunger: f64,
    pub energy_idle: f64,
    pub energy_move: f64,
    pub energy_rest: f64,
    pub fear_decay: f64,
    pub curiosity: f64,
    pub boredom: f64,
    pub alert_decay: f64,
    pub shelter: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weights {
    pub rest: f64,
    pub explore: f64,
    pub observe: f64,
    pub hunt: f64,
    pub flee: f64,
    pub freeze: f64,
    pub investigate: f64,
    pub groom: f64,
}
impl Weights {
    pub fn get(&self, a: Action) -> f64 {
        match a {
            Action::Rest => self.rest,
            Action::Explore => self.explore,
            Action::Observe => self.observe,
            Action::Hunt => self.hunt,
            Action::Flee => self.flee,
            Action::Freeze => self.freeze,
            Action::Investigate => self.investigate,
            Action::Groom => self.groom,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionCosts {
    pub creep: f64,
    pub walk: f64,
    pub run: f64,
    pub run_turn_rate: f64,
    pub walk_turn_rate: f64,
    pub turn_overhead: f64,
    pub run_brake_distance: f64,
    pub run_accel_time: f64,
}
impl MotionCosts {
    pub fn speed(&self, p: Pace) -> f64 {
        match p {
            Pace::Creep => self.creep,
            Pace::Walk => self.walk,
            Pace::Run => self.run,
        }
    }
    pub fn turn_cost(&self, angle: f64, p: Pace) -> f64 {
        if angle.abs() <= 1e-6 {
            0.0
        } else {
            angle.abs()
                / (if p == Pace::Run {
                    self.run_turn_rate
                } else {
                    self.walk_turn_rate
                })
                + self.turn_overhead
        }
    }
    /// Estimate, not a safety limit. Run braking distance is measured at 200 u/s.
    pub fn travel_time(&self, cost: f64, angle: f64, speed: f64, p: Pace) -> f64 {
        let turning = self.turn_cost(angle, p);
        let transition = if p == Pace::Run && turning > 0.0 {
            self.run_accel_time
                + if speed > self.walk {
                    self.run_accel_time
                } else {
                    0.0
                }
        } else {
            0.0
        };
        cost / self.speed(p) + turning + transition
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Temperament {
    pub name: String,
    pub senses: Senses,
    pub rates: Rates,
    pub weights: Weights,
    pub motion: MotionCosts,
    pub threat_radius: f64,
    pub reflex_threshold: f64,
    pub reflex_release: f64,
    pub min_dwell_ticks: u64,
    pub max_action_ticks: u64,
    pub commitment: f64,
    pub epsilon: f64,
    pub impulsivity: f64,
    pub max_prey_ratio: f64,
    pub stalk_radius: f64,
    pub strike_radius: f64,
    pub capture_radius: f64,
    pub min_walkable_len: f64,
    pub goal_tolerance: f64,
    pub circadian: Vec<f64>,
}
impl Temperament {
    pub fn load(text: &str) -> Result<Self, String> {
        let value: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        value.validate()?;
        Ok(value)
    }
    pub fn validate(&self) -> Result<(), String> {
        let positive = [
            self.senses.visual_radius,
            self.senses.vibration_radius,
            self.senses.track_decay,
            self.threat_radius,
            self.max_prey_ratio,
            self.stalk_radius,
            self.strike_radius,
            self.capture_radius,
            self.goal_tolerance,
            self.min_walkable_len,
        ];
        let unit = [
            self.senses.noise,
            self.reflex_threshold,
            self.reflex_release,
            self.commitment,
            self.epsilon,
            self.impulsivity,
        ];
        let rates = [
            self.rates.hunger,
            self.rates.energy_idle,
            self.rates.energy_move,
            self.rates.energy_rest,
            self.rates.fear_decay,
            self.rates.curiosity,
            self.rates.boredom,
            self.rates.alert_decay,
            self.rates.shelter,
            self.senses.motion_threshold,
            self.motion.turn_overhead,
            self.motion.run_brake_distance,
            self.motion.run_accel_time,
        ];
        if self.name.is_empty()
            || positive.iter().any(|x| !x.is_finite() || *x <= 0.0)
            || unit.iter().any(|x| !(0.0..=1.0).contains(x))
            || rates.iter().any(|x| !x.is_finite() || *x < 0.0)
            || !(0.0..=180.0).contains(&self.senses.half_fov_deg)
            || self.reflex_release >= self.reflex_threshold
            || self.capture_radius >= self.strike_radius
            || self.strike_radius >= self.stalk_radius
            || self.min_dwell_ticks < 6
            || self.max_action_ticks <= self.min_dwell_ticks
            || self.circadian.len() != 24
            || self.circadian.iter().any(|x| !(0.0..=1.0).contains(x))
            || crate::ACTIONS
                .iter()
                .any(|a| !(0.0..=1.0).contains(&self.weights.get(*a)))
        {
            return Err("invalid temperament".into());
        }
        // The only currently certified profile. No data file can promote Sprint.
        if self.motion.creep.to_bits() != 15.0_f64.to_bits()
            || self.motion.walk.to_bits() != 45.0_f64.to_bits()
            || self.motion.run.to_bits() != 200.0_f64.to_bits()
            || self.motion.run_turn_rate.to_bits() != 0.20_f64.to_bits()
            || self.motion.walk_turn_rate.to_bits() != 0.30_f64.to_bits()
        {
            return Err("uncertified motion cost profile".into());
        }
        Ok(())
    }
}
