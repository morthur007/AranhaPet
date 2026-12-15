use spider_bridge::{
    shared_life::{Config, Encounter, SharedLife},
    social::Mode,
};
use std::path::{Path, PathBuf};
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn fixture(encounter: Encounter) -> SharedLife {
    SharedLife::new(
        &root(),
        Config {
            encounter,
            prey: false,
            water: false,
            ..Config::default()
        },
    )
    .unwrap()
}

#[test]
fn face_to_face_evades_without_damage() {
    let mut world = fixture(Encounter::Face);
    let initial = world.animals()[0]
        .center()
        .dist(world.animals()[1].center());
    let mut max_distance = initial;
    for _ in 0..1440 {
        world.step().unwrap();
        max_distance = max_distance.max(
            world.animals()[0]
                .center()
                .dist(world.animals()[1].center()),
        );
    }
    assert!(
        max_distance > initial + 5.0,
        "failed to separate: {max_distance} from {initial}"
    );
    assert!(world.totals().evades >= 2);
    assert_eq!(world.totals().peer_bites, 0);
    assert_eq!(world.totals().peer_kills, 0);
    assert!(world.animals().iter().all(|a| a.vitality().health == 1.0));
}

#[test]
fn hungry_hunters_select_distinct_peer_skills() {
    let mut jump = fixture(Encounter::Jump);
    jump.step().unwrap();
    assert_eq!(jump.animals()[0].social_mode(), Mode::Stalk);
    let mut wolf = fixture(Encounter::Wolf);
    wolf.step().unwrap();
    assert_eq!(wolf.animals()[1].social_mode(), Mode::Ambush);
    for w in [&mut jump, &mut wolf] {
        w.advance_ticks(240 * 6).unwrap();
        assert!(w.totals().peer_attacks > 0);
        assert_eq!(w.totals().consumed, 0);
        w.validate().unwrap();
    }
}

#[test]
fn cornered_spider_selects_defensive_display() {
    let mut world = fixture(Encounter::Corner);
    let mut displayed = false;
    let mut raised = false;
    for _ in 0..960 {
        world.step().unwrap();
        let a = &world.animals()[0];
        if a.social_mode() == Mode::Threat {
            displayed = true;
            raised |= a
                .hunt()
                .frame()
                .legs
                .iter()
                .zip(&a.hunt().motor().rig().legs)
                .any(|(leg, model)| model.pair == 0 && !leg.stance && leg.target.z > 0.5);
        }
    }
    assert!(displayed, "no defensive choice at corner");
    assert!(
        raised,
        "no checked anterior-leg elevation during defensive display"
    );
    assert_eq!(world.totals().peer_bites, 0);
}

#[test]
fn social_checkpoint_reconstructs_encounter() {
    let mut world = fixture(Encounter::Jump);
    world.advance_ticks(137).unwrap();
    let path = std::env::temp_dir().join(format!("aranhapet-social-{}.ron", std::process::id()));
    world.save(&path).unwrap();
    let mut resumed = SharedLife::load(&root(), &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(world.fingerprint(), resumed.fingerprint());
    for _ in 0..4 {
        world.advance_ticks(240).unwrap();
        resumed.advance_ticks(240).unwrap();
        assert_eq!(world.fingerprint(), resumed.fingerprint());
    }
}
