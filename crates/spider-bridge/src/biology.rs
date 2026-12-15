//! I6 biological phenotypes. Legacy Species remains the motor/strategy family.
use crate::procedural_gait::Species;
use serde::{Deserialize, Serialize};
use spider_core::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taxon {
    Phidippus,
    Trochosa,
    Widow,
    MaratusMale,
    MaratusFemale,
    Misumena,
}
impl Taxon {
    pub const fn legacy(species: Species) -> Self {
        match species {
            Species::Phidippus => Self::Phidippus,
            Species::Trochosa => Self::Trochosa,
            Species::Latrodectus => Self::Widow,
        }
    }
    pub const fn controller(self) -> Species {
        match self {
            Self::Phidippus | Self::MaratusMale | Self::MaratusFemale => Species::Phidippus,
            Self::Trochosa | Self::Misumena => Species::Trochosa,
            Self::Widow => Species::Latrodectus,
        }
    }
    pub const fn id(self) -> &'static str {
        match self {
            Self::Phidippus => "phidippus_regius",
            Self::Trochosa => "trochosa_ruricola",
            Self::Widow => "latrodectus_occidentalis",
            Self::MaratusMale | Self::MaratusFemale => "maratus_volans",
            Self::Misumena => "misumena_vatia",
        }
    }
    pub const fn rig_id(self) -> &'static str {
        match self {
            Self::MaratusMale => "maratus_volans_male",
            Self::MaratusFemale => "maratus_volans_female",
            _ => self.id(),
        }
    }
    pub const fn sex(self) -> &'static str {
        match self {
            Self::MaratusMale => "male",
            Self::Widow
            | Self::MaratusFemale
            | Self::Misumena
            | Self::Phidippus
            | Self::Trochosa => "female",
        }
    }
    pub const fn maratus(self) -> bool {
        matches!(self, Self::MaratusMale | Self::MaratusFemale)
    }
    pub const fn novel(self) -> bool {
        self.maratus() || matches!(self, Self::Misumena)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub center: Vec2,
    pub radius: f64,
    pub yellow: f64,
}
impl Patch {
    pub fn contains(self, p: Vec2) -> bool {
        self.center.dist(p) <= self.radius
    }
}

// Pigment time is separate from physics. One model day = 180 s, explicitly
// accelerated for observation; 90% of a transition takes ~10 or ~4 model days.
pub fn pigment_step(current: f64, target: f64, dt: f64) -> f64 {
    let tau = if target > current {
        1800.0 / 10.0_f64.ln()
    } else {
        720.0 / 10.0_f64.ln()
    };
    (target + (current - target) * (-dt / tau).exp()).clamp(0.0, 1.0)
}
// Detection is observer-dependent; this is a bounded contrast surrogate, not
// measured spectral sensitivity. Never suppress physical proximity detection.
pub fn visibility(pigment: f64, background: Option<f64>, motion_bl_s: f64) -> f64 {
    let Some(bg) = background else {
        return 1.0;
    };
    let match_score = (1.0 - (pigment - bg).abs()).clamp(0.0, 1.0);
    1.0 - 0.45 * match_score * (1.0 - motion_bl_s.abs() / 0.4).clamp(0.0, 1.0)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BioState {
    pub pigment: f64,
    pub contrast_reduction: f64,
    pub partner: Option<usize>,
    pub since: u64,
    pub cooldown: u64,
    pub display: f64,
    pub signal: f64,
    pub receptive: bool,
    pub pairings: u64,
    pub accepted_ticks: u64,
}
impl BioState {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn clear_courtship(&mut self, tick: u64) {
        if self.partner.is_some() {
            self.cooldown = tick + 240 * 12;
        }
        self.partner = None;
        self.display = 0.0;
        self.signal = 0.0;
        self.receptive = false;
        self.accepted_ticks = 0;
    }
    pub fn valid(&self, count: usize, id: usize, tick: u64) -> bool {
        [
            self.pigment,
            self.contrast_reduction,
            self.display,
            self.signal,
        ]
        .into_iter()
        .all(|x| (0.0..=1.0).contains(&x))
            && self.partner.is_none_or(|p| p < count && p != id)
            && self.since <= tick
    }
}

impl Taxon {
    pub(crate) fn tune_senses(self, p: &mut spider_brain::senses::Perception) {
        match self {
            Self::MaratusMale | Self::MaratusFemale => {
                p.specialize_ranges(5.5, 3.5, 145.0, 1.5, 0.40, 0.030)
            }
            Self::Misumena => p.specialize_ranges(2.5, 1.6, 110.0, 2.7, 0.82, 0.040),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gradual_reversible_and_bounded() {
        assert!(pigment_step(0.0, 1.0, 1.0) < 0.002);
        assert!((pigment_step(0.0, 1.0, 1800.0) - 0.9).abs() < 1e-10);
        assert!((pigment_step(1.0, 0.0, 720.0) - 0.1).abs() < 1e-10);
        assert_eq!(visibility(0.0, Some(0.0), 1.0), 1.0);
        assert!(visibility(0.0, Some(0.0), 0.0) < visibility(1.0, Some(0.0), 0.0));
        assert_eq!(visibility(0.0, None, 0.0), 1.0);
    }
}
