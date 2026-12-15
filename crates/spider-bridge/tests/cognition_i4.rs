use spider_bridge::{
    cognition::Routine,
    shared_life::{Config, SharedLife},
};
use std::path::{Path, PathBuf};
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn four_individuals_have_independent_memory_and_stable_ids() {
    let config = Config {
        phidippus: 2,
        trochosa: 2,
        seed: 913,
        ..Config::default()
    };
    let mut w = SharedLife::new(&root(), config).unwrap();
    assert_eq!(w.animals().len(), 4);
    assert_ne!(
        w.animals()[0].cognition().traits,
        w.animals()[2].cognition().traits
    );
    for _ in 0..12 {
        w.advance_ticks(240).unwrap();
        w.validate().unwrap();
    }
    for (id, a) in w.animals().iter().enumerate() {
        assert!(a.cognition().places(w.tick()).any(|p| p.visits > 0));
        assert!(a.social_peer().is_none_or(|peer| peer != id && peer < 4));
        assert!(a
            .cognition()
            .peer_history()
            .all(|(peer, _)| peer != id && peer < 4));
    }
    assert_eq!(
        w.totals().consumed,
        w.animals().iter().map(|a| a.meals()).sum::<u64>()
    );
    let path = std::env::temp_dir().join(format!("aranhapet-i4-four-{}.ron", std::process::id()));
    w.save(&path).unwrap();
    let mut b = SharedLife::load(&root(), &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(w.fingerprint(), b.fingerprint());
    w.advance_ticks(241).unwrap();
    b.advance_ticks(241).unwrap();
    assert_eq!(w.fingerprint(), b.fingerprint());
}

#[test]
fn singleton_can_inspect_and_groom_without_a_peer_or_food() {
    let mut w = SharedLife::new(
        &root(),
        Config {
            phidippus: 1,
            trochosa: 0,
            prey: false,
            water: false,
            ..Config::default()
        },
    )
    .unwrap();
    let mut inspected = false;
    let mut groomed = false;
    let mut raised = false;
    for _ in 0..240 * 36 {
        w.step().unwrap();
        let a = &w.animals()[0];
        match a.hunt().routine() {
            Routine::Inspect => inspected = true,
            Routine::Groom => {
                groomed = true;
                raised |= a
                    .hunt()
                    .frame()
                    .legs
                    .iter()
                    .zip(&a.hunt().motor().rig().legs)
                    .any(|(leg, model)| model.pair == 0 && !leg.stance && leg.target.z > 0.5)
                    && a.hunt()
                        .frame()
                        .legs
                        .iter()
                        .filter(|leg| leg.stance)
                        .count()
                        >= 7;
            }
            _ => {}
        }
        assert!(a.social_peer().is_none());
    }
    assert!(
        inspected && groomed && raised,
        "routine must execute a checked anterior-leg gesture"
    );
    assert_eq!(w.totals().spawned, 0);
    assert_eq!(w.totals().consumed, 0);
    assert_eq!(w.totals().peer_meals, 0);
    assert!(w.animals()[0].hunt().needs().hunger > 0.64);
}

#[test]
fn invalid_population_is_rejected() {
    for (phidippus, trochosa) in [(0, 0), (9, 0), (8, 8)] {
        assert!(SharedLife::new(
            &root(),
            Config {
                phidippus,
                trochosa,
                ..Config::default()
            }
        )
        .is_err());
    }
}
