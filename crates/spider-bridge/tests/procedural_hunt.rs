use spider_bridge::{
    procedural_gait::Species,
    procedural_hunt::{Hunt, HuntPhase},
};
use spider_eco::ground::{Kind, PreyState};
use std::path::Path;

fn run(species: Species, kind: Kind) -> Hunt {
    Hunt::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        species,
        kind,
    )
    .expect("fixture")
}

#[test]
fn both_hunters_feed_in_reproducible_trials() {
    for (species, kind) in [
        (Species::Phidippus, Kind::Fly),
        (Species::Phidippus, Kind::Ant),
        (Species::Trochosa, Kind::Cricket),
        (Species::Trochosa, Kind::Caterpillar),
    ] {
        let mut first = run(species, kind);
        let mut second = run(species, kind);
        let mut phases = Vec::new();
        let mut states = Vec::new();
        let mut peak = 0.0_f64;
        let mut flight_height = Vec::new();
        let mut events = Vec::new();
        for _ in 0..12_000 {
            first.step().expect("hunt");
            second.step().expect("duplicate hunt");
            assert_eq!(first.frame(), second.frame());
            assert_eq!(first.prey(), second.prey());
            assert_eq!(first.events(), second.events());
            events.extend_from_slice(first.events());
            if first.phase() == HuntPhase::Flight
                && first.frame().legs.iter().all(|leg| !leg.stance)
            {
                let elevation = first.frame().body.origin.z - first.motor().rig().height;
                peak = peak.max(elevation);
                flight_height.push(elevation);
            }
            if phases.last() != Some(&first.phase()) {
                phases.push(first.phase());
            }
            if states.last() != Some(&first.prey()[0].state) {
                states.push(first.prey()[0].state);
            }
            if first.phase() == HuntPhase::Done {
                break;
            }
        }
        let attack = if species == Species::Phidippus {
            HuntPhase::Flight
        } else {
            HuntPhase::Lunge
        };
        assert!(phases.contains(&attack), "{species:?}: {phases:?}");
        assert_eq!(
            first.prey()[0].state,
            PreyState::Consumed,
            "{species:?}: {phases:?} {states:?}"
        );
        if species == Species::Phidippus {
            assert!(peak > 0.2 * first.motor().rig().body_length_u);
            let dt = first.motor().lab_tick_seconds();
            let gravity = first.motor().rig().units.mm_to_u(9806.65).unwrap();
            for z in flight_height
                .windows(3)
                .filter(|z| z[0] < z[1] && z[1] < z[2])
            {
                assert!((z[2] - 2.0 * z[1] + z[0] + gravity * dt * dt).abs() < 1e-8);
            }
        }
        if kind == Kind::Fly {
            assert!(events.contains(&spider_eco::ground::Event::TookOff));
            assert!(events.contains(&spider_eco::ground::Event::Landed));
        }
        if kind == Kind::Cricket {
            assert!(events.contains(&spider_eco::ground::Event::Vibration));
        }
        assert_eq!(first.prey()[0].nutrition, 1.0);
        for state in [
            PreyState::Detected,
            PreyState::Attacked,
            PreyState::Held,
            PreyState::Immobilized,
            PreyState::Consumed,
        ] {
            assert!(states.contains(&state), "{states:?}");
        }
    }
}

#[test]
fn misses_and_lost_contact_allow_escape_before_feeding() {
    use spider_core::{vec3::Vec3, Vec2};
    use spider_eco::ground::{Event, Prey};
    let mut prey = Prey::new(Kind::Ant, Vec2::ZERO, Vec2::new(1.0, 0.0), 164.0);
    assert!(prey.contact(Vec3::ZERO, 0.0).is_none());
    assert_eq!(prey.detect(), Some(Event::Detected));
    assert_eq!(prey.attack(), Some(Event::Attacked));
    assert!(prey.contact(Vec3::new(300.0, 0.0, 0.0), 20.0).is_none());
    assert_eq!(prey.escape(), Some(Event::Escaped));
    prey.detect();
    prey.attack();
    assert_eq!(prey.contact(Vec3::ZERO, 20.0), Some(Event::Held));
    assert_eq!(
        prey.handle(0.01, Vec3::new(300.0, 0.0, 0.0), 20.0, true),
        Some(Event::Escaped)
    );
    assert_eq!(prey.nutrition, 0.0);
}

#[test]
fn arena_routes_around_planar_obstacles() {
    use spider_core::Vec2;
    use spider_world::{arena::Arena, Rect};
    let point = Vec2::new;
    let arena = Arena::new(
        Rect::new(point(-100.0, -100.0), point(100.0, 100.0)).unwrap(),
        vec![Rect::new(point(-10.0, -20.0), point(10.0, 20.0)).unwrap()],
        vec![point(60.0, 0.0)],
    )
    .unwrap();
    let mut position = point(-60.0, 0.0);
    let target = arena.interests()[0];
    assert!(!arena.clear(position, target, 5.0));
    for _ in 0..3 {
        let next = arena
            .waypoint(position, target, 5.0)
            .expect("route around obstacle");
        assert!(arena.clear(position, next, 5.0));
        position = next;
    }
    assert_eq!(position, target);
}
