use spider_bridge::{
    compact::{constraints, load_candidate, CANDIDATES},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{
        jump::{
            plan_jump, JumpPhase, FLIGHT_END, GRAVITY, JUMP_DT, JUMP_END, LAND_END, LAUNCH_END,
            PREP_END,
        },
        Frame3D,
    },
    vec3::Vec3,
    Body, BodyLimits, Simulation, Vec2,
};
use std::path::Path;

fn fixture() -> (Frame3D, AuditLimits) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
    let loaded = species.loaded();
    let mut sim = Simulation::new(
        Body::new(Vec2::ZERO, 0.0),
        BodyLimits {
            max_accel: loaded.nav.max_accel,
            max_decel: loaded.nav.max_decel,
            max_omega: loaded.nav.max_omega,
        },
        loaded.gait.clone(),
        1.0 / 60.0,
    )
    .expect("simulation");
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits");
    let mut shadow = load_candidate(
        &species,
        &root.join("species/anatomy/generic.ron"),
        limits,
        Some(CANDIDATES[0]),
    )
    .expect("anatomy");
    (
        shadow
            .observe(&sim.initial_frame().expect("initial"), sim.dt, Vec2::ZERO)
            .expect("pose"),
        limits,
    )
}

#[test]
fn jump_has_grounded_propulsion_ballistic_flight_and_front_landing() {
    let (start, limits) = fixture();
    let plan = plan_jump(&start, 70.0, constraints(limits), limits.min_gap, 900.0).expect("jump");
    assert_eq!(plan.samples.len(), JUMP_END as usize + 1);
    assert_eq!(plan.samples[0].pose.legs, start.legs);
    assert_eq!(plan.samples[PREP_END as usize].phase, JumpPhase::Launch);
    assert_eq!(plan.samples[LAUNCH_END as usize].phase, JumpPhase::Flight);
    assert_eq!(plan.samples[FLIGHT_END as usize].phase, JumpPhase::Land);
    assert_eq!(plan.samples[LAND_END as usize].phase, JumpPhase::Recover);
    for (i, s) in plan.samples.iter().enumerate() {
        let front = |name: &str| matches!(name, "L1" | "L2" | "R1" | "R2");
        for (leg, original) in s.pose.legs.iter().zip(&start.legs) {
            let expected = if front(&leg.name) {
                i == 0 || i >= FLIGHT_END as usize
            } else {
                i < LAUNCH_END as usize || i >= LAND_END as usize
            };
            assert_eq!(leg.stance, expected);
            if leg.stance && !front(&leg.name) && i < LAUNCH_END as usize {
                assert_eq!(leg.target, original.target);
            }
            if leg.stance && i >= FLIGHT_END as usize {
                assert!(leg.target.dist(original.target + Vec3::new(70.0, 0.0, 0.0)) < 1e-7);
            }
        }
    }
    let flight = &plan.samples[LAUNCH_END as usize..=FLIGHT_END as usize];
    for pair in flight.windows(2) {
        assert!((pair[1].velocity.z - pair[0].velocity.z + GRAVITY * JUMP_DT).abs() < 1e-8);
        assert!((pair[1].velocity.x - pair[0].velocity.x).abs() < 1e-8);
    }
    let last = plan.samples.last().expect("last");
    assert!(last.velocity.len() < 1e-8);
    assert!(
        last.pose
            .body
            .origin
            .dist(start.body.origin + Vec3::new(70.0, 0.0, 0.0))
            < 1e-8
    );
    assert!(plan.metrics.min_rear_extension > 0.0 && plan.metrics.min_front_compression > 0.0);
    assert_eq!(
        plan,
        plan_jump(&start, 70.0, constraints(limits), limits.min_gap, 900.0).expect("deterministic")
    );
}

#[test]
fn jump_rejects_unsupported_requests_without_mutating_start() {
    let (start, limits) = fixture();
    let snapshot = start.clone();
    for distance in [f64::NAN, 0.0, 101.0] {
        assert!(plan_jump(&start, distance, constraints(limits), limits.min_gap, 900.0).is_err());
    }
    assert!(plan_jump(&start, 70.0, constraints(limits), limits.min_gap, 1.0).is_err());
    assert_eq!(start, snapshot);
}
