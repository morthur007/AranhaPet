//! Same canonical script through three physical boundary scales.
use spider_brain::{Kind, Point, Stimulus, Temperament};
use spider_bridge::{
    brain_host::{BrainHost, ScreenStimulus},
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::Vec2;
use spider_world::{Rect, Window, WorldConfig};
use std::path::Path;

fn fixture(k: f64) -> (BrainHost, Scale) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let scale = Scale::new(
        k,
        ScreenVec2::new(0.0, 0.0),
        1.0,
        ScreenRect {
            min: ScreenVec2::new(0.0, 0.0),
            max: ScreenVec2::new(2400.0 * k, 1800.0 * k),
        },
        10.0,
        species.envelope().extent(),
    )
    .unwrap();
    let temp = Temperament::load(include_str!("../../../species/temperament/generic.ron")).unwrap();
    let mut host = BrainHost::new(
        species,
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1500.0, 1100.0)).unwrap(),
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        CanonVec2::new(1000.0, 700.0),
        0.0,
        temp,
        17,
    )
    .unwrap();
    host.brain_mut().drives.hunger = 1.0;
    (host, scale)
}
fn screen(s: &Stimulus, scale: Scale) -> ScreenStimulus {
    ScreenStimulus {
        id: s.id,
        kind: s.kind,
        pos: scale.to_screen(CanonVec2::from_core(s.pos.vec())).unwrap(),
        vel: scale
            .vector_to_screen(CanonVec2::from_core(s.vel.vec()))
            .unwrap(),
        intensity: s.intensity,
        novelty: s.novelty,
        age: s.age,
        size_px: scale.linear_to_screen(s.size).unwrap(),
        landed: s.landed,
    }
}
#[test]
fn canonical_brain_script_matches_at_point_two_point_four_and_one() {
    let mut hosts = [fixture(0.2), fixture(0.4), fixture(1.0)];
    let prey = Stimulus {
        id: 1,
        kind: Kind::Fly,
        pos: Point::new(1450.0, 700.0),
        vel: Point::default(),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 20.0,
        landed: true,
    };
    let mut pending = None;
    let mut consumed = false;
    for tick in 0..1800 {
        let mut outputs = vec![];
        for (host, scale) in &mut hosts {
            let stimuli = if consumed {
                vec![]
            } else {
                vec![screen(&prey, *scale)]
            };
            let output = host
                .tick_screen(*scale, &stimuli, &[], 12, false, false, pending)
                .unwrap();
            outputs.push(output);
        }
        for output in &outputs[1..] {
            assert_eq!(output.decision, outputs[0].decision, "decision tick {tick}");
            assert_eq!(
                output.runtime.frame, outputs[0].runtime.frame,
                "frame tick {tick}"
            );
            assert_eq!(output.feedback, outputs[0].feedback, "feedback tick {tick}");
        }
        pending = outputs[0].decision.capture;
        consumed |= pending.is_some();
    }
    assert!(consumed && pending.is_none());
    assert_eq!(
        hosts[0].0.brain().save().unwrap(),
        hosts[1].0.brain().save().unwrap()
    );
    assert_eq!(
        hosts[0].0.brain().save().unwrap(),
        hosts[2].0.brain().save().unwrap()
    );
}
