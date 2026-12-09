//! Desktop boundary. The certified core and world never depend on this crate.
#![forbid(unsafe_code)]

pub mod scale;
pub mod species;
pub mod fixture;

pub use scale::{CanonVec2, Scale, ScaleError, ScreenRect, ScreenVec2, ScreenWindow, ScreenWorld};
pub use species::{canonical_reach, CanonicalSpecies, Size};
