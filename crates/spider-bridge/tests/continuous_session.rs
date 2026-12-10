use spider_brain::{Action, Goal, Kind, Phase, Temperament};
use spider_bridge::{
    brain_host::ScreenStimulus,
    continuous::screen_domain,
    continuous_session::{spatial_candidates, ContinuousSession},
    eco_host::habitat_from_continuous,
    free_runtime::FreeRuntime,
    spatial_audit::AuditLimits,
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2, ScreenWorldInput,
};
use spider_core::{Body, Vec2};
use spider_eco::{Eco, EcoConfig, PreyKind, ScreenPoint};
use std::path::Path;

fn fixture() -> (FreeRuntime, Scale) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let screen = ScreenRect {
        min: ScreenVec2::new(0.0, 0.0),
        max: ScreenVec2::new(960.0, 720.0),
    };
    let scale = Scale::new(
        0.4,
        screen.min,
        1.0,
        screen,
        10.0,
        species.envelope().extent(),
    )
    .unwrap();
    let world = screen_domain(scale, screen, &species, 10.0).unwrap();
    let runtime = FreeRuntime::new(
        world,
        &species,
        Body::new(Vec2::new(1200.0, 900.0), 0.0),
        &root.join("species/anatomy/generic.ron"),
        AuditLimits::load(&root.join("species/biomechanics/generic.ron")).unwrap(),
    )
    .unwrap();
    (runtime, scale)
}
fn temp() -> Temperament {
    Temperament::load(include_str!("../../../species/temperament/generic.ron")).unwrap()
}
fn config() -> EcoConfig {
    EcoConfig::load(include_str!("../../../species/ecology/generic.ron")).unwrap()
}
fn no_spawns() -> EcoConfig {
    let mut c = config();
    c.ant_spawn_per_s = 0.0;
    c.fly_spawn_per_s = 0.0;
    c
}
fn only(action: Action) -> Temperament {
    let mut t = temp();
    t.impulsivity = 0.0;
    t.weights.rest = 0.0;
    t.weights.explore = f64::from(u8::from(action == Action::Explore));
    t.weights.hunt = f64::from(u8::from(action == Action::Hunt));
    t.weights.observe = 0.0;
    t.weights.flee = 0.0;
    t.weights.freeze = 0.0;
    t.weights.investigate = 0.0;
    t.weights.groom = 0.0;
    t
}
fn physical(scale: Scale, p: Vec2) -> ScreenPoint {
    let (x, y) = scale.to_screen(CanonVec2::from_core(p)).unwrap().xy();
    ScreenPoint::new(x, y)
}

#[test]
fn perched_fly_off_rails_requires_real_approach_and_next_tick_ack() {
    let (r, scale) = fixture();
    let habitat = habitat_from_continuous(r.world(), scale).unwrap();
    let mut eco = Eco::new(no_spawns(), 17).unwrap();
    let id = eco
        .introduce_on_ground(
            &habitat,
            PreyKind::Fly,
            physical(scale, r.mouth_position() + Vec2::new(45.0, 0.0)),
            0.0,
        )
        .unwrap();
    let start = r.simulation().body.pos;
    let mut session = ContinuousSession::new(r, eco, scale, only(Action::Hunt), 17).unwrap();
    session.drives_mut().hunger = 1.0;
    let mut confirmed_at = None;
    for tick in 0..180 {
        let result = session.tick(&[], &[], 12, false, false).unwrap();
        assert_eq!(result.motor.frame.tick, tick + 1);
        assert_eq!(session.ecology().tick(), tick + 1);
        assert!(!session.runtime().latched());
        if let Some(confirmed) = result.confirmed {
            assert_eq!(confirmed, id);
            assert_eq!(result.decision.capture, Some(id));
            assert_eq!(result.acknowledged, None);
            let proof = result.evidence.unwrap();
            assert!(
                proof.landed
                    && proof.distance_px <= proof.radius_px
                    && proof.size_px < proof.max_size_px
            );
            assert!(session.runtime().simulation().body.pos.dist(start) > 15.0);
            assert_eq!(session.brain().drives.hunger, 1.0);
            assert!(session.ecology().prey().is_empty());
            confirmed_at = Some(tick);
            let ack = session.tick(&[], &[], 12, false, false).unwrap();
            assert_eq!(ack.acknowledged, Some(id));
            assert_eq!(ack.confirmed, None);
            assert_eq!(ack.decision.phase, Phase::Eat);
            assert!(session.brain().drives.hunger < 0.93);
            let next = session.tick(&[], &[], 12, false, false).unwrap();
            assert_eq!(next.acknowledged, None);
            break;
        }
    }
    println!(
        "controlled_fly capture_tick={confirmed_at:?} hash={:016x}",
        session.runtime().simulation().trajectory_hash()
    );
    assert!(confirmed_at.is_some());
}

