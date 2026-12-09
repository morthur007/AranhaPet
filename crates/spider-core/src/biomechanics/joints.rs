//! Unsigned deflections between adjacent anatomical segments, zero = straight.
//! These are diagnostic bounds, not independent anatomical hinge constraints.
use super::LegGeometry;

pub const JOINT_NAMES: [&str; 6] = [
    "coxa_trochanter",
    "trochanter_femur",
    "femur_patella",
    "patella_tibia",
    "tibia_metatarsus",
    "metatarsus_tarsus",
];
pub type JointAngles = [f64; 6];

pub fn joint_angles(geometry: &LegGeometry) -> Option<JointAngles> {
    let mut result = [0.0; 6];
    for (angle, points) in result.iter_mut().zip(geometry.joints.windows(3)) {
        let a = (points[1] - points[0]).unit()?;
        let b = (points[2] - points[1]).unit()?;
        // atan2 is well conditioned near straight and folded configurations.
        *angle = a.cross(b).len().atan2(a.dot(b));
    }
    Some(result)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointBounds {
    pub min: JointAngles,
    pub max: JointAngles,
}
impl JointBounds {
    pub fn valid(self) -> bool {
        self.min.iter().zip(self.max).all(|(lo, hi)| {
            lo.is_finite()
                && hi.is_finite()
                && *lo >= 0.0
                && *lo <= hi
                && hi <= std::f64::consts::PI
        })
    }
    pub fn violations(self, angles: JointAngles) -> [bool; 6] {
        std::array::from_fn(|i| {
            !angles[i].is_finite()
                || angles[i] < self.min[i] - 1e-8
                || angles[i] > self.max[i] + 1e-8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vec3::Vec3;

    #[test]
    fn straight_and_right_angle() {
        let mut joints = std::array::from_fn(|i| Vec3::new(i as f64, 0.0, 0.0));
        for (i, p) in joints.iter_mut().enumerate().skip(4) {
            *p = Vec3::new(3.0, (i - 3) as f64, 0.0);
        }
        let a = joint_angles(&LegGeometry {
            joints,
            reach_margin: 1.0,
        })
        .expect("angles");
        assert!(a[1].abs() < 1e-12);
        assert!((a[2] - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let limits = JointBounds {
            min: [0.0; 6],
            max: [1.0; 6],
        };
        assert!(limits.valid());
        assert_eq!(limits.violations(a).iter().filter(|v| **v).count(), 1);
    }
}
