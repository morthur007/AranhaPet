use spider_brain::senses::{
    Channel, GroundPulse, Observer, Perception, PreyClass, SenseSpecies, Visual,
};
use spider_core::{vec3::Vec3, Vec2};

#[test]
fn peripheral_detection_is_coarse_and_occlusion_leaves_only_memory() {
    let mut sense = Perception::new(SenseSpecies::Phidippus, 100.0).unwrap();
    let observer = Observer {
        center: Vec2::ZERO,
        heading: 0.0,
    };
    let sight = Visual {
        id: 3,
        position: Vec3::new(80.37, 140.27, 11.36),
        velocity: Vec2::new(21.12, 5.0),
        class: PreyClass::Fly,
    };
    sense
        .sample(0.0, observer, &[sight], &[], |_, _| true)
        .unwrap();
    let peripheral = sense.live(3).unwrap();
    assert_eq!(peripheral.channel, Channel::Peripheral);
    assert_eq!(peripheral.class, None);
    assert_eq!(peripheral.height, None);
    assert_ne!(peripheral.position, sight.position.xy());

    let facing = Observer {
        heading: sight.position.xy().angle(),
        ..observer
    };
    sense
        .sample(0.10, facing, &[sight], &[], |_, _| true)
        .unwrap();
    let inspected = sense.live(3).unwrap();
    assert_eq!(inspected.channel, Channel::Inspection);
    assert_eq!(inspected.class, Some(PreyClass::Fly));
    assert!(inspected.uncertainty < peripheral.uncertainty);

    sense
        .sample(0.30, facing, &[sight], &[], |_, _| false)
        .unwrap();
    assert!(sense.live(3).is_none());
    let remembered = sense.track(3).unwrap();
    assert!(remembered.uncertainty > inspected.uncertainty);
    sense.sample(4.0, facing, &[], &[], |_, _| true).unwrap();
    assert!(sense.track(3).is_none());
}

#[test]
fn ground_pulses_are_species_specific() {
    let observer = Observer {
        center: Vec2::ZERO,
        heading: 0.0,
    };
    let pulse = GroundPulse {
        id: 8,
        position: Vec2::new(-301.0, 20.0),
        amplitude: 1.0,
    };
    for (species, detects) in [
        (SenseSpecies::Phidippus, false),
        (SenseSpecies::Trochosa, true),
        (SenseSpecies::Latrodectus, false),
    ] {
        let mut sense = Perception::new(species, 100.0).unwrap();
        sense
            .sample(0.0, observer, &[], &[pulse], |_, _| false)
            .unwrap();
        assert_eq!(sense.live(8).is_some(), detects);
        if let Some(evidence) = sense.live(8) {
            assert_eq!(evidence.channel, Channel::Ground);
            assert!(evidence.class.is_none() && evidence.height.is_none());
            assert_ne!(evidence.position, pulse.position);
        }
    }
}

#[test]
fn prey_identity_and_places_survive_temporary_loss_of_detail() {
    use spider_brain::senses::LandmarkKind;
    let mut sense = Perception::new(SenseSpecies::Trochosa, 100.0).unwrap();
    let observer = Observer {
        center: Vec2::ZERO,
        heading: 0.0,
    };
    let sight = Visual {
        id: 4,
        position: Vec3::new(110.5, 10.24, 0.0),
        velocity: Vec2::ZERO,
        class: PreyClass::Cricket,
    };
    sense
        .sample(0.0, observer, &[sight], &[], |_, _| true)
        .unwrap();
    let site = Vec2::new(24.03, 12.26);
    sense.remember_place(LandmarkKind::Interest, 0, site);
    sense
        .sample(
            0.20,
            Observer {
                heading: -1.4,
                ..observer
            },
            &[sight],
            &[],
            |_, _| true,
        )
        .unwrap();
    assert_eq!(sense.live(4).unwrap().channel, Channel::Peripheral);
    assert_eq!(sense.live(4).unwrap().class, None);
    assert_eq!(sense.remembered_class(4), Some(PreyClass::Cricket));
    sense.sample(2.0, observer, &[], &[], |_, _| false).unwrap();
    assert!(sense.remembered_class(4).is_none());
    let landmark = sense.places().next().unwrap();
    assert_ne!(landmark.position, site);
    assert!(landmark.position.dist(site) <= landmark.uncertainty);
    assert_eq!(landmark.seen_at, 0.0);
}

#[test]
fn web_localization_uses_known_strand_bins_and_expires() {
    let ends = [Vec2::new(0.0, 20.0), Vec2::new(140.0, 20.0)];
    let contact = Vec2::new(53.26, 27.0);
    let observer = Observer {
        center: Vec2::ZERO,
        heading: 0.0,
    };
    let mut widow = Perception::new(SenseSpecies::Latrodectus, 100.0).unwrap();
    let mut wolf = Perception::new(SenseSpecies::Trochosa, 100.0).unwrap();
    assert!(wolf.hear_web(3, ends, contact, 0.8).is_none());
    assert!(widow.hear_web(3, ends, contact, 0.05).is_none());
    assert!(widow.web_cue(3).is_none());
    let cue = widow.hear_web(3, ends, contact, 0.6).unwrap();
    assert_eq!(cue.position.y, 20.0);
    assert_ne!(cue.position.x, contact.x);
    assert!(cue.position.dist(contact) <= cue.uncertainty);
    widow.sample(3.1, observer, &[], &[], |_, _| true).unwrap();
    assert!(widow.web_cue(3).is_none());
}
