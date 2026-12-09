//! Explicit opt-in sidecar. Existing strict species loader and scale untouched.
use crate::CanonicalSpecies;
use serde::Deserialize;
use spider_core::biomechanics::{Anatomy, Frame3D, LegProfile, PoseConfig, Shadow3D};
use spider_runtime::RuntimeFrame;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    height: f64,
    bob: f64,
    pitch_gain: f64,
    roll_gain: f64,
    abdomen_gain: f64,
    frequency: f64,
    damping: f64,
    max_tilt: f64,
    min_capsule_clearance: f64,
    length_factor: f64,
    fractions: [f64; 7],
    radii: [f64; 7],
    proximal_bend: f64,
    distal_bend: f64,
    hip_z: f64,
}

/// Length fractions are relative to the legacy l1+l2 times an explicit
/// experimental factor. This does not redefine canonical planar reach.
pub fn load_shadow(species: &CanonicalSpecies, path: &Path) -> Result<Shadow3D, String> {
    load_shadow_candidate(species, path, AnatomyOverrides::default())
}

/// Optional experimental overrides; never modify the canonical species.
#[derive(Debug, Clone, Copy, Default)]
pub struct AnatomyOverrides {
    pub height: Option<f64>,
    pub length_factor: Option<f64>,
    pub proximal_bend: Option<f64>,
    pub distal_bend: Option<f64>,
}

pub fn load_shadow_candidate(
    species: &CanonicalSpecies,
    path: &Path,
    overrides: AnatomyOverrides,
) -> Result<Shadow3D, String> {
    let mut source: Source = ron::from_str(
        &std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?,
    )
    .map_err(|e| e.to_string())?;
    source.height = overrides.height.unwrap_or(source.height);
    source.length_factor = overrides.length_factor.unwrap_or(source.length_factor);
    source.proximal_bend = overrides.proximal_bend.unwrap_or(source.proximal_bend);
    source.distal_bend = overrides.distal_bend.unwrap_or(source.distal_bend);
    if !source.length_factor.is_finite()
        || source.length_factor <= 0.0
        || !source.fractions.iter().all(|v| v.is_finite() && *v > 0.0)
        || (source.fractions.iter().sum::<f64>() - 1.0).abs() > 1e-9
    {
        return Err("invalid anatomy fractions/length factor".into());
    }
    let gait = &species.loaded().gait;
    let profiles = gait
        .legs
        .iter()
        .map(|l| LegProfile {
            name: l.name.clone(),
            hip_z: source.hip_z,
            anatomy: Anatomy {
                lengths: source
                    .fractions
                    .map(|f| f * (l.l1 + l.l2) * source.length_factor),
                radii: source.radii,
                proximal_bend: source.proximal_bend,
                distal_bend: source.distal_bend,
            },
        })
        .collect();
    Shadow3D::new(
        PoseConfig {
            height: source.height,
            bob: source.bob,
            pitch_gain: source.pitch_gain,
            roll_gain: source.roll_gain,
            abdomen_gain: source.abdomen_gain,
            frequency: source.frequency,
            damping: source.damping,
            max_tilt: source.max_tilt,
            max_foot_speed: gait.gait.max_foot_speed,
            min_capsule_clearance: source.min_capsule_clearance,
        },
        profiles,
    )
}

/// Adapter for navigation and brain hosts (after a successful Runtime tick).
/// Keep a separate observer for each simulation; never reuse across resets.
pub fn observe_runtime(
    shadow: &mut Shadow3D,
    frame: &RuntimeFrame,
    dt: f64,
) -> Result<Frame3D, String> {
    shadow.observe(&frame.frame, dt, frame.world_update.delta)
}
