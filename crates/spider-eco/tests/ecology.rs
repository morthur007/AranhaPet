use spider_eco::*;
fn p(x: f64, y: f64) -> ScreenPoint {
    ScreenPoint::new(x, y)
}
fn world() -> Habitat {
    Habitat::new(
        p(0.0, 0.0),
        p(1000.0, 700.0),
        vec![Span {
            id: "top".into(),
            a: p(100.0, 100.0),
            b: p(900.0, 100.0),
        }],
    )
    .unwrap()
}
fn config() -> EcoConfig {
    EcoConfig::load(include_str!("../../../species/ecology/generic.ron")).unwrap()
}
fn spider(x: f64, y: f64, vx: f64) -> Spider {
    Spider {
        center: p(x, y),
        mouth: p(x, y),
        velocity: p(vx, 0.0),
    }
}
#[test]
fn ant_reacts_to_approach_and_keeps_physical_speed() {
    let w = world();
    let mut c = config();
    c.ant_spawn_per_s = 0.0;
    c.fly_spawn_per_s = 0.0;
    let mut eco = Eco::new(c, 17).unwrap();
    eco.introduce_on_span(&w, PreyKind::Ant, "top", 0.5, -1)
        .unwrap();
    let before = eco.prey()[0].pos;
    eco.advance(&w, spider(450.0, 100.0, 20.0)).unwrap();
    let a = &eco.prey()[0];
    assert!(a.pos.xy().0 > before.xy().0);
    assert!((a.velocity.xy().0 - 22.0).abs() < 1e-8);
    assert_eq!(a.pos.xy().1, 100.0);
    assert!(a.landed());
}
#[test]
fn fly_lands_then_escapes_fast_approach_but_not_creep() {
    let w = world();
    let mut c = config();
    c.ant_spawn_per_s = 0.0;
    c.fly_spawn_per_s = 0.0;
    let mut eco = Eco::new(c, 7).unwrap();
    let id = eco.introduce_fly(&w, p(500.0, 300.0)).unwrap();
    let mut landed = false;
    for _ in 0..1000 {
        if eco
            .advance(&w, spider(0.0, 0.0, 0.0))
            .unwrap()
            .contains(&EcoEvent::Landed(id))
        {
            landed = true;
            break;
        }
    }
    assert!(landed);
    let (x, y) = eco.prey()[0].pos.xy();
    let events = eco.advance(&w, spider(x - 10.0, y, 6.0)).unwrap();
    assert!(!events.contains(&EcoEvent::TookOff(id)));
    assert!(eco.prey()[0].landed());
    let events = eco.advance(&w, spider(x - 10.0, y, 50.0)).unwrap();
    assert!(events.contains(&EcoEvent::TookOff(id)));
    assert!(!eco.prey()[0].landed());
    assert_eq!(eco.prey()[0].pos, p(x, y));
}
#[test]
fn only_edible_near_small_prey_can_be_consumed_once() {
    let w = world();
    let mut eco = Eco::new(config(), 5).unwrap();
    let id = eco
        .introduce_on_span(&w, PreyKind::Ant, "top", 0.5, 1)
        .unwrap();
    let q = CaptureQuery {
        id,
        mouth: p(500.0, 100.0),
        radius_px: 5.0,
        max_size_px: 20.0,
    };
    assert_eq!(
        eco.capture(CaptureQuery {
            mouth: p(520.0, 100.0),
            ..q
        }),
        None
    );
    assert_eq!(
        eco.capture(CaptureQuery {
            max_size_px: 6.0,
            ..q
        }),
        None
    );
    let flying = eco.introduce_fly(&w, p(500.0, 100.0)).unwrap();
    assert_eq!(eco.capture(CaptureQuery { id: flying, ..q }), None);
    assert_eq!(eco.capture(q), Some(EcoEvent::Captured(id, PreyKind::Ant)));
    assert_eq!(eco.capture(q), None);
    assert_eq!(eco.prey().len(), 1);
}
#[test]
fn lost_support_never_teleports_prey() {
    let w = world();
    let mut c = config();
    c.ant_spawn_per_s = 0.0;
    c.fly_spawn_per_s = 0.0;
    let mut eco = Eco::new(c, 5).unwrap();
    let ant = eco
        .introduce_on_span(&w, PreyKind::Ant, "top", 0.5, 1)
        .unwrap();
    let fly = eco
        .introduce_on_span(&w, PreyKind::Fly, "top", 0.5, 1)
        .unwrap();
    let pos = eco.prey()[1].pos;
    let empty = Habitat::new(p(0.0, 0.0), p(1000.0, 700.0), vec![]).unwrap();
    let events = eco.advance(&empty, spider(0.0, 0.0, 0.0)).unwrap();
    assert!(events.contains(&EcoEvent::LostSupport(ant)));
    assert!(events.contains(&EcoEvent::TookOff(fly)));
    assert_eq!(eco.prey()[0].pos, pos);
}
#[test]
fn deterministic_autonomous_population_and_no_teleport() {
    let w = world();
    let mut c = config();
    c.ant_spawn_per_s = 2.0;
    c.fly_spawn_per_s = 2.0;
    c.max_ants = 3;
    c.max_flies = 3;
    let mut a = Eco::new(c.clone(), 13).unwrap();
    let mut b = Eco::new(c, 13).unwrap();
    let mut landings = 0;
    for _ in 0..3600 {
        let before = a.prey().to_vec();
        let events = a.advance(&w, spider(0.0, 0.0, 0.0)).unwrap();
        assert_eq!(events, b.advance(&w, spider(0.0, 0.0, 0.0)).unwrap());
        assert_eq!(a.prey(), b.prey());
        landings += events
            .iter()
            .filter(|e| matches!(e, EcoEvent::Landed(_)))
            .count();
        assert!(a.prey().len() <= 6);
        for p in a.prey() {
            if let Some(old) = before.iter().find(|old| old.id == p.id) {
                assert!(p.pos.distance(old.pos) <= 90.0 * DT + 1e-8);
            }
        }
    }
    assert_eq!(a.prey().len(), 6);
    assert!(landings > 0);
}
#[test]
fn fly_perch_expires_between_three_and_twelve_seconds() {
    let w = world();
    let mut c = config();
    c.ant_spawn_per_s = 0.0;
    c.fly_spawn_per_s = 0.0;
    let mut eco = Eco::new(c, 77).unwrap();
    let id = eco
        .introduce_on_span(&w, PreyKind::Fly, "top", 0.5, 1)
        .unwrap();
    let mut departure = None;
    for tick in 0..=720 {
        if eco
            .advance(&w, spider(0.0, 0.0, 0.0))
            .unwrap()
            .contains(&EcoEvent::TookOff(id))
        {
            departure = Some(tick);
            break;
        }
    }
    assert!(departure.is_some_and(|tick| (180..=720).contains(&tick)));
}
