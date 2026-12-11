use spider_bridge::{free_runtime::FreeRuntime, spatial_audit::AuditLimits, CanonicalSpecies};
use spider_core::{Body, Vec2};
use spider_world::{
    calculate_r_max,
    continuous::{ContinuousWorld, ScreenEnvelope},
    free_navigation::FreeCommand,
    Rect,
};
use std::path::Path;

fn fixture(position: Vec2, heading: f64) -> FreeRuntime {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits");
    let envelope = ScreenEnvelope::new(
        calculate_r_max(&species.loaded().gait.legs),
        species.envelope().extent(),
        10.0,
    )
    .expect("envelope");
    let world = ContinuousWorld::new(
        Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).expect("screen"),
        envelope,
    )
    .expect("world");
    FreeRuntime::new(
        world,
        &species,
        Body::new(position, heading),
        &root.join("species/anatomy/generic.ron"),
        limits,
    )
    .expect("initial B6 posture")
}

fn tick(runtime: &mut FreeRuntime) -> spider_bridge::free_runtime::FreeTick {
    let old = runtime.simulation().tick;
    let result = runtime.tick().unwrap_or_else(|e| panic!("tick {old}: {e}"));
    assert_eq!(result.frame.tick, old + 1);
    assert_eq!(result.spatial.tick, old + 1);
    assert!(runtime.world().contains_center(result.frame.body.pos));
    assert!(result.frame.violations.is_empty());
    assert!(runtime.audit().passed());
    result
}

fn arrive(runtime: &mut FreeRuntime, target: Vec2, max_ticks: usize) {
    runtime
        .issue(FreeCommand::GoTo {
            target,
            tolerance: 6.0,
        })
        .expect("goal");
    for _ in 0..max_ticks {
        let frame = tick(runtime);
        assert!(
            !runtime.latched(),
            "unexpected brake: {:?}",
            frame.disposition
        );
        if frame.arrived {
            assert!(runtime.settled());
            assert!(runtime.simulation().body.pos.dist(target) <= 6.0);
            return;
        }
    }
    panic!(
        "arrival timeout at {:?}, target={target:?}",
        runtime.simulation().body
    );
}

#[test]
fn eight_directions_from_same_initial_heading() {
    let center = Vec2::new(1200.0, 900.0);
    for direction in 0..8 {
        let heading = f64::from(direction) * std::f64::consts::FRAC_PI_4;
        let mut runtime = fixture(center, 0.0);
        let target = center + Vec2::from_angle(heading) * 100.0;
        arrive(&mut runtime, target, 2400);
        println!(
            "direction={direction} ticks={} error={:.6} hash={:016x} stats={:?} margin={:?}",
            runtime.simulation().tick,
            runtime.simulation().body.pos.dist(target),
            runtime.simulation().trajectory_hash(),
            runtime.stats(),
            runtime.margin_stats(),
        );
    }
}

#[test]
fn retarget_and_repeat_are_deterministic() {
    fn replay() -> FreeRuntime {
        let mut runtime = fixture(Vec2::new(1200.0, 900.0), 0.0);
        runtime
            .issue(FreeCommand::GoTo {
                target: Vec2::new(1500.0, 900.0),
                tolerance: 6.0,
            })
            .unwrap();
        for _ in 0..90 {
            tick(&mut runtime);
            assert!(!runtime.latched());
        }
        arrive(&mut runtime, Vec2::new(1450.0, 970.0), 2400);
        runtime
    }
    let first = replay();
    let second = replay();
    assert_eq!(first.simulation(), second.simulation());
    assert_eq!(first.audit(), second.audit());
    assert_eq!(first.stats(), second.stats());
    assert_eq!(first.margin_stats(), second.margin_stats());
}

#[test]
fn curved_motion_and_real_stop() {
    let mut runtime = fixture(Vec2::new(1200.0, 900.0), 0.0);
    runtime
        .issue(FreeCommand::Steer {
            speed: 25.0,
            omega: 0.04,
        })
        .unwrap();
    for _ in 0..180 {
        tick(&mut runtime);
        assert!(!runtime.latched());
    }
    let body = runtime.simulation().body;
    assert!(body.heading > 0.01);
    assert!(body.pos.x > 1250.0);
    assert!(body.pos.y > 900.0);
    runtime.issue(FreeCommand::Hold).unwrap();
    for _ in 0..300 {
        if tick(&mut runtime).arrived {
            assert!(runtime.settled());
            return;
        }
    }
    panic!("Stop did not settle");
}

#[test]
fn edge_goal_and_invalid_goal_preserve_state() {
    let mut runtime = fixture(Vec2::new(2000.0, 900.0), 0.0);
    let edge = runtime.world().safe_zone().max.x;
    arrive(&mut runtime, Vec2::new(edge - 2.0, 900.0), 1000);
    let before = runtime.simulation().clone();
    assert!(runtime
        .issue(FreeCommand::GoTo {
            target: Vec2::new(edge + 1.0, 900.0),
            tolerance: 6.0,
        })
        .is_err());
    assert_eq!(runtime.simulation(), &before);
    assert!(runtime
        .issue(FreeCommand::Face { heading: f64::NAN })
        .is_err());
    assert_eq!(runtime.simulation(), &before);
}

#[test]
fn outward_motion_latches_and_requires_explicit_resume() {
    let mut runtime = fixture(Vec2::new(2119.99, 900.0), 0.0);
    runtime
        .issue(FreeCommand::Steer {
            speed: 45.0,
            omega: 0.0,
        })
        .unwrap();
    let first = tick(&mut runtime);
    assert!(runtime.latched(), "{:?}", first.disposition);
    assert!(!first.arrived);
    assert!(runtime.issue(FreeCommand::Hold).is_err());
    for _ in 0..300 {
        if runtime.settled() {
            break;
        }
        assert!(!tick(&mut runtime).arrived);
    }
    runtime.resume(FreeCommand::Hold).expect("explicit resume");
    assert!(tick(&mut runtime).arrived);
    assert!(!runtime.latched());
}

#[test]
fn boundary_retarget_during_run_recovers_without_latching() {
    use spider_runtime::Pace;
    let start = Vec2::new(600.0, 310.0);
    let mut runtime = fixture(start, -0.16633016799453626);
    runtime.set_pace(Pace::Run).unwrap();
    runtime
        .issue(FreeCommand::GoTo {
            target: Vec2::new(770.0, 281.0),
            tolerance: 6.0,
        })
        .unwrap();
    for _ in 0..40 {
        let frame = tick(&mut runtime);
        assert!(!runtime.latched(), "{:?}", frame.disposition);
    }
    assert!(runtime.simulation().body.vel > 45.0);
    arrive(&mut runtime, Vec2::new(850.0, 288.0), 2400);
    assert_eq!(runtime.stats().brakes, 0);
    assert_eq!(runtime.stats().rejected, 0);
    assert_eq!(runtime.margin_stats().stop_interventions, 0);
}
