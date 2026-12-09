//! B4 candidate profiles; preserve the B3 sidecar and canonical gait intact.
use crate::{
    biomechanics::{load_shadow_candidate, AnatomyOverrides},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::biomechanics::{compact_generic, JointBounds, LegConstraints, Shadow3D};
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct CompactCandidate {
    pub id: &'static str,
    pub outer: f64,
    pub inner: f64,
}

pub const CANDIDATES: [CompactCandidate; 3] = [
    CompactCandidate {
        id: "compact145-110",
        outer: 1.45,
        inner: 1.10,
    },
    CompactCandidate {
        id: "compact150-115",
        outer: 1.50,
        inner: 1.15,
    },
    CompactCandidate {
        id: "compact155-120",
        outer: 1.55,
        inner: 1.20,
    },
];

pub fn constraints(limits: AuditLimits) -> LegConstraints {
    LegConstraints {
        bounds: JointBounds {
            min: limits.min_deg.map(f64::to_radians),
            max: limits.max_deg.map(f64::to_radians),
        },
        min_reach: limits.min_reach,
        max_segment_rate: limits.max_segment_rate_deg_s.to_radians(),
    }
}

/// None is the unchanged B3 bounded110 reference. Compact factors are
/// relative to the original planar total lengths, not to bounded110.
pub fn load_candidate(
    species: &CanonicalSpecies,
    anatomy: &Path,
    limits: AuditLimits,
    candidate: Option<CompactCandidate>,
) -> Result<Shadow3D, String> {
    let mut shadow = load_shadow_candidate(
        species,
        anatomy,
        AnatomyOverrides {
            height: Some(32.0),
            length_factor: Some(if candidate.is_some() { 1.0 } else { 1.10 }),
            proximal_bend: Some(0.18),
            distal_bend: Some(-0.22),
        },
    )?;
    if let Some(c) = candidate {
        shadow = shadow.with_attachments(compact_generic(c.outer, c.inner))?;
    }
    shadow.with_constraints(constraints(limits))
}
