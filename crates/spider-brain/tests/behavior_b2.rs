use spider_brain::*;

fn config(name: &str) -> Temperament {
    Temperament::load(match name {
        "bold" => include_str!("../../../species/temperament/bold.ron"),
        "shy" => include_str!("../../../species/temperament/shy.ron"),
        _ => include_str!("../../../species/temperament/generic.ron"),
    })
    .unwrap()
}
const R: f64 = 269.3176721434811;
fn percept(tick: u64) -> Percept {
    Percept {
        tick,
        hour: 12,
        body: Pose {
            center: Point::default(),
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
fn stimulus(kind: Kind, x: f64, vx: f64, id: u64) -> Stimulus {
    Stimulus {
        id,
        kind,
        pos: Point::new(x, 0.0),
        vel: Point::new(vx, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: if kind.prey() { 20.0 } else { 0.0 },
        landed: kind.prey(),
    }
}
fn candidate(x: f64, stimulus: Option<u64>, refuge: bool) -> Candidate {
    Candidate {
        stimulus,
        rail: "window:main".into(),
        s: x.abs(),
        point: Point::new(x, 0.0),
        route_cost: x.abs(),
        heading_error: if x >= 0.0 { 0.0 } else { std::f64::consts::PI },
        refuge,
    }
}
#[test]
fn lingering_cursor_never_releases_defense_even_when_stationary() {
    for name in ["generic", "bold", "shy"] {
        let mut brain = Brain::new(config(name), 17, R).unwrap();
        let mut p = percept(0);
        p.stimuli.push(stimulus(Kind::Cursor, 120.0, -1000.0, 9));
        p.candidates.push(candidate(300.0, None, true));
        assert_eq!(brain.tick(&p).unwrap().action, Action::Freeze);
        for tick in 1..600 {
            p.tick = tick;
            p.stimuli[0].vel = Point::default();
            let d = brain.tick(&p).unwrap();
            assert_eq!(d.action, Action::Freeze, "{name} released at {tick}");
            assert!(d.reflex);
            if tick == 200 {
                brain = Brain::restore(config(name), &brain.save().unwrap()).unwrap();
            }
        }
        p.stimuli.clear();
        let mut released = false;
        for tick in 600..1500 {
            p.tick = tick;
            released |= !brain.tick(&p).unwrap().reflex;
        }
        assert!(released, "{name} permanent threat latch");
    }
}
#[test]
fn short_forward_escape_beats_distant_refuge_and_unsafe_direction() {
    let mut brain = Brain::new(config("generic"), 17, R).unwrap();
    let mut p = percept(0);
    // Omnidirectional vibration at the rear; full refuge is distant but a
    // forward staging point is attainable. No reverse or moving pivot.
    p.stimuli.push(stimulus(Kind::Vibration, -100.0, 0.0, 7));
    p.candidates = vec![
        candidate(-400.0, None, true),
        candidate(800.0, None, true),
        candidate(135.0, None, false),
    ];
    let d = brain.tick(&p).unwrap();
    assert_eq!(d.action, Action::Flee);
    assert_eq!(
        d.goal,
        Goal::GoTo {
            rail: "window:main".into(),
            s: 135.0,
            tol: 6.0,
            pace: Pace::Run
        }
    );
    // Arrival is not required for continuing an already committed escape.
    p.stimuli.clear();
    for tick in 1..60 {
        p.tick = tick;
        assert_eq!(brain.tick(&p).unwrap().action, Action::Flee);
    }
}
#[test]
fn reflex_thresholds_distinguish_medium_cursor() {
    let mut p = percept(0);
    p.stimuli.push(stimulus(Kind::Cursor, 240.0, -80.0, 9));
    p.candidates.push(candidate(400.0, None, true));
    for (name, expected) in [("generic", true), ("bold", false), ("shy", true)] {
        let mut b = Brain::new(config(name), 17, R).unwrap();
        let d = b.tick(&p).unwrap();
        assert_eq!(d.reflex, expected, "{name}");
        if expected {
            assert_eq!(d.action, Action::Freeze);
        } else {
            assert!(!matches!(d.action, Action::Freeze | Action::Flee));
        }
    }
}
#[test]
fn quiet_rest_stops_here_and_recovers_energy() {
    let mut brain = Brain::new(config("generic"), 17, R).unwrap();
    brain.drives.energy = 0.2;
    let mut p = percept(0);
    p.quiet = true;
    p.candidates.push(candidate(500.0, None, true));
    for tick in 0..600 {
        p.tick = tick;
        let d = brain.tick(&p).unwrap();
        assert_eq!(
            (d.action, d.phase, d.goal),
            (Action::Rest, Phase::Hold, Goal::Hold)
        );
    }
    assert!(brain.drives.energy > 0.26);
}
#[test]
fn rest_approach_arrival_transitions_to_hold() {
    let mut brain = Brain::new(config("generic"), 17, R).unwrap();
    brain.drives.energy = 0.1;
    brain.drives.shelter_need = 0.95;
    let mut p = percept(0);
    p.candidates.push(candidate(100.0, None, true));
    let d = brain.tick(&p).unwrap();
    assert_eq!((d.action, d.phase), (Action::Rest, Phase::Approach));
    p.tick = 1;
    p.feedback.arrived = true;
    let d = brain.tick(&p).unwrap();
    assert_eq!(
        (d.action, d.phase, d.goal),
        (Action::Rest, Phase::Hold, Goal::Hold)
    );
}
#[test]
fn threat_preempts_hunt_and_stale_prey_cannot_restart_it() {
    let mut brain = Brain::new(config("generic"), 17, R).unwrap();
    brain.drives.hunger = 1.0;
    let mut p = percept(0);
    p.stimuli.push(stimulus(Kind::Fly, 400.0, 0.0, 1));
    p.candidates.push(candidate(400.0, Some(1), false));
    assert_eq!(brain.tick(&p).unwrap().action, Action::Hunt);
    p.tick = 1;
    p.stimuli.push(stimulus(Kind::Cursor, 120.0, -1000.0, 9));
    let d = brain.tick(&p).unwrap();
    assert_eq!(d.action, Action::Freeze);
    assert_eq!(d.capture, None);
    p.stimuli.clear();
    for tick in 2..900 {
        p.tick = tick;
        let d = brain.tick(&p).unwrap();
        assert_ne!(d.action, Action::Hunt, "stale prey at {tick}");
        assert_eq!(d.capture, None);
    }
}
#[test]
fn explore_uses_visit_history_not_escape_staging_points() {
    let mut b = Brain::new(config("bold"), 17, R).unwrap();
    b.drives.hunger = 0.9;
    b.drives.energy = 1.0;
    b.drives.curiosity = 1.0;
    b.drives.shelter_need = 0.0;
    b.visits.insert("window:main".into(), 5);
    let mut p = percept(0);
    let mut other = candidate(500.0, None, true);
    other.rail = "window:other".into();
    p.candidates = vec![
        candidate(20.0, None, false),
        candidate(100.0, None, true),
        other,
    ];
    let d = b.tick(&p).unwrap();
    assert_eq!(d.action, Action::Explore);
    assert!(matches!(d.goal,Goal::GoTo {rail,..} if rail=="window:other"));
}
