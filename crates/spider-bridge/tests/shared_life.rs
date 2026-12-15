use spider_bridge::{
    procedural_gait::Species,
    shared_life::{Config, SharedLife},
};
use spider_eco::ground::PreyState;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn physical_scaling_and_shared_population() {
    let mut world = SharedLife::new(&root(), Config::default()).unwrap();
    assert_eq!(world.animals().len(), 2);
    assert_eq!(world.animals()[0].species(), Species::Phidippus);
    assert_eq!(world.animals()[1].species(), Species::Trochosa);
    assert!((world.animals()[0].body_mm() - 11.7).abs() < 1e-9);
    assert!((world.animals()[1].body_mm() - 11.6).abs() < 1e-9);
    assert!(!world.insects().is_empty());
    let first = world.insects()[0].clone();
    world.advance_ticks(240).unwrap();
    assert_ne!(
        world
            .insects()
            .iter()
            .find(|p| p.id == first.id)
            .unwrap()
            .prey,
        first.prey
    );
    for _ in 0..20 {
        world.advance_ticks(240).unwrap();
        world.validate().unwrap();
        assert!(world
            .insects()
            .iter()
            .all(|p| p.prey.state != PreyState::Consumed));
        let t = world.totals();
        assert_eq!(
            t.spawned,
            world.insects().len() as u64 + t.consumed + t.carcasses
        );
        assert_eq!(
            world.animals().iter().map(|a| a.meals()).sum::<u64>(),
            t.consumed
        );
    }
    assert!(world.animals().iter().all(|a| a.distance_mm() > 0.1));
}

#[test]
fn empty_world_never_manufactures_food() {
    let mut world = SharedLife::new(
        &root(),
        Config {
            prey: false,
            water: false,
            ..Config::default()
        },
    )
    .unwrap();
    world.advance_ticks(240 * 20).unwrap();
    assert!(world.insects().is_empty());
    assert_eq!(world.totals().spawned, 0);
    assert_eq!(world.totals().consumed, 0);
    for animal in world.animals() {
        assert_eq!(animal.meals(), 0);
        assert!(animal.hunt().needs().hunger > 0.64);
    }
}

#[test]
fn checkpoint_reconstructs_and_continues_identically() {
    let config = Config {
        seed: 913,
        ..Config::default()
    };
    let mut a = SharedLife::new(&root(), config).unwrap();
    let mut b = SharedLife::new(&root(), config).unwrap();
    a.advance_ticks(240 * 12 + 37).unwrap();
    for _ in 0..12 {
        b.advance_ticks(240).unwrap();
    }
    b.advance_ticks(37).unwrap();
    assert_eq!(a.fingerprint(), b.fingerprint());
    let path =
        std::env::temp_dir().join(format!("aranhapet-shared-life-{}.ron", std::process::id()));
    a.save(&path).unwrap();
    let mut c = SharedLife::load(&root(), &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(a.fingerprint(), c.fingerprint());
    for _ in 0..6 {
        a.advance_ticks(240).unwrap();
        c.advance_ticks(240).unwrap();
        assert_eq!(a.fingerprint(), c.fingerprint());
    }
}
