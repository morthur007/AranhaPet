use spider_eco::{
    CaptureQuery, Eco, EcoConfig, EcoEvent, Habitat, PreyKind, ScreenPoint, Spider, DT,
};

fn p(x: f64, y: f64) -> ScreenPoint {
    ScreenPoint::new(x, y)
}
fn habitat() -> Habitat {
    Habitat::continuous(p(-100.0, -50.0), p(900.0, 650.0)).unwrap()
}
fn config() -> EcoConfig {
    let mut cfg = EcoConfig::load(include_str!("../../../species/ecology/generic.ron")).unwrap();
    cfg.ant_spawn_per_s = 0.0;
    cfg.fly_spawn_per_s = 0.0;
    cfg
}
fn observer(x: f64, y: f64, vx: f64) -> Spider {
    Spider {
        center: p(x, y),
        mouth: p(x, y),
        velocity: p(vx, 0.0),
    }
}

#[test]
fn ant_moves_diagonally_and_flees_radially() {
    let w = habitat();
    let cfg = config();
    let mut eco = Eco::new(cfg.clone(), 17).unwrap();
    eco.introduce_on_ground(
        &w,
        PreyKind::Ant,
        p(300.0, 300.0),
        std::f64::consts::FRAC_PI_4,
    )
    .unwrap();
    eco.advance(&w, observer(-100.0, -50.0, 0.0)).unwrap();
    let before = eco.prey()[0].pos;
    let (x, y) = before.xy();
    assert!(x > 300.0 && y > 300.0);
    assert!((before.distance(p(300.0, 300.0)) - cfg.ant_speed_px_s * DT).abs() < 1e-9);
    eco.advance(&w, observer(x - 10.0, y - 20.0, 0.0)).unwrap();
    let (nx, ny) = eco.prey()[0].pos.xy();
    assert!(nx > x && ny > y);
    assert!(((ny - y) - 2.0 * (nx - x)).abs() < 1e-9);
    assert!((eco.prey()[0].pos.distance(before) - cfg.ant_flee_speed_px_s * DT).abs() < 1e-9);
}

#[test]
fn reflection_at_corners_and_multiple_crossings_preserves_step_bound() {
    let cfg = config();
    for (width, height) in [(10.0, 7.0), (0.015, 0.025)] {
        let w = Habitat::continuous(p(-10.0, 20.0), p(-10.0 + width, 20.0 + height)).unwrap();
        let mut eco = Eco::new(cfg.clone(), 17).unwrap();
        eco.introduce_on_ground(&w, PreyKind::Ant, p(-10.0, 20.0), -2.3)
            .unwrap();
        for _ in 0..3600 {
            let before = eco.prey()[0].pos;
            assert!(eco
                .advance(&w, observer(900.0, 600.0, 0.0))
                .unwrap()
                .is_empty());
            let after = eco.prey()[0].pos;
            assert!(w.contains(after));
            assert!(after.distance(before) <= cfg.ant_speed_px_s * DT + 1e-9);
        }
    }
}

#[test]
fn fly_lands_off_rails_and_fast_approach_triggers_takeoff() {
    let w = habitat();
    let mut eco = Eco::new(config(), 7).unwrap();
    let id = eco.introduce_fly(&w, p(300.0, 300.0)).unwrap();
    let mut landed = false;
    for _ in 0..1000 {
        let before = eco.prey()[0].pos;
        let events = eco.advance(&w, observer(-100.0, -50.0, 0.0)).unwrap();
        assert!(eco.prey()[0].pos.distance(before) <= 90.0 * DT + 1e-9);
        if events.contains(&EcoEvent::Landed(id)) {
            landed = true;
            break;
        }
    }
    assert!(landed && eco.prey()[0].landed());
    assert!(w.spans().is_empty());
    let before = eco.prey()[0].pos;
    let (x, y) = before.xy();
    let events = eco.advance(&w, observer(x - 10.0, y, 6.0)).unwrap();
    assert!(!events.contains(&EcoEvent::TookOff(id)));
    let events = eco.advance(&w, observer(x - 10.0, y, 50.0)).unwrap();
    assert!(events.contains(&EcoEvent::TookOff(id)));
    assert!(!eco.prey()[0].landed());
    assert_eq!(eco.prey()[0].pos, before);
}

#[test]
fn capture_authority_and_topology_rejection() {
    let w = habitat();
    let legacy = Habitat::new(p(-100.0, -50.0), p(900.0, 650.0), vec![]).unwrap();
    let mut eco = Eco::new(config(), 5).unwrap();
    let pos = p(100.0, 150.0);
    let fly = eco.introduce_fly(&w, pos).unwrap();
    let id = eco
        .introduce_on_ground(&w, PreyKind::Ant, pos, 0.0)
        .unwrap();
    let before = eco.prey().to_vec();
    assert!(eco.advance(&legacy, observer(0.0, 0.0, 0.0)).is_err());
    assert!(eco.introduce_fly(&legacy, pos).is_err());
    assert!(eco
        .introduce_on_ground(&w, PreyKind::Ant, p(1000.0, 150.0), 0.0)
        .is_err());
    assert_eq!(eco.tick(), 0);
    assert_eq!(eco.prey(), before);
    let q = CaptureQuery {
        id,
        mouth: pos,
        radius_px: 5.0,
        max_size_px: 20.0,
    };
    assert_eq!(eco.capture(CaptureQuery { id: fly, ..q }), None);
    assert_eq!(
        eco.capture(CaptureQuery {
            max_size_px: 6.0,
            ..q
        }),
        None
    );
    assert_eq!(
        eco.capture(CaptureQuery {
            mouth: p(110.0, 150.0),
            ..q
        }),
        None
    );
    assert_eq!(eco.capture(q), Some(EcoEvent::Captured(id, PreyKind::Ant)));
    assert_eq!(eco.capture(q), None);
    let perched = eco
        .introduce_on_ground(&w, PreyKind::Fly, pos, 0.0)
        .unwrap();
    assert_eq!(
        eco.capture(CaptureQuery { id: perched, ..q }),
        Some(EcoEvent::Captured(perched, PreyKind::Fly))
    );
}

