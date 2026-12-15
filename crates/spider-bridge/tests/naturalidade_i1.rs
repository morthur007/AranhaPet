use spider_bridge::{
    procedural_gait::{GroundCommand, ProceduralGait, Species, DT},
    procedural_hunt::{Hunt, HuntPhase},
};
use spider_core::Vec2;
use spider_eco::ground::Kind;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn rest_moves_the_body_without_relocating_contacts() {
    for species in Species::ALL {
        let mut motor = ProceduralGait::load(&root(), species).unwrap();
        assert_eq!(motor.lab_tick_seconds(), DT);
        assert_eq!(DT, 1.0 / 240.0);
        let initial = motor.frame().clone();
        let mut expression = false;
        for _ in 0..480 {
            let frame = motor.step_lab(GroundCommand::default()).unwrap();
            assert_eq!(frame.body.origin.xy(), initial.body.origin.xy());
            assert_eq!(frame.body.yaw, initial.body.yaw);
            expression |= (frame.body.origin.z - initial.body.origin.z).abs() > 1e-4;
            for (old, new) in initial.legs.iter().zip(&frame.legs) {
                assert!(new.stance);
                assert_eq!(old.target, new.target);
                let geometry = new.geometry.as_ref().unwrap();
                assert!(geometry.joints[7].dist(new.target) < 1e-7);
                assert!(geometry.joints.iter().all(|p| p.z >= -1e-8));
            }
            assert!(frame.min_capsule_clearance.is_some_and(|gap| gap > 0.0));
        }
        assert!(expression, "{species:?}: rest posture was never accepted");
        assert!(motor.velocity_limit(Vec2::new(0.0, 1.0)) < motor.profile().max_speed);
        assert!(motor.velocity_limit(Vec2::new(-1.0, 0.0)) < motor.profile().max_speed);
        assert_eq!(
            motor.velocity_limit(Vec2::new(1.0, 0.0)),
            motor.profile().max_speed
        );
    }
}

#[test]
fn takeoff_speed_is_bounded_in_a_real_hunt() {
    let mut hunt = Hunt::load(&root(), Species::Phidippus, Kind::Ant).unwrap();
    let dt = hunt.motor().lab_tick_seconds();
    let gravity = hunt.motor().rig().units.mm_to_u(9806.65).unwrap();
    let limit = hunt.motor().rig().units.mm_to_u(970.0).unwrap();
    let mut previous: Option<spider_core::vec3::Vec3> = None;
    for _ in 0..7_200 {
        hunt.step().unwrap();
        if hunt.phase() == HuntPhase::Flight {
            let current = hunt.frame().body.origin;
            if let Some(start) = previous {
                let delta = current - start;
                let vx = delta.xy().len() / dt;
                let vz = delta.z / dt + 0.5 * gravity * dt;
                assert!(vz > 0.0, "first flight interval must ascend");
                assert!(vx.hypot(vz) <= limit + 1e-6);
                return;
            }
            previous = Some(current);
        }
    }
    panic!("no ballistic launch observed in 30 seconds");
}
