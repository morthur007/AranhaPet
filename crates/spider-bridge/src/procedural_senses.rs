//! Translation from procedural ecosystem types to the brain's sensory inputs.
use crate::procedural_gait::Species;
use spider_brain::senses::{PreyClass, SenseSpecies};
use spider_eco::ground::Kind;

pub(crate) fn profile(species: Species) -> SenseSpecies {
    match species {
        Species::Phidippus => SenseSpecies::Phidippus,
        Species::Trochosa => SenseSpecies::Trochosa,
        Species::Latrodectus => SenseSpecies::Latrodectus,
    }
}

pub(crate) fn prey_class(kind: Kind) -> PreyClass {
    match kind {
        Kind::Ant => PreyClass::Ant,
        Kind::Fly => PreyClass::Fly,
        Kind::Cricket => PreyClass::Cricket,
        Kind::Caterpillar => PreyClass::Caterpillar,
    }
}
