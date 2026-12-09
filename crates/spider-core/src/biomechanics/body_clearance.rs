//! Conservative sampled capsule/ellipsoid separation for the compact rig.
//! A positive supporting-plane gap proves separation; a nonpositive gap
//! is rejected (it is not necessarily an exact penetration depth).
use super::{Frame3D, PROSOMA_RADII};
use crate::vec3::Vec3;

pub const ABDOMEN_CENTER: Vec3 = Vec3::new(-66.0, 0.0, 0.0);
pub const ABDOMEN_RADII: Vec3 = Vec3::new(53.0, 34.0, 25.0);
const EPS: f64 = 1e-8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyClearance {
    pub min_leg_gap: f64,
    pub min_floor_gap: f64,
}

fn divide(p: Vec3, r: Vec3) -> Vec3 {
    Vec3::new(p.x / r.x, p.y / r.y, p.z / r.z)
}

fn multiply(p: Vec3, r: Vec3) -> Vec3 {
    Vec3::new(p.x * r.x, p.y * r.y, p.z * r.z)
}

/// Separating plane at the nearest point of the scaled segment to the origin.
/// Transform the normal back into physical coordinates before subtracting
/// the capsule radius. This is a lower bound, not a signed Euclidean distance.
pub fn capsule_ellipsoid_gap(a: Vec3, b: Vec3, radius: f64, radii: Vec3) -> Option<f64> {
    if !a.is_finite()
        || !b.is_finite()
        || !radius.is_finite()
        || radius < 0.0
        || !radii.is_finite()
        || radii.x <= 0.0
        || radii.y <= 0.0
        || radii.z <= 0.0
    {
        return None;
    }
    let start = divide(a, radii);
    let delta = divide(b, radii) - start;
    let d2 = delta.dot(delta);
    let t = if d2 > EPS * EPS {
        (-start.dot(delta) / d2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = start + delta * t;
    let n = divide(q, radii).unit()?;
    let gap = a.dot(n).min(b.dot(n)) - multiply(n, radii).len() - radius;
    gap.is_finite().then_some(gap)
}

fn inverse_rotate(p: Vec3, roll: f64, pitch: f64, yaw: f64) -> Vec3 {
    p.rotate(0.0, 0.0, -yaw)
        .rotate(0.0, -pitch, 0.0)
        .rotate(-roll, 0.0, 0.0)
}

/// Check the selected compact body. Only the prosoma/first coxa connection
/// is intentional: root inside, centerline moving outward, distal end clear.
/// No exception for the abdomen or other segments, including the rear coxae.
pub fn check_body_clearance(frame: &Frame3D) -> Result<BodyClearance, String> {
    let body = frame.body;
    let local = |p| inverse_rotate(p - body.origin, body.roll, body.pitch, body.yaw);
    let abdomen_local = |p| {
        inverse_rotate(
            p - ABDOMEN_CENTER,
            0.0,
            body.abdomen_pitch,
            body.abdomen_yaw,
        )
    };
    let up = inverse_rotate(Vec3::UP, body.roll, body.pitch, body.yaw);
    let abd_up = inverse_rotate(up, 0.0, body.abdomen_pitch, body.abdomen_yaw);
    let floor = (body.origin.z - multiply(up, PROSOMA_RADII).len())
        .min(body.transform(ABDOMEN_CENTER).z - multiply(abd_up, ABDOMEN_RADII).len());
    if !floor.is_finite() || floor < -EPS {
        return Err(format!("body floor tick {}: {floor:.9}", frame.tick));
    }
    let mut minimum = f64::INFINITY;
    for leg in &frame.legs {
        let g = leg
            .geometry
            .as_ref()
            .map_err(|e| format!("body gate {}: {e:?}", leg.name))?;
        for (i, pair) in g.joints.windows(2).enumerate() {
            let (a, b) = (local(pair[0]), local(pair[1]));
            let r = leg.anatomy.radii[i];
            let start = divide(a, PROSOMA_RADII);
            let end = divide(b, PROSOMA_RADII);
            let prosoma_gap = if i == 0 {
                if start.len() > 1.0 + EPS || start.dot(end - start) <= 0.0 {
                    return Err(format!(
                        "invalid coxa attachment {} tick {}",
                        leg.name, frame.tick
                    ));
                }
                // The distal sphere must already be outside the prosoma.
                capsule_ellipsoid_gap(b, b, r, PROSOMA_RADII)
            } else {
                capsule_ellipsoid_gap(a, b, r, PROSOMA_RADII)
            };
            let abdomen_gap =
                capsule_ellipsoid_gap(abdomen_local(a), abdomen_local(b), r, ABDOMEN_RADII);
            for (part, gap) in [("prosoma", prosoma_gap), ("abdomen", abdomen_gap)] {
                let gap = gap.ok_or_else(|| {
                    format!("indeterminate {part} clearance {} segment {i}", leg.name)
                })?;
                if gap <= EPS {
                    return Err(format!(
                        "body {part} {} segment {i} tick {} gap {gap:.9}",
                        leg.name, frame.tick
                    ));
                }
                minimum = minimum.min(gap);
            }
        }
    }
    if frame.legs.len() != 8 || !minimum.is_finite() {
        return Err("body gate requires eight valid legs".into());
    }
    Ok(BodyClearance {
        min_leg_gap: minimum,
        min_floor_gap: floor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_gap_detects_overlap_and_proves_separation() {
        let r = Vec3::new(10.0, 8.0, 6.0);
        let a = Vec3::new(15.0, -1.0, 0.0);
        let b = Vec3::new(15.0, 1.0, 0.0);
        let gap = capsule_ellipsoid_gap(a, b, 2.0, r).expect("separation");
        assert!((gap - 3.0).abs() < 1e-9);
        assert!(capsule_ellipsoid_gap(Vec3::new(9.0, 0.0, 0.0), b, 2.0, r).expect("overlap") < 0.0);
        assert!(capsule_ellipsoid_gap(Vec3::ZERO, Vec3::ZERO, 2.0, r).is_none());
    }

    #[test]
    fn rotation_inverse_preserves_point() {
        let p = Vec3::new(-42.0, 19.0, 6.0);
        assert!(inverse_rotate(p.rotate(0.12, -0.09, 1.4), 0.12, -0.09, 1.4).dist(p) < 1e-9);
    }
}
