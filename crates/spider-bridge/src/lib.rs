//! Desktop boundary. The certified core and world never depend on this crate.
#![forbid(unsafe_code)]

// The existing example planner imports this crate by its external name.
extern crate self as spider_bridge;
pub mod r5_profile;

pub mod biology;
pub mod biomechanics;
pub mod brain_host;
pub mod capability_units;
pub mod cognition;
pub mod compact;
pub mod continuous;
pub mod continuous_session;
pub mod dynamic_jump;
pub mod eco_host;
pub mod envelope;
pub mod fixture;
pub mod free_runtime;
pub mod functional_profile;
pub mod invariants;
pub mod jump_runtime;
pub mod jump_world;
pub mod morphology;
pub mod motor_model;
pub mod planar_web;
pub mod preview;
pub mod procedural_gait;
mod procedural_habitat;
pub mod procedural_hunt;
pub mod procedural_life;
mod procedural_needs;
mod procedural_senses;
pub mod procedural_web;
pub mod research_rig;
pub mod scale;
pub mod shared_life;
pub mod social;
pub mod spatial_audit;
pub mod spatial_guard;
pub mod spatial_runtime;
pub mod species;

pub use scale::{
    CanonVec2, Scale, ScaleError, ScreenRect, ScreenVec2, ScreenWindow, ScreenWorld,
    ScreenWorldInput,
};
pub use species::{canonical_reach, CanonicalSpecies, Size};
