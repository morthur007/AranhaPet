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
    let mut turned = false;
    for _ in 0..43_200 {
        session.step().expect("web scenario");
        duplicate.step().expect("same web scenario");
        turned |= session.frame().body.yaw.abs() > 0.3;
        assert_eq!(session.phase(), duplicate.phase());
        assert_eq!(session.frame(), duplicate.frame());
        assert_eq!(session.web().threads(), duplicate.web().threads());
        assert_eq!(session.visitors(), duplicate.visitors());
        assert!(
            (session.frame().body.origin.z - ground_height).abs()
                < 0.01 * session.motor().rig().body_length_u
        );
        // A foot remains a contact on the ground, not a flight or climbing pose.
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
    assert!(turned, "the widow must turn towards construction targets");
    assert_eq!(session.phase(), WebPhase::Done, "{phases:?}");
    assert!(phases.contains(&WebPhase::Weave));
    assert!(phases.contains(&WebPhase::Repair));
    assert!(phases.contains(&WebPhase::Feed));
    // With physical-time locomotion, another prey can hit an intact thread
    // during repair. Preserve causality of each branch, not their old timing.
    let index = |event: WebEvent| {
        events
            .iter()
            .position(|&seen| seen == event)
            .unwrap_or_else(|| panic!("missing {event:?}"))
    };
    assert!(index(WebEvent::Bypassed) < index(WebEvent::Broken));
    assert!(index(WebEvent::Broken) < index(WebEvent::Escaped));
    assert!(index(WebEvent::Broken) < index(WebEvent::Repaired));
    assert!(index(WebEvent::Snared) < index(WebEvent::Immobilized));
    assert!(index(WebEvent::Immobilized) < index(WebEvent::Fed));
    assert!(index(WebEvent::Repaired) < index(WebEvent::Fed));
    assert!(events.iter().filter(|&&e| e == WebEvent::Vibration).count() >= 2);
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
    let outcome = session
        .brain()
        .outcome()
        .expect("feeding confirms the web response");
    assert!(outcome.success && outcome.cost > 0.0 && outcome.benefit == 1.0);
    assert_eq!(
        session
            .brain()
            .experience()
            .record(outcome.context, outcome.strategy)
            .attempts,
        1
    );
    assert_eq!(session.feeds(), 1);
}

#[test]
fn widow_rests_before_building_when_depleted() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let session = WebSession::load(&root).unwrap();
    let initial = spider_brain::physiology::Needs {
        energy: 0.24,
        fatigue: 0.76,
        silk: Some(0.0),
        ..session.needs()
    };
    let mut session = session.with_initial_needs(initial).unwrap();
    session.step().unwrap();
    assert_eq!(session.phase(), WebPhase::Rest);
    assert!(session.web().threads().is_empty());
    for _ in 0..6000 {
        session.step().unwrap();
        if !session.web().threads().is_empty() {
            break;
        }
    }
    assert_eq!(session.web().threads().len(), 1);
    assert!(session.needs().energy > initial.energy);
    assert!(session.silk_remaining() > 0.0);
}
