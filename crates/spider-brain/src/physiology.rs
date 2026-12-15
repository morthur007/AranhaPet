//! Reduced internal needs for procedural sessions, with rates per elapsed second.
use crate::{linear, senses::SenseSpecies};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Needs {
    pub hunger: f64,
    pub energy: f64,
    pub fatigue: f64,
    pub hydration: f64,
    pub curiosity: f64,
    pub fear: f64,
    /// Fraction of the silk capacity, when the session supports weaving.
    pub silk: Option<f64>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Rates {
    hunger: f64,
    motion: f64,
    recovery: f64,
    water: f64,
    fear_decay: f64,
}

impl Rates {
    fn for_species(species: SenseSpecies) -> Self {
        match species {
            SenseSpecies::Phidippus => Self {
                hunger: 0.008,
                motion: 0.095,
                recovery: 0.088,
                water: 0.0040,
                fear_decay: 1.25,
            },
            SenseSpecies::Trochosa => Self {
                hunger: 0.010,
                motion: 0.104,
                recovery: 0.095,
                water: 0.0050,
                fear_decay: 1.15,
            },
            SenseSpecies::Latrodectus => Self {
                hunger: 0.004,
                motion: 0.052,
                recovery: 0.067,
                water: 0.0025,
                fear_decay: 0.85,
            },
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Physiology {
    needs: Needs,
    rates: Rates,
    // Length is authoritative. The normalized fraction is derived for export.
    silk: Option<(f64, f64)>,
}

impl Physiology {
    pub fn new(species: SenseSpecies, capacity: Option<f64>) -> Result<Self, String> {
        if capacity.is_some_and(|n| !n.is_finite() || n <= 0.0) {
            return Err("invalid silk capacity".into());
        }
        Ok(Self {
            needs: Needs {
                hunger: 0.64,
                energy: 0.83,
                fatigue: 0.12,
                hydration: 0.82,
                curiosity: 0.51,
                fear: 0.0,
                silk: None,
            },
            rates: Rates::for_species(species),
            silk: capacity.map(|n| (n, n)),
        })
    }

    pub fn state(&self) -> Needs {
        Needs {
            silk: self.silk.map(|(length, capacity)| length / capacity),
            ..self.needs
        }
    }

    /// Initialize a scenario from a normalized condition, including its resource reserve.
    pub fn restore(&mut self, initial: Needs) -> Result<(), String> {
        let normalized = |v| (0.0..=1.0).contains(&v);
        if ![
            initial.hunger,
            initial.energy,
            initial.fatigue,
            initial.hydration,
            initial.curiosity,
            initial.fear,
        ]
        .into_iter()
        .all(normalized)
            || initial.silk.is_some_and(|v| !normalized(v))
            || initial.silk.is_some() != self.silk.is_some()
        {
            return Err("invalid initial needs".into());
        }
        if let (Some((length, capacity)), Some(fraction)) = (&mut self.silk, initial.silk) {
            *length = *capacity * fraction;
        }
        self.needs = Needs {
            silk: None,
            ..initial
        };
        Ok(())
    }

    pub fn advance(&mut self, dt: f64, effort: f64, resting: bool) -> Result<(), String> {
        if !dt.is_finite() || dt < 0.0 || !(0.0..=1.0).contains(&effort) {
            return Err("invalid physiological clock or effort".into());
        }
        let rates = &self.rates;
        let n = &mut self.needs;
        let rest = if resting { 1.0 - effort } else { 0.0 };
        n.hunger = linear(n.hunger + dt * rates.hunger * (1.0 + effort));
        n.hydration = linear(n.hydration - dt * rates.water * (1.0 + 1.7 * effort));
        n.energy = linear(n.energy + dt * (rest * rates.recovery - rates.motion * effort - 0.003));
        n.fatigue =
            linear(n.fatigue + dt * (1.35 * rates.motion * effort - 1.55 * rates.recovery * rest));
        n.fear *= (-rates.fear_decay * dt).exp();
        n.curiosity = linear(n.curiosity + dt * (0.023 * (1.0 - effort) - 0.036 * effort));

        if rest > 0.0 && n.energy >= 0.46 && n.hydration >= 0.22 {
            if let Some((length, capacity)) = &mut self.silk {
                let fraction = (dt * rest * 0.012).min(1.0 - *length / *capacity);
                *length = (*length + *capacity * fraction).min(*capacity);
                n.energy = linear(n.energy - 0.21 * fraction);
                n.hydration = linear(n.hydration - 0.10 * fraction);
            }
        }
        Ok(())
    }

    pub fn meal(&mut self, portion: f64) -> Result<(), String> {
        check_fraction(portion)?;
        self.needs.hunger = linear(self.needs.hunger - 0.58 * portion);
        self.needs.energy = linear(self.needs.energy + 0.30 * portion);
        self.needs.hydration = linear(self.needs.hydration + 0.14 * portion);
        Ok(())
    }

    pub fn drink(&mut self, portion: f64) -> Result<(), String> {
        check_fraction(portion)?;
        self.needs.hydration = linear(self.needs.hydration + 0.42 * portion);
        Ok(())
    }

    pub fn alarm(&mut self, intensity: f64) -> Result<(), String> {
        check_fraction(intensity)?;
        self.needs.fear = self.needs.fear.max(intensity);
        Ok(())
    }

    pub fn inspected(&mut self) {
        self.needs.curiosity = linear(self.needs.curiosity - 0.18);
    }

    pub fn silk_available(&self) -> Option<f64> {
        self.silk.map(|(length, _)| length)
    }

    pub fn spend_silk(&mut self, amount: f64) -> bool {
        let Some((length, capacity)) = &mut self.silk else {
            return false;
        };
        if !amount.is_finite() || amount < 0.0 || amount > *length {
            return false;
        }
        *length -= amount;
        self.needs.energy = linear(self.needs.energy - 0.10 * amount / *capacity);
        true
    }

    pub fn needs_rest(&self) -> bool {
        self.needs.energy < 0.30 || self.needs.fatigue > 0.70
    }

    pub fn rested(&self) -> bool {
        self.needs.energy >= 0.48 && self.needs.fatigue <= 0.43
    }

    pub fn wants_food(&self) -> bool {
        self.needs.hunger >= 0.38
    }

    pub fn can_strike(&self) -> bool {
        !self.needs_rest() && self.needs.hydration >= 0.16 && self.needs.fear < 0.74
    }

    pub fn observation_seconds(&self) -> f64 {
        0.08 + 0.17 * (0.50 - self.needs.curiosity).max(0.0)
    }
}

fn check_fraction(value: f64) -> Result<(), String> {
    if (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        Err("expected normalized physiological input".into())
    }
}
