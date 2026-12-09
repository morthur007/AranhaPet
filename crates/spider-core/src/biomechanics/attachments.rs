//! Anatomical roots are independent of the planar gait's virtual hips.
use crate::vec3::Vec3;

/// Same diagnostic prosoma dimensions as the existing SVG/OBJ/WebGL geometry.
pub const PROSOMA_RADII: Vec3 = Vec3::new(45.0, 38.0, 23.0);

#[derive(Debug, Clone, PartialEq)]
pub struct LegAttachment {
    pub name: String,
    pub local: Vec3,
    /// Multiplier relative to the lengths of the observer's input profile.
    pub length_factor: f64,
}

/// Normalized ellipsoid radius; 1 is the surface, < 1 is inside.
pub fn prosoma_radius(p: Vec3) -> f64 {
    Vec3::new(
        p.x / PROSOMA_RADII.x,
        p.y / PROSOMA_RADII.y,
        p.z / PROSOMA_RADII.z,
    )
    .len()
}

/// Generic rig: four roots on each flank, front to rear. Keep the coxa
/// origin slightly inside the visible prosoma, not floating outside it.
/// This is an experimental geometry, not a measured species-specific rig.
pub fn compact_generic(outer: f64, inner: f64) -> Vec<LegAttachment> {
    let mut roots = Vec::with_capacity(8);
    for (side, sign) in [("L", -1.0), ("R", 1.0)] {
        for (i, x) in [27.0_f64, 9.0, -9.0, -27.0].into_iter().enumerate() {
            let y = sign * 0.96 * PROSOMA_RADII.y
                * (1.0 - (x / PROSOMA_RADII.x).powi(2)).sqrt();
            roots.push(LegAttachment {
                name: format!("{side}{}", i + 1),
                local: Vec3::new(x, y, 0.0),
                length_factor: if i == 0 || i == 3 { outer } else { inner },
            });
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_are_inside_surface_and_mirrored() {
        let roots = compact_generic(1.45, 1.10);
        assert_eq!(roots.len(), 8);
        for (a, b) in roots[..4].iter().zip(&roots[4..]) {
            let r = prosoma_radius(a.local);
            assert!((0.95..1.0).contains(&r));
            assert!(Vec3::new(a.local.x, -a.local.y, a.local.z).dist(b.local) < 1e-10);
            assert!((a.length_factor - b.length_factor).abs() < 1e-10);
        }
        for (i, a) in roots.iter().enumerate() {
            for b in &roots[i + 1..] {
                // 6 u capsule gap plus two 3 u root radii.
                assert!(a.local.dist(b.local) >= 12.0);
            }
        }
    }
}
