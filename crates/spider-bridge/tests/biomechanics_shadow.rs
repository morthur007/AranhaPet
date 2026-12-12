use spider_bridge::{biomechanics::load_shadow, CanonicalSpecies};
use spider_core::{biomechanics::SpatialIssue, Body, BodyLimits, Simulation, Vec2};
use std::path::PathBuf;

fn fixture() -> (CanonicalSpecies, Simulation, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species =
        CanonicalSpecies::load(&root.join("species/generic.ron")).expect("generic species");
    let loaded = species.loaded();
    let sim = Simulation::new(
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
    (species, sim, root.join("species/anatomy/generic.ron"))
}
#[test]
fn observation_is_deterministic_and_planar_unchanged() {
    let (species, mut sim, path) = fixture();
    let mut a = load_shadow(&species, &path).expect("sidecar");
    let mut b = a.clone();
    let initial = sim.initial_frame().expect("initial");
    let start = a.observe(&initial, sim.dt, Vec2::ZERO).expect("observe");
    assert_eq!(
        start,
        b.observe(&initial, sim.dt, Vec2::ZERO).expect("repeat")
    );
    assert_eq!(start.legs.len(), 8);
    assert!(start.legs.iter().all(|l| l.geometry.is_ok()));
    let mut control = sim.clone();
    for _ in 0..120 {
        let f = sim.step(45.0, 0.0).expect("walk");
        let expected = control.step(45.0, 0.0).expect("control");
        let g = a.observe(&f, sim.dt, Vec2::ZERO).expect("shadow");
        assert_eq!(g, b.observe(&f, sim.dt, Vec2::ZERO).expect("repeat"));
        assert_eq!(f, expected);
        assert_eq!(sim.trajectory_hash(), control.trajectory_hash());
    }
}
#[test]
fn transport_is_not_foot_slip_or_speed() {
    let (species, mut sim, path) = fixture();
    let mut shadow = load_shadow(&species, &path).expect("sidecar");
    let initial = sim.initial_frame().expect("initial");
    let before = shadow
        .observe(&initial, sim.dt, Vec2::ZERO)
        .expect("observe");
    let delta = Vec2::new(91.0, -33.0);
    sim.apply_frame_delta(delta).expect("transport");
    let f = sim.step(0.0, 0.0).expect("stop");
    let after = shadow.observe(&f, sim.dt, delta).expect("observe");
    assert!(after.max_foot_speed < 1e-7);
    assert!(!after.issues.iter().any(|i| matches!(
        i,
        SpatialIssue::AnchorMoved(..) | SpatialIssue::FootSpeed(..)
    )));
    for (a, b) in before.legs.iter().zip(after.legs) {
        assert!((b.target.xy() - a.target.xy() - delta).len() < 1e-8);
    }
    assert!(shadow.observe(&f, sim.dt, Vec2::ZERO).is_err());
}
