use spider_bridge::{
    eco_host::{habitat_from_continuous, spider_from_free},
    free_runtime::FreeRuntime,
    spatial_audit::AuditLimits,
    CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::{Body, Vec2};
use spider_eco::{Eco, EcoConfig, PreyKind, ScreenPoint};
use spider_world::{
    calculate_r_max,
    continuous::{ContinuousWorld, ScreenEnvelope},
    Rect,
};
use std::path::Path;

#[test]
fn physical_habitat_and_actual_mouth_follow_scale_not_center_inset() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let world = ContinuousWorld::new(
        Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
        ScreenEnvelope::new(
            calculate_r_max(&species.loaded().gait.legs),
            species.envelope().extent(),
            10.0,
        )
        .unwrap(),
    )
    .unwrap();
    let body = Body::new(Vec2::new(1200.0, 900.0), std::f64::consts::FRAC_PI_2);
    let mut runtime = FreeRuntime::new(
        world,
        &species,
        body,
        &root.join("species/anatomy/generic.ron"),
        AuditLimits::load(&root.join("species/biomechanics/generic.ron")).unwrap(),
    )
    .unwrap();
    let cfg = EcoConfig::load(include_str!("../../../species/ecology/generic.ron")).unwrap();
    for factor in [0.125, 0.5, 1.0, 2.0] {
        let origin = ScreenVec2::new(-17.0, 23.0);
        let screen = ScreenRect {
            min: origin,
            max: ScreenVec2::new(-17.0 + 2400.0 * factor, 23.0 + 1800.0 * factor),
        };
        let scale = Scale::new(
            factor,
            origin,
            1.0,
            screen,
            10.0,
            species.envelope().extent(),
        )
        .unwrap();
        let habitat = habitat_from_continuous(world, scale).unwrap();
        assert!(habitat.is_continuous() && habitat.spans().is_empty());
        let corner = ScreenPoint::new(-17.0, 23.0);
        assert!(habitat.contains(corner));
        assert!(!world.contains_center(Vec2::ZERO));
        assert!(!habitat.contains(ScreenPoint::new(-18.0, 23.0)));
        let spider = spider_from_free(&runtime, scale).unwrap();
        assert_eq!(
            spider.center.xy(),
            (-17.0 + 1200.0 * factor, 23.0 + 900.0 * factor)
        );
        assert_eq!(spider.velocity.xy(), (0.0, 0.0));
        let (mx, my) = species.envelope().anchors.mouth;
        let mouth = body.pos + Vec2::new(mx, my).rotate(body.heading);
        assert!(
            spider.mouth.distance(ScreenPoint::new(
                -17.0 + mouth.x * factor,
                23.0 + mouth.y * factor
            )) < 1e-9
        );
        let mut eco = Eco::new(cfg.clone(), 7).unwrap();
        eco.introduce_on_ground(&habitat, PreyKind::Ant, corner, 0.5)
            .unwrap();
        assert_eq!(eco.prey()[0].size_px, cfg.ant_size_px);
        eco.advance(&habitat, spider).unwrap();
        assert_eq!(eco.tick(), 1);
        assert_eq!(runtime.simulation().tick, 0);
    }
    runtime
        .issue(spider_world::free_navigation::FreeCommand::GoTo {
            target: Vec2::new(1200.0, 1000.0),
            tolerance: 6.0,
        })
        .unwrap();
    for _ in 0..20 {
        runtime.tick().unwrap();
    }
    let factor = 0.5;
    let origin = ScreenVec2::new(-17.0, 23.0);
    let screen = ScreenRect {
        min: origin,
        max: ScreenVec2::new(1183.0, 923.0),
    };
    let scale = Scale::new(
        factor,
        origin,
        1.0,
        screen,
        10.0,
        species.envelope().extent(),
    )
    .unwrap();
    let body = runtime.simulation().body;
    assert!(body.vel > 0.0);
    let observation = spider_from_free(&runtime, scale).unwrap();
    let expected = body.vel_world() * factor;
    assert_eq!(observation.velocity.xy(), (expected.x, expected.y));
}