#[test]
fn airborne_fly_and_external_prey_cannot_be_captured() {
    let (r, scale) = fixture();
    let habitat = habitat_from_continuous(r.world(), scale).unwrap();
    let mut eco = Eco::new(no_spawns(), 17).unwrap();
    eco.introduce_fly(
        &habitat,
        physical(scale, r.mouth_position() + Vec2::new(3.0, 0.0)),
    )
    .unwrap();
    let mut session = ContinuousSession::new(r, eco, scale, only(Action::Hunt), 17).unwrap();
    session.drives_mut().hunger = 1.0;
    let result = session.tick(&[], &[], 12, false, false).unwrap();
    assert!(!session.ecology().prey()[0].landed());
    assert_eq!(result.decision.capture, None);
    assert_eq!(result.confirmed, None);
    let forged = ScreenStimulus {
        id: 42,
        kind: Kind::Ant,
        pos: ScreenVec2::new(480.0, 360.0),
        vel: ScreenVec2::new(0.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size_px: 6.0,
        landed: true,
    };
    assert!(session.tick(&[forged], &[], 12, false, false).is_err());
    assert_eq!(session.ecology().tick(), 1);
    assert_eq!(session.runtime().simulation().tick, 1);
    assert!(session.tick(&[], &[], 12, false, false).is_err());
}

#[test]
fn spatial_exploration_and_window_events_are_exactly_independent() {
    let (a, scale) = fixture();
    let (b, _) = fixture();
    let t = only(Action::Explore);
    let mut a = ContinuousSession::new(a, Eco::new(no_spawns(), 29).unwrap(), scale, t.clone(), 29)
        .unwrap();
    let mut b =
        ContinuousSession::new(b, Eco::new(no_spawns(), 29).unwrap(), scale, t, 29).unwrap();
    let p = a.pose();
    let c = spatial_candidates(a.runtime().world(), p, &[], None);
    assert_eq!(c.iter().filter(|c| c.rest_site).count(), 25);
    assert!(c
        .iter()
        .all(|c| a.runtime().world().contains_center(c.point.vec())));
    let mut moved = false;
    let mut spatial_goal = false;
    for tick in 0..1200 {
        let event = ScreenWorldInput::Move {
            id: "irrelevant-window".into(),
            delta: ScreenVec2::new(30.0, -8.0),
        };
        let x = a.tick(&[], &[], 12, false, false).unwrap();
        let y = b.tick(&[], &[event], 12, false, false).unwrap();
        assert_eq!(x.decision, y.decision);
        assert_eq!(x.feedback, y.feedback);
        assert_eq!(x.events, y.events);
        assert_eq!(x.motor.frame, y.motor.frame);
        assert_eq!(x.motor.frame.tick, tick + 1);
        assert_eq!(a.ecology().tick(), tick + 1);
        assert_eq!(a.ecology().prey(), b.ecology().prey());
        assert!(!a.runtime().latched());
        spatial_goal |= matches!(x.decision.goal, Goal::GoToPoint { .. });
        moved |= x.motor.frame.body.pos.dist(p.center.vec()) > 10.0;
        if moved && !a.brain().visits.is_empty() {
            break;
        }
    }
    assert!(spatial_goal && moved);
    assert!(!a.brain().visits.is_empty());
    assert!(a.brain().visits.keys().all(|k| k.starts_with("ground:")));
    assert_eq!(a.brain().visits, b.brain().visits);
    assert_eq!(
        a.runtime().simulation().trajectory_hash(),
        b.runtime().simulation().trajectory_hash()
    );
    println!(
        "paired_window ticks={} visits={:?} hash={:016x}",
        a.ecology().tick(),
        a.brain().visits,
        a.runtime().simulation().trajectory_hash()
    );
}

#[test]
fn natural_births_run_with_all_three_clocks() {
    let (r, scale) = fixture();
    let mut c = config();
    // Diagnostic birth rate only, to exercise the adapter in a short pilot.
    c.ant_spawn_per_s = 1.0;
    c.fly_spawn_per_s = 1.0;
    let mut s = ContinuousSession::new(r, Eco::new(c, 7).unwrap(), scale, temp(), 7).unwrap();
    let mut captures = 0;
    let mut acknowledgements = 0;
    let mut pending = None;
    for tick in 0..600 {
        let x = s.tick(&[], &[], 12, false, false).unwrap();
        assert_eq!(x.decision.tick, tick);
        assert_eq!(x.motor.frame.tick, tick + 1);
        assert_eq!(s.ecology().tick(), tick + 1);
        assert_eq!(x.acknowledged, pending);
        pending = x.confirmed;
        captures += u64::from(x.confirmed.is_some());
        acknowledgements += u64::from(x.acknowledged.is_some());
        assert!(s.runtime().audit().passed());
        assert!(s.runtime().world().contains_center(x.motor.frame.body.pos));
    }
    assert!(!s.ecology().prey().is_empty());
    assert_eq!(captures, acknowledgements + u64::from(pending.is_some()));
    println!("natural_pilot ticks=600 captures={captures} acknowledgements={acknowledgements} stats={:?}", s.runtime().stats());
}

#[test]
fn reflex_uses_perception_and_spatial_escape_not_windows() {
    let (r, scale) = fixture();
    let mut session =
        ContinuousSession::new(r, Eco::new(no_spawns(), 17).unwrap(), scale, temp(), 17).unwrap();
    let center = session.pose().center.vec();
    let screen = |p: Vec2| scale.to_screen(CanonVec2::from_core(p)).unwrap();
    // Omnidirectional vibration behind the spider; there is enough time to
    // select an actual spatial escape endpoint in the forward direction.
    let threat = ScreenStimulus {
        id: 1,
        kind: Kind::Vibration,
        pos: screen(center - Vec2::new(100.0, 0.0)),
        vel: ScreenVec2::new(0.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size_px: 0.0,
        landed: false,
    };
    let decision = session
        .tick(&[threat], &[], 12, false, true)
        .unwrap()
        .decision;
    assert!(decision.reflex);
    assert_eq!(decision.action, Action::Flee);
    let Goal::GoToPoint { target, .. } = decision.goal else {
        panic!("expected XY escape")
    };
    assert!(target.x > center.x);
    assert!(session.runtime().world().contains_center(target.vec()));
    assert_eq!(decision.capture, None);

    let (r, scale) = fixture();
    let mut fresh =
        ContinuousSession::new(r, Eco::new(no_spawns(), 17).unwrap(), scale, temp(), 17).unwrap();
    // Same rear position with visual-only cursor is outside the generic FOV.
    let cursor = ScreenStimulus {
        id: 2,
        kind: Kind::Cursor,
        pos: scale
            .to_screen(CanonVec2::from_core(center - Vec2::new(100.0, 0.0)))
            .unwrap(),
        vel: ScreenVec2::new(100.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size_px: 0.0,
        landed: false,
    };
    let result = fresh.tick(&[cursor], &[], 12, false, true).unwrap();
    assert!(!result.decision.reflex);
    assert!(fresh.brain().tracks.is_empty());
}
