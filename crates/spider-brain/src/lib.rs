//! Pure deterministic canonical behavioural policy. No motor or world dependencies.
#![forbid(unsafe_code)]
mod config;
pub mod experience;
pub mod physiology;
mod policy;
pub mod senses;
mod types;
pub use config::*;
pub use policy::*;
pub use types::*;

pub const DT: f64 = 1.0 / 60.0;
pub const DECISION_TICKS: u64 = 6;
pub fn linear(x: f64) -> f64 {
    if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
pub fn quadratic(x: f64) -> f64 {
    let t = linear(x);
    t * t
}
pub fn smoothstep(x: f64) -> f64 {
    let t = linear(x);
    t * t * (3.0 - 2.0 * t)
}
pub fn step(x: f64, threshold: f64) -> f64 {
    if x.is_finite() && threshold.is_finite() && x >= threshold {
        1.0
    } else {
        0.0
    }
}
/// Arithmetic consideration-count compensation, retaining a zero veto.
pub fn utility(weight: f64, values: &[f64]) -> f64 {
    if values.is_empty() {
        return linear(weight);
    }
    let compensation = 1.0 - 1.0 / values.len() as f64;
    linear(weight)
        * values
            .iter()
            .map(|x| {
                let x = linear(*x);
                x + (1.0 - x) * compensation * x
            })
            .product::<f64>()
}
