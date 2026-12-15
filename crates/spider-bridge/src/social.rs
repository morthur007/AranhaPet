//! Reduced interspecific policy. No motor authority and no insect target IDs.
use crate::procedural_gait::Species;
use spider_core::Vec2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    None,
    Evade,
    Threat,
    Stalk,
    Ambush,
    Strike,
    Feed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Channel {
    Visual,
    Vibration,
    Contact,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Cue {
    pub position: Vec2,
    pub channel: Channel,
    pub size_ratio: Option<f64>,
    /// Is the other animal facing us? Unknown for vibration/contact.
    pub facing: Option<bool>,
    pub airborne: bool,
    pub seen: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Assessment {
    pub species: Species,
    pub hunger: f64,
    pub energy: f64,
    pub fatigue: f64,
    pub fear: f64,
    pub cue: Cue,
    pub gap_bl: f64,
    pub threatened: bool,
    pub escape_available: bool,
}

pub(crate) fn decide(a: Assessment) -> Mode {
    let hungry = a.hunger >= 0.84 && a.energy > 0.32 && a.fatigue < 0.65 && a.fear < 0.65;
    if a.gap_bl > (if hungry { 2.1 } else { 0.72 }) && !a.threatened && !a.cue.airborne {
        return Mode::None;
    }
    if a.cue.airborne || a.threatened {
        return if a.escape_available {
            Mode::Evade
        } else {
            Mode::Threat
        };
    }
    let favourable = a.cue.facing == Some(false) && a.cue.size_ratio.is_some_and(|r| r <= 1.06);
    if hungry {
        match a.species {
            Species::Phidippus if a.cue.channel == Channel::Visual && favourable => {
                return Mode::Stalk
            }
            Species::Trochosa if a.cue.channel == Channel::Vibration || favourable => {
                return Mode::Ambush
            }
            _ => {}
        }
    }
    if a.escape_available {
        Mode::Evade
    } else {
        Mode::Threat
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn assessment(species: Species) -> Assessment {
        Assessment {
            species,
            hunger: 0.55,
            energy: 0.8,
            fatigue: 0.1,
            fear: 0.0,
            cue: Cue {
                position: Vec2::new(20.0, 0.0),
                channel: Channel::Visual,
                size_ratio: Some(1.0),
                facing: Some(true),
                airborne: false,
                seen: 1,
            },
            gap_bl: 0.5,
            threatened: false,
            escape_available: true,
        }
    }
    #[test]
    fn social_choices_are_contextual() {
        for species in [Species::Phidippus, Species::Trochosa] {
            let mut a = assessment(species);
            assert_eq!(decide(a), Mode::Evade);
            a.escape_available = false;
            assert_eq!(decide(a), Mode::Threat);
            a.escape_available = true;
            a.hunger = 0.97;
            assert_eq!(decide(a), Mode::Evade);
            a.cue.facing = Some(false);
            assert_eq!(
                decide(a),
                if species == Species::Phidippus {
                    Mode::Stalk
                } else {
                    Mode::Ambush
                }
            );
            a.threatened = true;
            assert_eq!(decide(a), Mode::Evade);
        }
        let mut wolf = assessment(Species::Trochosa);
        wolf.hunger = 0.95;
        wolf.cue.channel = Channel::Vibration;
        wolf.cue.facing = None;
        wolf.cue.size_ratio = None;
        assert_eq!(decide(wolf), Mode::Ambush);
        wolf.cue.airborne = true;
        assert_eq!(decide(wolf), Mode::Evade);
    }
}
