//! Real perched prey, no forced acknowledgement and no widened capture radius.
use spider_brain::Temperament;
use spider_bridge::{
    brain_host::BrainHost,
    eco_host::{habitat_from_world, EcoSession},
    spatial_audit::AuditLimits,
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::Vec2;
use spider_eco::{Eco, EcoConfig, EcoEvent, PreyKind};
use spider_world::{Rect, Window, WorldConfig};
use std::path::Path;

fn fixture(spatial: bool) -> (EcoSession, u64) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let scale = Scale::new(
        0.4,
        ScreenVec2::new(0.0, 0.0),
        1.0,
        ScreenRect {
            min: ScreenVec2::new(0.0, 0.0),
            max: ScreenVec2::new(960.0, 720.0),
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
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1900.0, 1100.0)).unwrap(),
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
    if spatial {
        host = host
            .with_spatial(
                &root.join("species/anatomy/generic.ron"),
                AuditLimits::load(&root.join("species/biomechanics/generic.ron")).unwrap(),
            )
            .unwrap();
    }
    host.brain_mut().drives.hunger = 1.0;
    let habitat = habitat_from_world(host.world(), scale).unwrap();
    let x = (host.pose().mouth.x + 45.0) * 0.4;
    let span = habitat
        .spans()
        .iter()
        .find(|s| {
            let (ax, ay) = s.a.xy();
            let (bx, by) = s.b.xy();
            s.id.starts_with("window:main:")
                && ay == 280.0
                && by == 280.0
                && ax.min(bx) <= x
                && ax.max(bx) >= x
        })
        .unwrap();
    let (ax, _) = span.a.xy();
    let (bx, _) = span.b.xy();
    let mut cfg = EcoConfig::load(include_str!("../../../species/ecology/generic.ron")).unwrap();
    cfg.ant_spawn_per_s = 0.0;
    cfg.fly_spawn_per_s = 0.0;
    let mut eco = Eco::new(cfg, 17).unwrap();
    let id = eco
        .introduce_on_span(&habitat, PreyKind::Fly, &span.id, (x - ax) / (bx - ax), 1)
        .unwrap();
    (EcoSession::new(host, eco, scale).unwrap(), id)
}

#[test]
fn perched_fly_is_captured_by_both_real_hosts_before_takeoff() {
    let (mut a, id) = fixture(false);
    let (mut b, other) = fixture(true);
    assert_eq!(id, other);
    for _ in 0..180 {
        let x = a.tick(&[], &[], 12, false, false).unwrap();
        let y = b.tick(&[], &[], 12, false, false).unwrap();
        assert_eq!(x.brain.decision, y.brain.decision);
        assert_eq!(x.brain.runtime.frame, y.brain.runtime.frame);
        assert_eq!(x.events, y.events);
        assert_eq!(x.confirmed, y.confirmed);
        assert!(x.rejected.is_none());
        assert!(!x.events.contains(&EcoEvent::TookOff(id)));
        if x.confirmed == Some(id) {
            let proof = x.evidence.expect("physical proof");
            assert!(proof.landed && proof.distance_px <= proof.radius_px);
            let old_hunger = a.host().brain().drives.hunger;
            let ack = a.tick(&[], &[], 12, false, false).unwrap();
            let paired = b.tick(&[], &[], 12, false, false).unwrap();
            assert_eq!(ack.acknowledged, Some(id));
            assert_eq!(ack.acknowledged, paired.acknowledged);
            assert!(a.host().brain().drives.hunger < old_hunger);
            assert_eq!(a.host().brain().drives, b.host().brain().drives);
            return;
        }
    }
    panic!("perched fly not captured before minimum dwell elapsed");
}
