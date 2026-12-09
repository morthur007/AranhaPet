use spider_brain::{Kind, Point, Stimulus, Temperament};
use spider_bridge::{
    brain_host::BrainHost, spatial_audit::AuditLimits, CanonVec2, CanonicalSpecies,
};
use spider_core::Vec2;
use spider_world::{Rect, Window, WorldConfig};
use std::path::Path;

fn fixture(spatial: bool) -> BrainHost {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
    let temp = Temperament::load(include_str!("../../../species/temperament/generic.ron"))
        .expect("temperament");
    let host = BrainHost::new(
        species,
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).expect("screen"),
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1500.0, 1100.0))
                    .expect("window"),
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        CanonVec2::new(1000.0, 700.0),
        0.0,
        temp,
        17,
    )
    .expect("host");
    if spatial {
        host.with_spatial(
            &root.join("species/anatomy/generic.ron"),
            AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits"),
        )
        .expect("spatial")
    } else {
        host
    }
}

#[test]
fn paired_capture_and_acknowledgement_preserve_brain_and_motor() {
    let mut a = fixture(false);
    let mut b = fixture(true);
    assert!(a.spatial().is_none());
    assert!(b.resume_spatial().is_err());
    a.brain_mut().drives.hunger = 1.0;
    b.brain_mut().drives.hunger = 1.0;
    let prey = Stimulus {
        id: 1,
        kind: Kind::Fly,
        pos: Point::new(1450.0, 700.0),
        vel: Point::default(),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 20.0,
        landed: true,
    };
    let mut caught = false;
    for _ in 0..1800 {
        let x = a
            .tick_canonical(std::slice::from_ref(&prey), &[], 12, false, false, None)
            .expect("legacy");
        let y = b
            .tick_canonical(std::slice::from_ref(&prey), &[], 12, false, false, None)
            .expect("active");
        assert_eq!(x.decision, y.decision);
        assert_eq!(x.runtime.frame, y.runtime.frame);
        assert_eq!(x.feedback, y.feedback);
        if x.decision.capture == Some(1) {
            caught = true;
            break;
        }
    }
    assert!(caught);
    let x = a
        .tick_canonical(&[], &[], 12, false, false, Some(1))
        .expect("legacy ack");
    let y = b
        .tick_canonical(&[], &[], 12, false, false, Some(1))
        .expect("active ack");
    assert_eq!(x.decision, y.decision);
    assert_eq!(a.brain().drives, b.brain().drives);
    let guard = b.spatial().expect("guard");
    assert!(guard.audit().passed());
    assert_eq!(guard.policy().accepted, y.runtime.frame.tick);
    assert_eq!(guard.policy().brakes, 0);
    assert!(guard.body_clearance().expect("body gap").min_leg_gap > 0.0);
}
