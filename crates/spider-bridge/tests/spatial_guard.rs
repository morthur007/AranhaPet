use spider_bridge::{
    compact::{load_candidate, CANDIDATES},
    spatial_audit::AuditLimits,
    spatial_guard::{guarded_step, Disposition},
    CanonicalSpecies,
};
use spider_core::{biomechanics::Shadow3D, Body, BodyLimits, Simulation, Vec2};
use spider_world::motor::{MotorController, MotorIntent};
use std::path::PathBuf;

fn fixture() -> (Simulation, MotorController, Shadow3D, AuditLimits) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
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
    let motor =
        MotorController::new(loaded.nav.motor.clone().expect("motor config"), &sim).expect("motor");
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits");
    let mut observer = load_candidate(
        &species,
        &root.join("species/anatomy/generic.ron"),
        limits,
        Some(CANDIDATES[1]),
    )
    .expect("observer");
    observer
        .observe(&sim.initial_frame().expect("initial"), sim.dt, Vec2::ZERO)
        .expect("initial pose");
    (sim, motor, observer, limits)
}

#[test]
fn accepted_tick_matches_unmodified_motor_and_observer() {
    let (mut sim, mut motor, mut observer, limits) = fixture();
    let (mut expected_sim, mut expected_motor, mut expected_observer) =
        (sim.clone(), motor.clone(), observer.clone());
    let intent = MotorIntent::Walk {
        v: 45.0,
        omega: 0.0,
    };
    let expected_planar = expected_motor
        .step(&mut expected_sim, intent)
        .expect("reference motor");
    let expected_spatial = expected_observer
        .observe(&expected_planar, expected_sim.dt, Vec2::ZERO)
        .expect("reference observer");
    let actual =
        guarded_step(&mut sim, &mut motor, &mut observer, intent, limits).expect("accepted");
    assert_eq!(actual.disposition, Disposition::Requested);
    assert_eq!(actual.planar, expected_planar);
    assert_eq!(actual.spatial, expected_spatial);
    assert_eq!(sim.trajectory_hash(), expected_sim.trajectory_hash());
}

#[test]
fn failure_brakes_from_original_and_double_failure_is_atomic() {
    let (mut sim, mut motor, mut observer, mut limits) = fixture();
    let (mut expected_sim, mut expected_motor, mut expected_observer) =
        (sim.clone(), motor.clone(), observer.clone());
    let intent = MotorIntent::Walk {
        v: 45.0,
        omega: 0.0,
    };
    // Force both previews to fail by making reach margin impossible.
    let normal = limits;
    limits.min_reach = 1000.0;
    assert!(guarded_step(&mut sim, &mut motor, &mut observer, intent, limits).is_err());
    assert_eq!(sim, expected_sim);
    assert_eq!(motor, expected_motor);
    // A deliberately tight direction-rate audit rejects movement from rest
    // while preserving the valid stationary posture.
    limits = normal;
    limits.max_segment_rate_deg_s = 0.01;
    let expected_planar = expected_motor
        .step(&mut expected_sim, MotorIntent::Stop)
        .expect("reference brake");
    let expected_spatial = expected_observer
        .observe(&expected_planar, expected_sim.dt, Vec2::ZERO)
        .expect("reference pose");
    let actual = guarded_step(&mut sim, &mut motor, &mut observer, intent, limits).expect("brake");
    assert!(matches!(actual.disposition, Disposition::Brake { .. }));
    assert_eq!(actual.planar, expected_planar);
    assert_eq!(actual.spatial, expected_spatial);
    assert_eq!(sim, expected_sim);
    assert_eq!(motor, expected_motor);
}
