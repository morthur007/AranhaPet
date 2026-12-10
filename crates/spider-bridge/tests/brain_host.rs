use spider_brain::{Action, Goal, Kind, Point, Stimulus, Temperament};
use spider_bridge::{
    brain_host::{BrainHost, ScreenStimulus},
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::Vec2;
use spider_world::{Rect, Window, WorldConfig};
use std::path::Path;

fn fixture() -> BrainHost {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let temperament =
        Temperament::load(include_str!("../../../species/temperament/generic.ron")).unwrap();
    BrainHost::new(
        species,
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
            windows: vec![
                Window {
                    id: "main".into(),
                    rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1500.0, 1100.0)).unwrap(),
                    z: 1,
                },
                Window {
                    id: "tiny".into(),
                    rect: Rect::new(Vec2::new(1100.0, 1200.0), Vec2::new(1110.0, 1210.0)).unwrap(),
                    z: 2,
                },
            ],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        CanonVec2::new(1000.0, 700.0),
        0.0,
        temperament,
        17,
    )
    .unwrap()
}
fn fly(pos: Point) -> Stimulus {
    Stimulus {
        id: 1,
        kind: Kind::Fly,
        pos,
        vel: Point::default(),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 20.0,
        landed: true,
    }
}
#[test]
fn host_filters_tiny_rails_and_uses_actual_route_cost() {
    let host = fixture();
    let candidates = host.candidates(&[fly(Point::new(1420.0, 700.0))]);
    assert!(candidates.iter().all(|c| c.rail != "window:tiny"));
    let target = candidates
        .iter()
        .filter(|c| c.stimulus == Some(1) && c.rail == "window:main")
        .min_by(|a, b| a.route_cost.total_cmp(&b.route_cost))
        .unwrap();
    let mouth = host.pose().mouth.distance(host.pose().center);
    assert!((target.route_cost - (420.0 - mouth)).abs() < 1e-8);
    assert!((target.point.distance(Point::new(1420.0, 700.0)) - mouth).abs() < 1e-8);
    assert!(target.heading_error.abs() < 1e-8);
}
#[test]
fn host_hunts_with_certified_motor_and_acknowledges_capture() {
    let mut host = fixture();
    host.brain_mut().drives.hunger = 1.0;
    let prey = fly(Point::new(1450.0, 700.0));
    let mut caught = false;
    let mut saw_walk = false;
    for _ in 0..1800 {
        let output = host
            .tick_canonical(std::slice::from_ref(&prey), &[], 12, false, false, None)
            .unwrap();
        saw_walk |= matches!(
            output.decision.goal,
            Goal::GoTo {
                pace: spider_brain::Pace::Walk,
                ..
            }
        );
        assert!(output.runtime.frame.violations.is_empty());
        if output.decision.capture == Some(1) {
            caught = true;
            break;
        }
    }
    assert!(saw_walk && caught, "no real capture request");
    let before = host.brain().drives.hunger;
    host.tick_canonical(&[], &[], 12, false, false, Some(1))
        .unwrap();
    assert!(host.brain().drives.hunger < before);
    assert_eq!(host.clamped_events(), 0);
}
#[test]
fn screen_stimulus_conversion_is_affine_for_point_and_linear_for_vector() {
    let scale = Scale::new(
        0.5,
        ScreenVec2::new(100.0, 200.0),
        1.0,
        ScreenRect {
            min: ScreenVec2::new(100.0, 200.0),
            max: ScreenVec2::new(1300.0, 1100.0),
        },
        10.0,
        120.0,
    )
    .unwrap();
    let s = ScreenStimulus {
        id: 1,
        kind: Kind::Fly,
        pos: ScreenVec2::new(600.0, 550.0),
        vel: ScreenVec2::new(20.0, -10.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size_px: 10.0,
        landed: true,
    }
    .to_canon(scale)
    .unwrap();
    assert_eq!(s.pos, Point::new(1000.0, 700.0));
    assert_eq!(s.vel, Point::new(40.0, -20.0));
    assert_eq!(s.size, 20.0);
}
#[test]
fn immediate_threat_can_freeze_without_issuing_motion() {
    let mut host = fixture();
    let stimulus = Stimulus {
        id: 9,
        kind: Kind::Cursor,
        pos: Point::new(1120.0, 700.0),
        vel: Point::new(-1000.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 0.0,
        landed: false,
    };
    let out = host
        .tick_canonical(&[stimulus], &[], 12, false, true, None)
        .unwrap();
    assert_eq!(out.decision.action, Action::Freeze);
    assert_eq!(out.runtime.frame.body.vel, 0.0);
}
