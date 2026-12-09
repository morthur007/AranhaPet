use spider_core::{
    biomechanics::{
        joint_angles, solve_leg, solve_leg_bounded, Anatomy, JointBounds, LegConstraints,
        LegRequest, SolveError,
    },
    vec3::Vec3,
};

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
fn workspace_sweep_preserves_lengths_and_explicitly_rejects() {
    let (base, limits) = fixture();
    let (mut pass, mut rejected, mut margin_rejected) = (0, 0, 0);
    for distance in 1..=240 {
        let mut req = base;
        req.foot = Vec3::new(f64::from(distance), 20.0, 0.0);
        req.outward = Vec3::new(req.foot.x, req.foot.y, 0.0);
        let free = solve_leg(req.hip, req.foot, req.outward, Vec3::UP, req.anatomy);
        let bounded = solve_leg_bounded(req, limits);
        assert_eq!(bounded, solve_leg_bounded(req, limits));
        if let Ok(g) = bounded {
            pass += 1;
            assert!(g.reach_margin >= limits.min_reach);
            assert!(g.joints[7].dist(req.foot) < 1e-9);
            assert!(!limits
                .bounds
                .violations(joint_angles(&g).expect("angles"))
                .iter()
                .any(|v| *v));
            for (p, len) in g.joints.windows(2).zip(req.anatomy.lengths) {
                assert!((p[0].dist(p[1]) - len).abs() < 1e-7 * len.max(1.0));
            }
        } else {
            rejected += 1;
            if free.is_ok_and(|g| g.reach_margin < limits.min_reach) {
                margin_rejected += 1;
                assert_eq!(bounded, Err(SolveError::Constraint));
            }
        }
    }
    assert!(pass > 0 && rejected > 0 && margin_rejected > 0);
}

#[test]
fn alternate_poles_recover_rate_constrained_poses_on_both_flanks() {
    for side in [-1.0, 1.0] {
        let (mut req, mut limits) = fixture();
        req.foot.y *= side;
        req.outward.y *= side;
        let axis = Vec3::UP.cross(req.outward).unit().expect("axis");
        for degrees in [5.0_f64, -5.0, 10.0, -10.0, 15.0, -15.0, 20.0, -20.0] {
            let (s, c) = degrees.to_radians().sin_cos();
            let previous = solve_leg(
                req.hip,
                req.foot,
                req.outward,
                Vec3::UP * c + axis * s,
                req.anatomy,
            )
            .expect("pole");
            req.previous = Some(previous);
            limits.max_segment_rate = 0.001;
            let g = solve_leg_bounded(req, limits).expect("alternate must recover");
            assert_eq!(g, previous);
            assert!(g.joints[7].dist(req.foot) < 1e-9);
        }
    }
}
