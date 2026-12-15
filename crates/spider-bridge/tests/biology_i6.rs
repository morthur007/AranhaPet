use spider_bridge::{
    biology::Taxon,
    shared_life::{Config, Encounter, SharedLife},
};
use std::path::PathBuf;
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn roundtrip(w: &mut SharedLife, label: &str) {
    let path = std::env::temp_dir().join(format!("aranha-i6-{}-{label}.ron", std::process::id()));
    w.save(&path).unwrap();
    let mut recovered = SharedLife::load(&root(), &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(w.fingerprint(), recovered.fingerprint());
    w.advance_ticks(113).unwrap();
    recovered.advance_ticks(113).unwrap();
    assert_eq!(w.fingerprint(), recovered.fingerprint());
}
#[test]
fn four_species_keep_physical_identity_and_shared_authority() {
    let mut w = SharedLife::new(
        &root(),
        Config {
            maratus: 1,
            misumena: 1,
            ..Config::default()
        },
    )
    .unwrap();
    assert_eq!(w.dimensions(), (250.0, 175.0));
    assert_eq!(w.patches().len(), 4);
    assert_eq!(
        w.animals().iter().map(|a| a.taxon()).collect::<Vec<_>>(),
        vec![
            Taxon::Phidippus,
            Taxon::Trochosa,
            Taxon::MaratusMale,
            Taxon::Misumena
        ]
    );
    for (a, len) in w.animals().iter().zip([11.7, 11.6, 4.5, 8.5]) {
        assert!((a.body_mm() - len).abs() < 1e-8);
        assert_eq!(a.hunt().frame().legs.len(), 8);
    }
    let crab = w.animals()[3].hunt().motor().rig();
    assert!(
        crab.legs[0].anatomy.lengths.iter().sum::<f64>()
            > crab.legs[2].anatomy.lengths.iter().sum::<f64>()
    );
    w.advance_ticks(240 * 20).unwrap();
    w.validate().unwrap();
    roundtrip(&mut w, "community");
}
#[test]
fn courtship_is_contextual_and_snapshot_safe() {
    let mut w = SharedLife::new(
        &root(),
        Config {
            phidippus: 0,
            trochosa: 0,
            maratus: 1,
            maratus_females: 1,
            prey: false,
            encounter: Encounter::Courtship,
            ..Config::default()
        },
    )
    .unwrap();
    assert_eq!(w.animals()[0].taxon(), Taxon::MaratusMale);
    assert_eq!(w.animals()[1].taxon(), Taxon::MaratusFemale);
    assert!(
        w.animals()[0].hunt().motor().rig().legs[2]
            .anatomy
            .lengths
            .iter()
            .sum::<f64>()
            > w.animals()[0].hunt().motor().rig().legs[3]
                .anatomy
                .lengths
                .iter()
                .sum::<f64>()
    );
    let mut invited = false;
    let mut raised = false;
    for _ in 0..240 * 20 {
        w.step().unwrap();
        let a = &w.animals()[0];
        invited |= a.biology().partner == Some(1);
        if a.biology().display > 0.0 {
            let frame = a.hunt().frame();
            assert!(frame.legs[2].target.z > 0.0 && frame.legs[6].target.z > 0.0);
            assert_eq!(frame.legs.iter().filter(|l| l.stance).count(), 6);
            assert!(frame.issues.is_empty());
            raised = true;
            break;
        }
    }
    assert!(invited, "no compatible visual invitation");
    assert!(raised, "no checked third-pair display");
    roundtrip(&mut w, "courtship");
}
#[test]
fn singleton_never_displays_without_mate() {
    let mut w = SharedLife::new(
        &root(),
        Config {
            phidippus: 0,
            trochosa: 0,
            maratus: 1,
            prey: false,
            ..Config::default()
        },
    )
    .unwrap();
    for _ in 0..240 * 12 {
        w.step().unwrap();
        let b = w.animals()[0].biology();
        assert!(b.partner.is_none() && b.display == 0.0 && b.pairings == 0);
    }
    assert_eq!(w.totals().consumed, 0);
}
#[test]
fn crab_ambush_uses_real_contact_and_camouflage() {
    let mut w = SharedLife::new(
        &root(),
        Config {
            phidippus: 0,
            trochosa: 0,
            misumena: 1,
            prey: false,
            encounter: Encounter::Ambush,
            ..Config::default()
        },
    )
    .unwrap();
    let mut masked = false;
    for _ in 0..240 * 12 {
        w.step().unwrap();
        masked |= w.animals()[0].biology().contrast_reduction > 0.1;
    }
    assert!(masked, "white patch did not modify visibility");
    assert!(
        w.totals().attempts > 0,
        "passing prey did not elicit ambush"
    );
    assert!(
        w.totals().captures > 0,
        "no physical foreleg capture in ambush fixture"
    );
    assert_eq!(w.totals().spawned, 1);
    w.validate().unwrap();
    roundtrip(&mut w, "ambush");
}
#[test]
fn old_i5_snapshot_is_not_repopulated() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/i5-world.ron");
    let mut w = SharedLife::load(&root(), &path).unwrap();
    assert_eq!(w.dimensions(), (200.0, 140.0));
    assert_eq!(w.animals().len(), 1);
    assert_eq!(w.animals()[0].taxon(), Taxon::Phidippus);
    assert_eq!(w.fingerprint(), 18242389925201555746);
    roundtrip(&mut w, "old-i5");
}

