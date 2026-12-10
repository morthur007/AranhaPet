use spider_brain::*;

const R: f64 = 269.3176721434811;
fn stimulus(x: f64, landed: bool) -> Stimulus {
    Stimulus {
        id: 42,
        kind: Kind::Fly,
        pos: Point::new(x, 0.0),
        vel: Point::new(4.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 20.0,
        landed,
    }
}
fn input(tick: u64, x: f64, landed: bool) -> Percept {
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
        stimuli: vec![stimulus(x, landed)],
        candidates: vec![Candidate {
            stimulus: Some(42),
            rail: "window:main".into(),
            s: x,
            point: Point::new(x, 0.0),
            route_cost: x,
            heading_error: 0.0,
            refuge: false,
        }],
        feedback: Feedback {
            stopped: tick == 0,
            ..Feedback::default()
        },
        urgent: false,
        quiet: false,
    }
}
fn brain() -> Brain {
    let cfg = Temperament::load(include_str!("../../../species/temperament/generic.ron")).unwrap();
    let mut b = Brain::new(cfg, 17, R).unwrap();
    b.drives.hunger = 1.0;
    b
}
#[test]
fn strike_survives_threshold_crossing_during_motor_settle() {
    let mut b = brain();
    let d = b.tick(&input(0, 163.0, true)).unwrap();
    assert_eq!((d.action, d.phase), (Action::Hunt, Phase::Strike));
    for tick in 1..60 {
        // Cross the old entry threshold repeatedly while the body settles.
        let x = if tick % 2 == 0 { 163.0 } else { 165.0 };
        let d = b.tick(&input(tick, x, true)).unwrap();
        assert_eq!(d.phase, Phase::Strike, "lost commitment at {tick}");
        assert!(matches!(
            d.goal,
            Goal::GoTo {
                pace: Pace::Walk,
                ..
            }
        ));
    }
    let d = b.tick(&input(60, 320.0, true)).unwrap();
    assert_eq!(d.phase, Phase::Approach);
}
#[test]
fn launched_strike_aborts_if_fly_takes_off() {
    let mut b = brain();
    assert_eq!(b.tick(&input(0, 163.0, true)).unwrap().phase, Phase::Strike);
    let d = b.tick(&input(1, 164.0, false)).unwrap();
    assert_eq!(d.goal, Goal::Hold);
    assert_eq!(d.capture, None);
}
#[test]
fn strike_is_preemptible_by_urgent_threat() {
    let mut b = brain();
    assert_eq!(b.tick(&input(0, 163.0, true)).unwrap().phase, Phase::Strike);
    let mut p = input(1, 163.0, true);
    p.stimuli.push(Stimulus {
        id: 43,
        kind: Kind::Cursor,
        pos: Point::new(120.0, 0.0),
        vel: Point::new(-1000.0, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 0.0,
        landed: false,
    });
    p.urgent = true;
    let d = b.tick(&p).unwrap();
    assert!(d.reflex && matches!(d.action, Action::Freeze | Action::Flee));
    assert_eq!(d.capture, None);
}

#[test]
fn mobile_ant_faster_than_creep_keeps_running() {
    let mut b = brain();
    let mut p = input(0, 220.0, true);
    p.stimuli[0].kind = Kind::Ant;
    p.stimuli[0].vel = Point::new(55.0, 0.0);
    let d = b.tick(&p).unwrap();
    assert_eq!((d.action, d.phase), (Action::Hunt, Phase::Approach));
    assert!(matches!(
        d.goal,
        Goal::GoTo {
            pace: Pace::Run,
            ..
        }
    ));
}
