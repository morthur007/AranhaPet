use spider_bridge::procedural_web::{WebEvent, WebPhase, WebSession};
use spider_core::{vec3::Vec3, Vec2};
use spider_eco::cross_plane::VisitorState;
use spider_world::silk::{Crossing, Material, Web};
use std::path::Path;

#[test]
fn capture_requires_a_swept_crossing_on_adhesive_silk() {
    let mut web = Web::new();
    let a = web.anchor(Vec2::new(-40.0, 0.0)).unwrap();
    let b = web.anchor(Vec2::new(40.0, 0.0)).unwrap();
    let edge = web.connect(a, b, Material::Capture).unwrap();
    let p = |x, y, z| Vec3::new(x, y, z);
    assert!(web
        .cross(p(0.0, 0.0, 40.0), p(0.0, 0.0, 0.01), 2.0, 0.3)
        .is_none());
    assert!(web
        .cross(p(0.0, 12.0, 40.0), p(0.0, 12.0, -30.0), 2.0, 0.3)
        .is_none());
    let crossing = web
        .cross(p(-20.0, 0.0, 40.0), p(20.0, 0.0, -40.0), 2.0, 0.3)
        .unwrap();
    assert_eq!(
        crossing,
        Crossing::Caught {
            edge,
            point: Vec2::ZERO
        }
    );
}

#[test]
fn widow_builds_captures_repairs_and_feeds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut session = WebSession::load(&root).unwrap();
    let mut duplicate = WebSession::load(&root).unwrap();
    let mut phases = Vec::new();
    let mut events = Vec::new();
    let ground_height = session.frame().body.origin.z;
    for _ in 0..30_000 {
        session.step().expect("web scenario");
        duplicate.step().expect("same web scenario");
        assert_eq!(session.phase(), duplicate.phase());
        assert_eq!(session.frame(), duplicate.frame());
        assert_eq!(session.web().threads(), duplicate.web().threads());
        assert_eq!(session.visitors(), duplicate.visitors());
        assert_eq!(session.frame().body.origin.z, ground_height);
        for visitor in session.visitors() {
            if matches!(
                visitor.state,
                VisitorState::Retained | VisitorState::Immobilized | VisitorState::Consumed
            ) {
                assert_eq!(visitor.position.z, 0.0);
            }
        }
        events.extend_from_slice(session.events());
        if phases.last() != Some(&session.phase()) {
            phases.push(session.phase());
        }
        if session.phase() == WebPhase::Done {
            break;
        }
    }
    assert_eq!(session.phase(), WebPhase::Done, "{phases:?}");
    assert!(phases.contains(&WebPhase::Weave));
    assert!(phases.contains(&WebPhase::Repair));
    assert!(phases.contains(&WebPhase::Feed));
    let mut order = events.iter();
    for expected in [
        WebEvent::Bypassed,
        WebEvent::Broken,
        WebEvent::Escaped,
        WebEvent::Vibration,
        WebEvent::Repaired,
        WebEvent::Snared,
        WebEvent::Vibration,
        WebEvent::Immobilized,
        WebEvent::Fed,
    ] {
        assert!(
            order.any(|event| *event == expected),
            "missing {expected:?} in sequence"
        );
    }
    assert!(session.web().threads().iter().all(|thread| thread.intact()));
    assert_eq!(
        session
            .visitors()
            .iter()
            .map(|v| v.state)
            .collect::<Vec<_>>(),
        vec![
            VisitorState::Bypassed,
            VisitorState::Escaped,
            VisitorState::Consumed
        ]
    );
    session.step().unwrap();
    assert!(session.events().is_empty());
    assert_eq!(session.feeds(), 1);
}
