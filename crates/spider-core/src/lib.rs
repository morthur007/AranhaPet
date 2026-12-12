//! Núcleo puro: sem I/O, sem threads, sem relógio. Convenções em `docs/SPEC.md`.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::float_cmp)]

pub mod angle;
pub mod biomechanics;
pub mod body;
pub mod brake_reach;
pub mod gait;
pub mod geometry;
pub mod ik;
pub mod invariants;
pub mod leg;
pub mod rng;
pub mod speed_governor;
pub mod vec2;
pub mod vec3;
pub mod walk_phase;

pub use body::{Body, BodyError, BodyLimits};
pub use gait::{
    BodyContour, FrameReport, GaitConfig, GaitGroup, LegPose, Simulation, SpeciesConfig,
};
pub use leg::{Leg, LegConfig, LegMode};
pub use vec2::Vec2;

/// Única forma permitida de comparar floats.
#[must_use]
pub fn approx_eq(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[cfg(test)]
mod tests {
    use super::approx_eq;

    #[test]
    fn approx_eq_basics() {
        assert!(approx_eq(1.0, 1.0 + 1e-12, 1e-9));
        assert!(!approx_eq(1.0, 1.1, 1e-9));
        assert!(!approx_eq(f64::NAN, 1.0, 1e-9));
    }
}
