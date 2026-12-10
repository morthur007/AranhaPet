use proptest::prelude::*;
use spider_brain::*;

fn config() -> Temperament {
    Temperament::load(include_str!("../../../species/temperament/generic.ron")).unwrap()
}
fn observation(tick: u64) -> Percept {
    Percept {
        tick,
        hour: 12,
        body: Pose {
            center: Point::new(0.0, 0.0),
            heading: 0.0,
            speed: 0.0,
            eyes: Point::new(110.0, 0.0),
            mouth: Point::new(110.0, 0.0),
        },
        stimuli: vec![],
        candidates: vec![],
        feedback: Feedback {
            stopped: true,
            ..Feedback::default()
        },
        urgent: false,
        quiet: false,
    }
}
fn fly() -> Stimulus {
    Stimulus {
        id: 1,
        kind: Kind::Fly,
        pos: Point::new(300.0, 0.0),
        vel: Point::new(0.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 20.0,
        landed: true,
    }
}
fn candidate(id: Option<u64>, x: f64, error: f64) -> Candidate {
    Candidate {
        stimulus: id,
        rail: "window:main".into(),
        s: x.abs(),
        point: Point::new(x, 0.0),
        route_cost: x.abs(),
        heading_error: error,
        refuge: id.is_none(),
    }
}
#[test]
fn hunger_selects_reachable_prey_and_never_airborne() {
    let mut brain = Brain::new(config(), 1, 269.3176721434811).unwrap();
    brain.drives.hunger = 1.0;
    let mut p = observation(0);
    p.stimuli.push(fly());
    p.candidates.push(candidate(Some(1), 300.0, 0.0));
    let d = brain.tick(&p).unwrap();
    assert_eq!(d.action, Action::Hunt);
    assert!(matches!(
        d.goal,
        Goal::GoTo {
            pace: Pace::Walk,
            ..
        }
    ));
    let mut brain = Brain::new(config(), 1, 269.3176721434811).unwrap();
    brain.drives.hunger = 1.0;
    p.stimuli[0].landed = false;
    assert_ne!(brain.tick(&p).unwrap().action, Action::Hunt);
}
#[test]
fn rear_refuge_is_expensive_and_close_threat_freezes() {
    let mut brain = Brain::new(config(), 2, 269.3176721434811).unwrap();
    let mut p = observation(0);
    p.stimuli.push(Stimulus {
        id: 9,
        kind: Kind::Cursor,
        pos: Point::new(150.0, 0.0),
        vel: Point::new(-500.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 0.0,
        landed: false,
    });
    p.candidates
        .push(candidate(None, -300.0, std::f64::consts::PI));
    assert_eq!(brain.tick(&p).unwrap().action, Action::Freeze);
}
#[test]
fn fov_and_memory_decay() {
    let cfg = config();
    let mut brain = Brain::new(cfg, 5, 269.3176721434811).unwrap();
    let mut p = observation(0);
    let mut behind = fly();
    behind.pos = Point::new(-300.0, 0.0);
    p.stimuli.push(behind);
    brain.tick(&p).unwrap();
    assert!(brain.tracks.is_empty());
    p.tick = 1;
    p.stimuli[0] = fly();
    brain.tick(&p).unwrap();
    assert_eq!(brain.tracks.len(), 1);
    let confidence = brain.tracks[0].confidence;
    p.tick = 2;
    p.stimuli.clear();
    brain.tick(&p).unwrap();
    assert!(brain.tracks[0].confidence < confidence);
}
#[test]
fn capture_acknowledgement_is_required_and_not_repeatable() {
    let mut brain = Brain::new(config(), 1, 269.3176721434811).unwrap();
    brain.drives.hunger = 1.0;
    let mut p = observation(0);
    let mut prey = fly();
    prey.pos = Point::new(115.0, 0.0);
    p.stimuli.push(prey);
    p.candidates.push(candidate(Some(1), 115.0, 0.0));
    let first = brain.tick(&p).unwrap();
    assert_eq!(first.capture, Some(1));
    let before = brain.drives.hunger;
    p.tick = 1;
    p.feedback.captured = Some(1);
    p.stimuli.clear();
    brain.tick(&p).unwrap();
    assert!(brain.drives.hunger < before);
    let before = brain.drives.hunger;
    p.tick = 2;
    brain.tick(&p).unwrap();
    assert!(brain.drives.hunger >= before);
}
#[test]
fn deterministic_and_serializable_mid_action() {
    let mut a = Brain::new(config(), 77, 269.3176721434811).unwrap();
    let mut b = a.clone();
    for tick in 0..1200 {
        let p = observation(tick);
        assert_eq!(a.tick(&p).unwrap(), b.tick(&p).unwrap());
        if tick == 300 {
            b = Brain::restore(config(), &b.save().unwrap()).unwrap();
        }
    }
    assert_eq!(a.save().unwrap(), b.save().unwrap());
}
#[test]
fn invalid_input_is_atomic() {
    let mut b = Brain::new(config(), 1, 269.3176721434811).unwrap();
    let mut p = observation(0);
    p.body.heading = f64::NAN;
    let before = b.save().unwrap();
    assert!(b.tick(&p).is_err());
    assert_eq!(before, b.save().unwrap());
}
proptest! {
    #[test]
    fn curves_and_product_are_bounded(x in -10.0f64..10.0, y in 0.0f64..1.0) {
        let vals=[linear(x), quadratic(x), smoothstep(x), step(x, 0.5)];
        for v in vals { prop_assert!((0.0..=1.0).contains(&v)); }
        prop_assert!((0.0..=1.0).contains(&utility(y, &vals)));
    }
}

#[test]
fn fixed_screen_prey_becomes_edible_as_spider_grows() {
    let radius = 269.3176721434811;
    let mut p = observation(0);
    let mut prey = fly();
    prey.size = 120.0;
    p.stimuli.push(prey);
    p.candidates.push(candidate(Some(1), 300.0, 0.0));
    let mut cfg = config();
    cfg.weights.observe = 0.0;
    cfg.weights.investigate = 0.0;
    cfg.weights.rest = 0.0;
    cfg.weights.groom = 0.0;
    let mut small = Brain::new(cfg.clone(), 1, radius).unwrap();
    small.drives.hunger = 1.0;
    assert_ne!(small.tick(&p).unwrap().action, Action::Hunt);
    // Same screen prey; a 1.6x larger spider sees 1/1.6 of its canonical size.
    p.stimuli[0].size /= 1.6;
    let mut large = Brain::new(cfg, 1, radius).unwrap();
    large.drives.hunger = 1.0;
    assert_eq!(large.tick(&p).unwrap().action, Action::Hunt);
}

#[test]
fn all_temperaments_validate_and_reflex_is_urgent() {
    for text in [
        include_str!("../../../species/temperament/generic.ron"),
        include_str!("../../../species/temperament/bold.ron"),
        include_str!("../../../species/temperament/shy.ron"),
    ] {
        let config = Temperament::load(text).unwrap();
        let mut brain = Brain::new(config, 5, 269.3176721434811).unwrap();
        brain.tick(&observation(0)).unwrap();
        let mut p = observation(1);
        p.urgent = true;
        p.stimuli.push(Stimulus {
            id: 10,
            kind: Kind::Cursor,
            pos: Point::new(111.0, 0.0),
            vel: Point::new(-1000.0, 0.0),
            intensity: 1.0,
            novelty: 1.0,
            age: 0.0,
            size: 0.0,
            landed: false,
        });
        let decision = brain.tick(&p).unwrap();
        assert!(decision.reflex);
        assert_eq!(decision.action, Action::Freeze);
    }
}

#[test]
fn support_release_maintains_escape_after_event_edge() {
    let mut brain = Brain::new(config(), 1, 269.3176721434811).unwrap();
    let mut p = observation(0);
    p.candidates.push(candidate(None, 600.0, 0.0));
    p.feedback.support_released = true;
    assert_eq!(brain.tick(&p).unwrap().action, Action::Flee);
    p.feedback.support_released = false;
    for tick in 1..60 {
        p.tick = tick;
        assert_eq!(brain.tick(&p).unwrap().action, Action::Flee);
    }
}
#[test]
fn fabricated_capture_does_not_feed() {
    let mut brain = Brain::new(config(), 1, 269.3176721434811).unwrap();
    let before = brain.drives.hunger;
    let mut p = observation(0);
    p.feedback.captured = Some(99);
    brain.tick(&p).unwrap();
    assert!(brain.drives.hunger >= before);
}
