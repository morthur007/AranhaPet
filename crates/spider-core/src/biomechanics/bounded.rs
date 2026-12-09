//! Deterministic, constrained search around the analytic reduced-chain IK.
//! This is not a general seven-joint optimizer or a motor controller.
use super::{joint_angles, solve_leg, Anatomy, JointBounds, LegGeometry, SolveError};
use crate::vec3::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegConstraints {
    pub bounds: JointBounds,
    pub min_reach: f64,
    /// Absolute segment-direction rate in world coordinates, rad/s.
    pub max_segment_rate: f64,
}

impl LegConstraints {
    pub fn valid(self) -> bool {
        self.bounds.valid()
            && self.min_reach.is_finite()
            && self.min_reach >= 0.0
            && self.max_segment_rate.is_finite()
            && self.max_segment_rate > 0.0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LegRequest {
    pub hip: Vec3,
    pub foot: Vec3,
    pub outward: Vec3,
    pub anatomy: Anatomy,
    pub previous: Option<LegGeometry>,
    pub dt: f64,
}

fn max_delta(a: &LegGeometry, b: &LegGeometry) -> Option<f64> {
    let mut max = 0.0_f64;
    for (aa, bb) in a.joints.windows(2).zip(b.joints.windows(2)) {
        let u = (aa[1] - aa[0]).unit()?;
        let v = (bb[1] - bb[0]).unit()?;
        max = max.max(u.dot(v).clamp(-1.0, 1.0).acos());
    }
    Some(max)
}

fn admissible(g: &LegGeometry, req: LegRequest, limits: LegConstraints) -> Option<f64> {
    if g.reach_margin < limits.min_reach
        || g.joints.iter().any(|p| p.z < -1e-8)
        || limits
            .bounds
            .violations(joint_angles(g)?)
            .iter()
            .any(|v| *v)
    {
        return None;
    }
    let delta = match req.previous {
        Some(prev) => max_delta(&prev, g)?,
        None => 0.0,
    };
    if delta / req.dt > limits.max_segment_rate {
        return None;
    }
    Some(delta)
}

fn pole(outward: Vec3, deg: f64) -> Result<Vec3, SolveError> {
    let side = Vec3::UP.cross(outward).unit().ok_or(SolveError::Singular)?;
    let (s, c) = deg.to_radians().sin_cos();
    Ok(Vec3::UP * c + side * s)
}

/// Try the original pole first. If it violates a hard constraint, search a
/// finite set of alternate poles. Select the admissible pose with the smallest
/// absolute segment-direction change, then smallest pole deflection. Keep the
/// original contact and rigid lengths in all cases. No valid pose => explicit
/// failure, not a clamped target or an unchecked fallback. Inter-leg collisions
/// remain a separate whole-frame check; this local search cannot certify them.
pub fn solve_leg_bounded(
    req: LegRequest,
    limits: LegConstraints,
) -> Result<LegGeometry, SolveError> {
    if !limits.valid() || !req.dt.is_finite() || req.dt <= 0.0 {
        return Err(SolveError::InvalidInput);
    }
    let base = solve_leg(req.hip, req.foot, req.outward, Vec3::UP, req.anatomy);
    match base {
        Ok(g) => {
            // Pole rotation cannot change this radial margin.
            if g.reach_margin < limits.min_reach {
                return Err(SolveError::Constraint);
            }
            if admissible(&g, req, limits).is_some() {
                return Ok(g);
            }
        }
        Err(SolveError::Singular) => {}
        Err(e) => return Err(e),
    }
    let mut best: Option<(f64, f64, LegGeometry)> = None;
    for deg in [5.0_f64, -5.0, 10.0, -10.0, 15.0, -15.0, 20.0, -20.0] {
        let p = pole(req.outward, deg)?;
        let Ok(g) = solve_leg(req.hip, req.foot, req.outward, p, req.anatomy) else {
            continue;
        };
        let Some(delta) = admissible(&g, req, limits) else {
            continue;
        };
        let key = (delta, deg.abs());
        if best
            .as_ref()
            .is_none_or(|(d, a, _)| key.0.total_cmp(d).then(key.1.total_cmp(a)).is_lt())
        {
            best = Some((key.0, key.1, g));
        }
    }
    best.map(|(_, _, g)| g).ok_or(SolveError::Constraint)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (LegRequest, LegConstraints) {
        let req = LegRequest {
            hip: Vec3::new(0.0, 0.0, 32.0),
            foot: Vec3::new(120.0, 20.0, 0.0),
            outward: Vec3::new(120.0, 20.0, 0.0),
            anatomy: Anatomy {
                lengths: [8.0, 6.0, 65.0, 20.0, 45.0, 30.0, 10.0],
                radii: [2.0; 7],
                proximal_bend: 0.2,
                distal_bend: -0.2,
            },
            previous: None,
            dt: 1.0 / 60.0,
        };
        let limits = LegConstraints {
            bounds: JointBounds {
                min: [0.0; 6],
                max: [std::f64::consts::PI; 6],
            },
            min_reach: 8.0,
            max_segment_rate: 720.0_f64.to_radians(),
        };
        (req, limits)
    }

    #[test]
    fn nominal_pose_is_unchanged() {
        let (req, limits) = fixture();
        let original =
            solve_leg(req.hip, req.foot, req.outward, Vec3::UP, req.anatomy).expect("nominal pose");
        assert_eq!(solve_leg_bounded(req, limits), Ok(original));
    }

    #[test]
    fn hard_bounds_reject_instead_of_moving_contact() {
        let (req, mut limits) = fixture();
        limits.bounds.max = [0.0; 6];
        assert_eq!(solve_leg_bounded(req, limits), Err(SolveError::Constraint));
        limits.bounds.max = [std::f64::consts::PI; 6];
        limits.min_reach = 1000.0;
        assert_eq!(solve_leg_bounded(req, limits), Err(SolveError::Constraint));
    }

    #[test]
    fn alternate_pole_preserves_previous_pose_under_tight_rate() {
        let (mut req, mut limits) = fixture();
        let previous = solve_leg(
            req.hip,
            req.foot,
            req.outward,
            pole(req.outward, 15.0).expect("pole"),
            req.anatomy,
        )
        .expect("alternate pose");
        req.previous = Some(previous);
        limits.max_segment_rate = 0.001;
        let result = solve_leg_bounded(req, limits).expect("continuous pose");
        assert_eq!(result, previous);
        assert!(result.joints[7].dist(req.foot) < 1e-9);
        for (p, len) in result.joints.windows(2).zip(req.anatomy.lengths) {
            assert!((p[0].dist(p[1]) - len).abs() < 1e-7);
        }
    }
}
