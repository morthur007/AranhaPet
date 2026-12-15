use crate::vec3::Vec3;

pub const SEGMENTS: [&str; 7] = [
    "coxa",
    "trochanter",
    "femur",
    "patella",
    "tibia",
    "metatarsus",
    "tarsus",
];
const EPS: f64 = 1e-9;

/// Fixed lengths and radii in canonical units, proximal to distal.
/// The secondary bends are preferred fixed internal deflections, not joint limits.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Anatomy {
    pub lengths: [f64; 7],
    pub radii: [f64; 7],
    pub proximal_bend: f64,
    pub distal_bend: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SolveError {
    InvalidInput,
    Singular,
    Unreachable,
    /// No sampled pose satisfies the explicit hard constraints.
    Constraint,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LegGeometry {
    pub joints: [Vec3; 8],
    /// Distance to nearest radial workspace boundary of the reduced chain.
    pub reach_margin: f64,
}

impl Anatomy {
    pub fn validate(self) -> bool {
        self.lengths.iter().all(|x| x.is_finite() && *x > EPS)
            && self
                .radii
                .iter()
                .zip(self.lengths)
                .all(|(r, l)| r.is_finite() && *r > 0.0 && *r < l)
            && [self.proximal_bend, self.distal_bend]
                .iter()
                .all(|x| x.is_finite() && x.abs() < 1.4)
    }
}

fn effective(a: f64, b: f64, bend: f64) -> f64 {
    (a * a + b * b + 2.0 * a * b * bend.cos()).sqrt()
}

fn intermediate(
    a: Vec3,
    b: Vec3,
    l1: f64,
    l2: f64,
    plane: Vec3,
    sign: f64,
) -> Result<Vec3, SolveError> {
    let d = b - a;
    let n = d.len();
    let u = d.unit().ok_or(SolveError::Singular)?;
    let q = plane.cross(u).unit().ok_or(SolveError::Singular)?;
    let x = (n * n + l1 * l1 - l2 * l2) / (2.0 * n);
    let h = (l1 * l1 - x * x).max(0.0).sqrt();
    Ok(a + u * x + q * (h * sign))
}

/// Analytic reduced-chain IK: coxa/trochanter follow the outward body-plane
/// direction, tarso points to the contact, and two bent rigid pairs close the
/// remaining chain. All seven lengths are retained. No target clamping.
/// The pole chooses the knee half-plane; callers can use previous pose to
/// construct a continuous pole. Failure is explicit, not a fake contact.
pub fn solve_leg(
    hip: Vec3,
    foot: Vec3,
    outward: Vec3,
    pole: Vec3,
    anatomy: Anatomy,
) -> Result<LegGeometry, SolveError> {
    if !anatomy.validate() || ![hip, foot, outward, pole].iter().all(|p| p.is_finite()) {
        return Err(SolveError::InvalidInput);
    }
    let l = anatomy.lengths;
    let out = outward.unit().ok_or(SolveError::Singular)?;
    let coxa = hip + out * l[0];
    let troch = coxa + out * l[1];
    // Tarsus slopes downward and outward; its distal endpoint is the anchor.
    let tip_dir = (out + Vec3::UP * -1.0).unit().ok_or(SolveError::Singular)?;
    let ankle = foot - tip_dir * l[6];
    let delta = ankle - troch;
    let d = delta.len();
    let u = delta.unit().ok_or(SolveError::Singular)?;
    let a = effective(l[2], l[3], anatomy.proximal_bend);
    let b = effective(l[4], l[5], anatomy.distal_bend);
    let margin = (d - (a - b).abs()).min(a + b - d);
    if !margin.is_finite() {
        return Err(SolveError::InvalidInput);
    }
    if margin < -EPS {
        return Err(SolveError::Unreachable);
    }
    let up = (pole - u * pole.dot(u))
        .unit()
        .ok_or(SolveError::Singular)?;
    let plane = u.cross(up);
    let x = (d * d + a * a - b * b) / (2.0 * d);
    let knee = troch + u * x + up * (a * a - x * x).max(0.0).sqrt();
    let femur = intermediate(
        troch,
        knee,
        l[2],
        l[3],
        plane,
        anatomy.proximal_bend.signum(),
    )?;
    let tibia = intermediate(knee, ankle, l[4], l[5], plane, anatomy.distal_bend.signum())?;
    let joints = [hip, coxa, troch, femur, knee, tibia, ankle, foot];
    if !joints.iter().all(|p| p.is_finite())
        || joints
            .windows(2)
            .zip(l)
            .any(|(p, len)| (p[0].dist(p[1]) - len).abs() > 1e-7 * len.max(1.0))
    {
        return Err(SolveError::InvalidInput);
    }
    Ok(LegGeometry {
        joints,
        reach_margin: margin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn anatomy() -> Anatomy {
        Anatomy {
            lengths: [8.0, 6.0, 65.0, 20.0, 45.0, 30.0, 10.0],
            radii: [2.0; 7],
            proximal_bend: 0.2,
            distal_bend: -0.2,
        }
    }
    #[test]
    fn rigid_lengths_and_contact() {
        let a = anatomy();
        let hip = Vec3::new(0.0, 0.0, 30.0);
        let foot = Vec3::new(120.0, 20.0, 0.0);
        let p = solve_leg(hip, foot, Vec3::new(1.0, 0.0, 0.0), Vec3::UP, a).expect("reachable");
        assert!(p.joints[7].dist(foot) < 1e-9);
        for (s, l) in p.joints.windows(2).zip(a.lengths) {
            assert!((s[0].dist(s[1]) - l).abs() < 1e-8);
        }
    }
    #[test]
    fn unreachable_is_not_clamped() {
        assert_eq!(
            solve_leg(
                Vec3::UP,
                Vec3::new(1000.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::UP,
                anatomy()
            ),
            Err(SolveError::Unreachable)
        );
    }
    #[test]
    fn mirror_preserves_lengths_and_shape() {
        let hip = Vec3::new(0.0, 0.0, 30.0);
        let out = Vec3::new(1.0, 0.0, 0.0);
        let p =
            solve_leg(hip, Vec3::new(120.0, 20.0, 0.0), out, Vec3::UP, anatomy()).expect("left");
        let q =
            solve_leg(hip, Vec3::new(120.0, -20.0, 0.0), out, Vec3::UP, anatomy()).expect("right");
        for (a, b) in p.joints.iter().zip(q.joints) {
            assert!(Vec3::new(a.x, -a.y, a.z).dist(b) < 1e-8);
        }
    }
}
