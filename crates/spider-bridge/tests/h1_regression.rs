//! H1.5: full circles, moving targets, running and four borders. No brain tuning.
use spider_bridge::{free_runtime::FreeRuntime, spatial_audit::AuditLimits, CanonicalSpecies};
use spider_core::{Body, Vec2};
use spider_runtime::Pace;
use spider_world::{
    calculate_r_max,
    continuous::{ContinuousWorld, ScreenEnvelope},
    free_navigation::FreeCommand,
    Rect,
};
use std::path::Path;

fn fixture(pos: Vec2, heading: f64) -> FreeRuntime {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sp = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let world = ContinuousWorld::new(
        Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
        ScreenEnvelope::new(
            calculate_r_max(&sp.loaded().gait.legs),
            sp.envelope().extent(),
            10.0,
        )
        .unwrap(),
    )
    .unwrap();
    FreeRuntime::new(
        world,
        &sp,
        Body::new(pos, heading),
        &root.join("species/anatomy/generic.ron"),
        AuditLimits::load(&root.join("species/biomechanics/generic.ron")).unwrap(),
    )
    .unwrap()
}

fn tick(r: &mut FreeRuntime) -> spider_bridge::free_runtime::FreeTick {
    let old = r.simulation().body;
    let t = r.simulation().tick;
    let x = r
        .tick()
        .unwrap_or_else(|e| panic!("tick={t} body={old:?}: {e}"));
    assert_eq!(x.frame.tick, t + 1);
    assert_eq!(x.spatial.tick, t + 1);
    assert_eq!(r.audit().frames, t + 1);
    assert!(r.audit().passed());
    assert!(x.frame.violations.is_empty());
    assert!(r.world().contains_center(x.frame.body.pos));
    assert!(x.frame.body.pos.dist(old.pos) <= 200.0 / 60.0 + 1e-9);
    assert!(!r.latched(), "tick={t} {:?}", x.disposition);
    x
}

fn stop(r: &mut FreeRuntime) {
    r.issue(FreeCommand::Hold).unwrap();
    for _ in 0..300 {
        if tick(r).arrived {
            assert!(r.settled());
            return;
        }
    }
    panic!("stop timeout at tick {}", r.simulation().tick);
}

#[test]
fn complete_circles_in_both_directions() {
    // 15 u/s and 0.05 rad/s fit the existing directional table (radius 300 u).
    // Use the actual integrated yaw, not requested yaw or elapsed time alone.
    for sign in [-1.0, 1.0] {
        let start = Vec2::new(1200.0, 900.0 - sign * 300.0);
        let mut r = fixture(start, 0.0);
        r.set_pace(Pace::Creep).unwrap();
        r.issue(FreeCommand::Steer {
            speed: 15.0,
            omega: sign * 0.05,
        })
        .unwrap();
        let mut angle = 0.0;
        let mut length = 0.0;
        let mut sectors = [false; 4];
        for _ in 0..9000 {
            let prev = r.simulation().body.pos;
            let x = tick(&mut r);
            angle += sign * x.frame.body.omega / 60.0;
            length += prev.dist(x.frame.body.pos);
            let sector = ((angle / std::f64::consts::FRAC_PI_2).floor() as usize).min(3);
            sectors[sector] = true;
            if angle >= std::f64::consts::TAU {
                break;
            }
        }
        stop(&mut r);
        let closure = r.simulation().body.pos.dist(start);
        println!("circle sign={sign} angle={angle:.9} length={length:.6} closure={closure:.6} hash={:016x} margin={:?} audit={:?}", r.simulation().trajectory_hash(), r.margin_stats(), r.audit());
        assert!(angle >= std::f64::consts::TAU && sectors.into_iter().all(|x| x));
        assert!(length > 1700.0 && closure < 30.0);
    }
}

#[test]
fn retarget_moving_point_without_reset() {
    let mut r = fixture(Vec2::new(900.0, 900.0), 0.0);
    let mut target = Vec2::new(1000.0, 900.0);
    let mut near = 0;
    let mut retargets_while_moving = 0;
    for i in 0_u32..600 {
        // Constant 6 u/s moving target; update at 10 Hz.
        target.x = 1000.0 + f64::from(i) * 0.1;
        if i.is_multiple_of(6) {
            retargets_while_moving += u64::from(r.simulation().body.vel > 0.0);
            r.issue(FreeCommand::GoTo {
                target,
                tolerance: 6.0,
            })
            .unwrap();
        }
        let x = tick(&mut r);
        if i >= 300 && x.frame.body.pos.dist(target) <= 12.0 {
            near += 1;
        }
    }
    r.issue(FreeCommand::GoTo {
        target,
        tolerance: 6.0,
    })
    .unwrap();
    let mut arrived = false;
    for _ in 0..300 {
        if tick(&mut r).arrived {
            arrived = true;
            break;
        }
    }
    println!("moving target near_ticks={near}/300 moving_retargets={retargets_while_moving} final_error={:.6}", r.simulation().body.pos.dist(target));
    assert!(retargets_while_moving > 0 && near >= 240 && arrived);
    assert!(r.settled());
}

#[test]
fn straight_walk_and_run_cruise_and_brake() {
    for (pace, speed) in [(Pace::Walk, 45.0), (Pace::Run, 200.0)] {
        let start = Vec2::new(600.0, 900.0);
        let mut r = fixture(start, 0.0);
        r.set_pace(pace).unwrap();
        r.issue(FreeCommand::Steer { speed, omega: 0.0 }).unwrap();
        let mut sum = 0.0;
        for i in 0..180 {
            let x = tick(&mut r);
            if i >= 120 {
                sum += x.frame.body.vel;
            }
        }
        let efficiency = sum / (60.0 * speed);
        let before = r.simulation().body.pos;
        stop(&mut r);
        let brake = r.simulation().body.pos.dist(before);
        println!(
            "pace={pace:?} cruise_efficiency={efficiency:.9} brake_u={brake:.6} hash={:016x}",
            r.simulation().trajectory_hash()
        );
        assert!(efficiency >= 0.8);
        // Existing 200 u/s ramp; conservative 1-tick allowance.
        assert!(brake <= speed * speed / (2.0 * 180.0) + speed / 60.0 + 1e-6);
    }
}

#[test]
fn approach_all_four_borders() {
    for (start, heading, target) in [
        (Vec2::new(2000.0, 900.0), 0.0, Vec2::new(2118.0, 900.0)),
        (
            Vec2::new(400.0, 900.0),
            std::f64::consts::PI,
            Vec2::new(282.0, 900.0),
        ),
        (
            Vec2::new(1200.0, 1400.0),
            std::f64::consts::FRAC_PI_2,
            Vec2::new(1200.0, 1518.0),
        ),
        (
            Vec2::new(1200.0, 400.0),
            -std::f64::consts::FRAC_PI_2,
            Vec2::new(1200.0, 282.0),
        ),
    ] {
        let mut r = fixture(start, heading);
        r.issue(FreeCommand::GoTo {
            target,
            tolerance: 6.0,
        })
        .unwrap();
        let mut arrived = false;
        for _ in 0..1200 {
            if tick(&mut r).arrived {
                arrived = true;
                break;
            }
        }
        assert!(arrived && r.settled(), "target={target:?}");
        println!(
            "border target={target:?} error={:.9}",
            r.simulation().body.pos.dist(target)
        );
    }
}