#[test]
fn courtship_sustains_checked_waves_and_received_signals() {
    let mut w = SharedLife::new(
        &root(),
        Config {
            phidippus: 0,
            trochosa: 0,
            maratus: 1,
            maratus_females: 1,
            prey: false,
            encounter: Encounter::Courtship,
            ..Config::default()
        },
    )
    .unwrap();
    let mut display_ticks = 0;
    let mut receptive_ticks = 0;
    let mut maximum: f64 = 0.0;
    let mut previous = None;
    for _ in 0..240 * 20 {
        w.step().unwrap();
        let male = &w.animals()[0];
        let female = &w.animals()[1];
        let f = male.hunt().frame();
        let l = male.hunt().motor().rig().body_length_u;
        if male.biology().display > 0.10 {
            display_ticks += 1;
            maximum = maximum.max(f.legs[2].target.z.min(f.legs[6].target.z) / l);
            assert_eq!(f.legs.iter().filter(|leg| leg.stance).count(), 6);
            assert!(f.min_reach_margin.is_some_and(|m| m >= 2.0));
            assert!(f.min_capsule_clearance.is_some_and(|m| m > 0.0));
            assert!(male.biology().signal > 0.0);
            let feet = [f.legs[2].target, f.legs[6].target];
            if let Some(old) = previous {
                let old: [spider_core::vec3::Vec3; 2] = old;
                for (a, b) in feet.into_iter().zip(old) {
                    assert!(
                        a.dist(b) <= 2.4 * l / 240.0 + 1e-6,
                        "discontinuous display foot"
                    );
                }
            }
            previous = Some(feet);
        } else {
            previous = None;
        }
        if female.biology().receptive {
            receptive_ticks += 1;
        }
    }
    assert!(display_ticks >= 240, "display did not last a full second");
    assert!(maximum >= 0.075, "third pair barely rose: {maximum}");
    assert!(
        receptive_ticks >= 48,
        "no sustained received multimodal signal"
    );
    w.validate().unwrap();
}

#[test]
fn refined_groom_alternates_front_legs_with_seven_supports() {
    let mut w = SharedLife::new(
        &root(),
        Config {
            phidippus: 0,
            trochosa: 0,
            maratus: 1,
            prey: false,
            ..Config::default()
        },
    )
    .unwrap();
    let mut raised = [0; 2];
    for _ in 0..240 * 45 {
        w.step().unwrap();
        let hunt = w.animals()[0].hunt();
        if hunt.routine() != spider_bridge::cognition::Routine::Groom
            || !hunt.motor().frame().legs.iter().all(|leg| leg.stance)
        {
            continue;
        }
        let f = hunt.frame();
        let l = hunt.motor().rig().body_length_u;
        if f.legs.iter().any(|leg| !leg.stance) {
            assert_eq!(f.legs.iter().filter(|leg| leg.stance).count(), 7);
            for (side, i) in [0, 4].into_iter().enumerate() {
                if !f.legs[i].stance && f.legs[i].target.z > 0.025 * l {
                    raised[side] += 1;
                }
            }
        }
    }
    assert!(
        raised.iter().all(|&n| n >= 36),
        "incomplete alternating grooming: {raised:?}"
    );
    assert_eq!(w.totals().consumed, 0);
    w.validate().unwrap();
}
