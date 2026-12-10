use spider_brain::{
    Action, Brain, CandidateTarget, Feedback, Goal, Percept, Point, Pose, Region, SpatialBrain,
    SpatialCandidate, Temperament,
};

#[test]
fn spatial_destination_is_xy_and_saved_state_replays() {
    let mut temp =
        Temperament::load(include_str!("../../../species/temperament/generic.ron")).unwrap();
    temp.weights.rest = 0.0;
    temp.weights.explore = 1.0;
    temp.weights.observe = 0.0;
    temp.weights.hunt = 0.0;
    temp.weights.investigate = 0.0;
    temp.weights.groom = 0.0;
    temp.impulsivity = 0.0;
    let mut brain = SpatialBrain::new(temp.clone(), 17, 269.3176721434811).unwrap();
    let target = Point::new(400.0, 300.0);
    let c = SpatialCandidate {
        stimulus: None,
        region: Region { col: 2, row: 1 },
        point: target,
        route_cost: 100.0,
        heading_error: 0.0,
        rest_site: true,
    };
    assert!(!c.same_destination(
        &SpatialCandidate {
            point: Point::new(410.0, 300.0),
            ..c.clone()
        },
        6.0
    ));
    let mut p = Percept {
        tick: 0,
        hour: 12,
        body: Pose {
            center: Point::new(300.0, 300.0),
            heading: 0.0,
            speed: 0.0,
            eyes: Point::new(310.0, 300.0),
            mouth: Point::new(310.0, 300.0),
        },
        stimuli: vec![],
        candidates: vec![c],
        feedback: Feedback {
            stopped: true,
            ..Feedback::default()
        },
        urgent: false,
        quiet: false,
    };
    let first = brain.tick(&p).unwrap();
    assert_eq!(first.action, Action::Explore);
    assert!(matches!(first.goal, Goal::GoToPoint { target: pos, .. } if pos == target));
    let saved = brain.save().unwrap();
    let mut restored = SpatialBrain::restore(temp.clone(), &saved).unwrap();
    assert_eq!(brain, restored);
    p.tick = 1;
    p.body.center = target;
    p.feedback.arrived = true;
    p.candidates[0].route_cost = 0.0;
    assert_eq!(brain.tick(&p).unwrap(), restored.tick(&p).unwrap());
    assert_eq!(brain.visits.get("ground:2:1"), Some(&1));
    assert_eq!(brain, restored);
    // Legacy constructor and serialization remain specialized to rail candidates.
    let legacy = Brain::new(temp.clone(), 17, 269.3176721434811).unwrap();
    assert_eq!(
        legacy,
        Brain::restore(temp, &legacy.save().unwrap()).unwrap()
    );
}