#[test]
fn continuous_dwell_keeps_existing_three_to_twelve_second_contract() {
    let w = habitat();
    let mut eco = Eco::new(config(), 77).unwrap();
    let pos = p(300.0, 300.0);
    let id = eco
        .introduce_on_ground(&w, PreyKind::Fly, pos, 0.0)
        .unwrap();
    let mut departure = None;
    for tick in 0..=720 {
        let events = eco.advance(&w, observer(-100.0, -50.0, 0.0)).unwrap();
        assert_eq!(eco.prey()[0].pos, pos);
        if events.contains(&EcoEvent::TookOff(id)) {
            departure = Some(tick);
            break;
        }
        assert!(eco.prey()[0].landed());
    }
    assert!(departure.is_some_and(|tick| (180..=720).contains(&tick)));
    assert!(!eco.prey()[0].landed());
}

#[test]
fn empty_legacy_habitat_is_not_ground() {
    let legacy = Habitat::new(p(-100.0, -50.0), p(900.0, 650.0), vec![]).unwrap();
    assert!(!legacy.is_continuous());
    let mut cfg = config();
    cfg.ant_spawn_per_s = 2.0;
    cfg.fly_spawn_per_s = 2.0;
    let mut eco = Eco::new(cfg, 17).unwrap();
    assert!(eco
        .introduce_on_ground(&legacy, PreyKind::Ant, p(100.0, 150.0), 0.0)
        .is_err());
    for _ in 0..3600 {
        let events = eco.advance(&legacy, observer(-100.0, -50.0, 0.0)).unwrap();
        assert!(!events
            .iter()
            .any(|event| matches!(event, EcoEvent::Landed(_))));
    }
    assert!(!eco.prey().is_empty());
    assert!(eco
        .prey()
        .iter()
        .all(|prey| prey.kind == PreyKind::Fly && !prey.landed()));
}

#[test]
fn continuous_paired_population_and_bounded_motion() {
    let w = habitat();
    let mut cfg = config();
    cfg.ant_spawn_per_s = 2.0;
    cfg.fly_spawn_per_s = 2.0;
    for seed in [7, 17, 29] {
        let mut a = Eco::new(cfg.clone(), seed).unwrap();
        let mut b = Eco::new(cfg.clone(), seed).unwrap();
        let (mut births, mut landings, mut departures) = (0, 0, 0);
        let mut diagonal = false;
        for tick in 0..36_000 {
            let before = a.prey().to_vec();
            let spider = observer(-100.0, -50.0, 0.0);
            let events = a.advance(&w, spider).unwrap();
            assert_eq!(events, b.advance(&w, spider).unwrap());
            assert_eq!(a.prey(), b.prey());
            assert_eq!(a.tick(), tick + 1);
            for event in events {
                match event {
                    EcoEvent::Spawned(..) => births += 1,
                    EcoEvent::Landed(_) => landings += 1,
                    EcoEvent::TookOff(_) => departures += 1,
                    other => panic!("unexpected event {other:?}"),
                }
            }
            for (kind, cap) in [
                (PreyKind::Ant, cfg.max_ants),
                (PreyKind::Fly, cfg.max_flies),
            ] {
                assert!(a.prey().iter().filter(|p| p.kind == kind).count() <= cap);
            }
            for prey in a.prey() {
                assert!(w.contains(prey.pos));
                if let Some(old) = before.iter().find(|p| p.id == prey.id) {
                    let limit = match prey.kind {
                        PreyKind::Ant => cfg.ant_flee_speed_px_s,
                        PreyKind::Fly => cfg.fly_speed_px_s,
                    };
                    assert!(prey.pos.distance(old.pos) <= limit * DT + 1e-8);
                    let (x, y) = prey.pos.xy();
                    let (ox, oy) = old.pos.xy();
                    let (vx, vy) = prey.velocity.xy();
                    assert!((vx - (x - ox) / DT).abs() < 1e-8);
                    assert!((vy - (y - oy) / DT).abs() < 1e-8);
                    diagonal |= prey.kind == PreyKind::Ant
                        && (x - ox).abs() > 1e-6
                        && (y - oy).abs() > 1e-6;
                }
            }
        }
        assert_eq!(births, cfg.max_ants + cfg.max_flies);
        assert!(landings > 0 && departures > 0 && diagonal);
        println!(
            "seed={seed} ticks={} births={births} landings={landings} takeoffs={departures}",
            a.tick()
        );
    }
}
