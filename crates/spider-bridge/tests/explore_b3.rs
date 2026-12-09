use spider_brain::Temperament;
use spider_bridge::{brain_host::BrainHost, CanonVec2, CanonicalSpecies};
use spider_core::Vec2;
use spider_world::{Rect, Window, WorldConfig};
use std::path::Path;

#[test]
fn shared_junction_is_not_a_refuge_but_exclusive_right_side_is() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let temperament =
        Temperament::load(include_str!("../../../species/temperament/generic.ron")).unwrap();
    let world = WorldConfig {
        screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
        windows: vec![
            Window {
                id: "left".into(),
                rect: Rect::new(Vec2::new(600.0, 600.0), Vec2::new(1200.0, 1000.0)).unwrap(),
                z: 1,
            },
            Window {
                id: "right".into(),
                rect: Rect::new(Vec2::new(1200.0, 800.0), Vec2::new(1600.0, 1200.0)).unwrap(),
                z: 2,
            },
        ],
        rail_offset: 0.0,
        margin_extra: 10.0,
    };
    let host = BrainHost::new(
        species,
        world,
        CanonVec2::new(1000.0, 600.0),
        0.0,
        temperament,
        17,
    )
    .unwrap();
    let candidates = host.candidates(&[]);
    assert!(candidates
        .iter()
        .any(|c| c.rail == "window:right" && c.refuge && c.point.x > 1231.0));
    assert!(candidates
        .iter()
        .filter(|c| c.rail == "window:right" && c.point.x <= 1231.0 && c.point.y <= 1031.0)
        .all(|c| !c.refuge));
}
