//! Regression from the B6 Bold soak, seed 17, canonical tick 27170.
use spider_core::Vec2;
use spider_world::{
    first_invalid_path_edge, load_species, NavCommand, NavigationGraph, Navigator, Rect,
    SupportFrame, Window, World, WorldConfig,
};
use std::path::Path;

#[test]
fn near_rail_start_keeps_exact_projection_and_real_connector() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = load_species(&root.join("species/generic.ron")).expect("generic");
    let world = World::build(
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
            windows: vec![
                Window {
                    id: "main".into(),
                    rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1600.0, 1100.0))
                        .unwrap(),
                    z: 1,
                },
                Window {
                    id: "side".into(),
                    rect: Rect::new(Vec2::new(1600.0, 950.0), Vec2::new(2000.0, 1350.0))
                        .unwrap(),
                    z: 2,
                },
            ],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        270.0,
    )
    .unwrap();
    let graph = NavigationGraph::build(&world);
    for (x, expect_connector) in [(1599.9999999977426, false), (1599.99, true)] {
        let body = Vec2::new(x, 948.3116129652752);
        let projection = world.project_full("window:main", body).unwrap();
        let mut nav = Navigator::default();
        // Navigator has private state; initialize only its public support.
        nav.support = SupportFrame::Surface("main".into());
        nav.issue_with_graph(
            &world,
            &graph,
            body,
            NavCommand::Goal {
                rail: "window:side".into(),
                s: 1108.6024406796705,
            },
            &species.nav,
        )
        .unwrap();
        assert!(nav.path.len() >= 2);
        assert_eq!(nav.reentering, expect_connector);
        if expect_connector {
            assert_eq!(nav.path[0], body);
            assert_eq!(nav.path[1], projection.point);
            assert!((nav.reentry_connector_len() - body.dist(projection.point)).abs() < 1e-9);
        } else {
            assert_eq!(nav.path[0], projection.point);
            assert_eq!(nav.reentry_connector_len(), 0.0);
        }
        assert_eq!(
            first_invalid_path_edge(&world, &nav.path, nav.reentry_connector_len()),
            None
        );
    }
}
