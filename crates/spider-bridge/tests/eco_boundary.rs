use spider_bridge::{eco_host::prey_stimulus, Scale, ScreenRect, ScreenVec2};
use spider_eco::{Eco, EcoConfig, Habitat, PreyKind, ScreenPoint, Span};
fn scale(s: f64) -> Scale {
    Scale::new(
        s,
        ScreenVec2::new(0.0, 0.0),
        1.0,
        ScreenRect {
            min: ScreenVec2::new(0.0, 0.0),
            max: ScreenVec2::new(2000.0, 1200.0),
        },
        10.0,
        120.0,
    )
    .unwrap()
}
#[test]
fn physical_prey_is_not_scaled_with_the_spider() {
    let habitat = Habitat::new(
        ScreenPoint::new(0.0, 0.0),
        ScreenPoint::new(2000.0, 1200.0),
        vec![Span {
            id: "top".into(),
            a: ScreenPoint::new(100.0, 200.0),
            b: ScreenPoint::new(900.0, 200.0),
        }],
    )
    .unwrap();
    let cfg = EcoConfig::load(include_str!("../../../species/ecology/generic.ron")).unwrap();
    let mut eco = Eco::new(cfg, 1).unwrap();
    eco.introduce_on_span(&habitat, PreyKind::Fly, "top", 0.5, 1)
        .unwrap();
    let stimulus = prey_stimulus(&eco, &eco.prey()[0]);
    let a = stimulus.to_canon(scale(0.25)).unwrap();
    let b = stimulus.to_canon(scale(0.5)).unwrap();
    assert_eq!(stimulus.size_px, 8.0);
    assert_eq!(a.size, 32.0);
    assert_eq!(b.size, 16.0);
    assert_eq!(a.pos.x, 2.0 * b.pos.x);
    assert_eq!(eco.prey()[0].pos, ScreenPoint::new(500.0, 200.0));
}
