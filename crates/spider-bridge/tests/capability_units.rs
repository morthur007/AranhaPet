use spider_bridge::{
    capability_units::{
        CanonicalMotion, LinearMagnitudes, MotionMeter, MotionUnits, RelativeMotion,
    },
    free_runtime::FreeRuntime,
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
    CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::{Body, FrameReport, Vec2};
use spider_world::{
    calculate_r_max,
    continuous::{ContinuousWorld, ScreenEnvelope},
    free_navigation::FreeCommand,
    Rect,
};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn close(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0),
        "{a} != {b}"
    );
}

fn values() -> LinearMagnitudes {
    LinearMagnitudes {
        distance: 3.0,
        speed: 5.0,
        acceleration: 10.0,
        braking: 8.0,
        step_length: 0.25,
    }
}

fn compare(a: LinearMagnitudes, b: LinearMagnitudes) {
    close(a.distance, b.distance);
    close(a.speed, b.speed);
    close(a.acceleration, b.acceleration);
    close(a.braking, b.braking);
    close(a.step_length, b.step_length);
}

#[test]
fn round_trip_all_linear_domains_and_graphical_scale() {
    let relative = RelativeMotion::new(values()).unwrap();
    for l in [82.0, 164.0, 328.0] {
        for factor in [0.125, 0.4, 1.0, 2.0] {
            let units = MotionUnits::new(l, factor).unwrap();
            let canon = units.to_canonical(relative).unwrap();
            close(canon.values().distance, 3.0 * l);
            close(canon.values().speed, 5.0 * l);
            close(canon.values().acceleration, 10.0 * l);
            close(canon.values().braking, 8.0 * l);
            close(canon.values().step_length, 0.25 * l);
            close(units.body_length_px(), l * factor);
            let px = units.canonical_to_pixels(canon).unwrap();
            compare(
                px.values(),
                units.relative_to_pixels(relative).unwrap().values(),
            );
            compare(
                canon.values(),
                units.pixels_to_canonical(px).unwrap().values(),
            );
            compare(
                relative.values(),
                units.to_relative(canon).unwrap().values(),
            );
            compare(
                relative.values(),
                units.pixels_to_relative(px).unwrap().values(),
            );
        }
    }
}

#[test]
fn invalid_dimensions_and_overflow_are_rejected_including_ron() {
    for x in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(MotionUnits::new(x, 1.0).is_err());
        assert!(MotionUnits::new(164.0, x).is_err());
    }
    for x in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(RelativeMotion::new(LinearMagnitudes {
            speed: x,
            ..values()
        })
        .is_err());
    }
    assert!(MotionUnits::new(f64::MAX, 2.0).is_err());
    assert!(MotionUnits::new(f64::MIN_POSITIVE, f64::MIN_POSITIVE).is_err());
    let units = MotionUnits::new(164.0, 0.4).unwrap();
    let huge = RelativeMotion::new(LinearMagnitudes {
        speed: f64::MAX,
        ..values()
    })
    .unwrap();
    assert!(units.to_canonical(huge).is_err());
    let tiny = CanonicalMotion::new(LinearMagnitudes {
        speed: f64::from_bits(1),
        ..values()
    })
    .unwrap();
    assert!(units.to_relative(tiny).is_err());
    let zero = RelativeMotion::new(LinearMagnitudes::default()).unwrap();
    assert_eq!(
        units.to_canonical(zero).unwrap().values(),
        LinearMagnitudes::default()
    );
    let valid: RelativeMotion =
        ron::from_str("(distance:3.0,speed:5.0,acceleration:10.0,braking:8.0,step_length:0.25)")
            .unwrap();
    assert_eq!(valid.values(), values());
    assert!(ron::from_str::<RelativeMotion>(
        "(distance:3.0,speed:-5.0,acceleration:10.0,braking:8.0,step_length:0.25)"
    )
    .is_err());
    assert!(ron::from_str::<RelativeMotion>(
        "(distance:3.0,speed:5.0,acceleration:10.0,braking:8.0,step_length:0.25,unknown:1.0)"
    )
    .is_err());
}

#[test]
fn all_species_use_body_length_not_workspace_radius() {
    let limits = AuditLimits::load(&root().join("species/biomechanics/generic.ron")).unwrap();
    let motion = RelativeMotion::new(values()).unwrap();
    let mut radii = Vec::new();
    for name in [
        "phidippus_regius",
        "trochosa_ruricola",
        "latrodectus_occidentalis",
    ] {
        let m = Morphology::load(&root().join(format!("species/morphology/{name}.ron"))).unwrap();
        let model = RigModel::load(&root().join(format!("species/rigs/{name}.ron"))).unwrap();
        let rig = ResearchRig::build(&m, &model, REFERENCE_L, limits).unwrap();
        let bigger = ResearchRig::build(&m, &model, 2.0 * REFERENCE_L, limits).unwrap();
        radii.push(rig.r_max);
        let make_scale = |factor| {
            Scale::new(
                factor,
                ScreenVec2::new(19.0, -23.0),
                1.0,
                ScreenRect {
                    min: ScreenVec2::new(0.0, 0.0),
                    max: ScreenVec2::new(4000.0, 4000.0),
                },
                10.0,
                rig.body_extent,
            )
            .unwrap()
        };
        let a = MotionUnits::from_rig(&rig, make_scale(0.4)).unwrap();
        let b = MotionUnits::from_rig(&bigger, make_scale(0.2)).unwrap();
        close(a.body_length_u(), REFERENCE_L);
        close(a.to_canonical(motion).unwrap().values().speed, 820.0);
        close(b.to_canonical(motion).unwrap().values().speed, 1640.0);
        compare(
            a.relative_to_pixels(motion).unwrap().values(),
            b.relative_to_pixels(motion).unwrap().values(),
        );
        println!(
            "{name}: L={} R_max={} requested_3BL_u={} requested_5BL_s_u_s={}",
            rig.body_length_u,
            rig.r_max,
            a.to_canonical(motion).unwrap().values().distance,
            a.to_canonical(motion).unwrap().values().speed
        );
    }
    assert!(radii[0] < radii[1] && radii[1] < radii[2]);
}

fn fixture() -> FreeRuntime {
    let root = root();
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).unwrap();
    let envelope = ScreenEnvelope::new(
        calculate_r_max(&species.loaded().gait.legs),
        species.envelope().extent(),
        10.0,
    )
    .unwrap();
    let world = ContinuousWorld::new(
        Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
        envelope,
    )
    .unwrap();
    FreeRuntime::new(
        world,
        &species,
        Body::new(Vec2::new(1200.0, 900.0), 0.0),
        &root.join("species/anatomy/generic.ron"),
        limits,
    )
    .unwrap()
}

fn initial() -> FrameReport {
    fixture().simulation().clone().initial_frame().unwrap()
}

// A deliberately synthetic frame sequence tests dimensional accounting only;
// it is not a mechanically executed trajectory or proof of admissibility.
fn scaled_sample(frame: &FrameReport, scale: f64) -> FrameReport {
    let mut f = frame.clone();
    f.body.pos = f.body.pos * scale;
    f.body.vel *= scale;
    for leg in &mut f.legs {
        leg.foot_world = leg.foot_world * scale;
    }
    f
}

#[test]
fn measured_cadence_is_per_leg_and_invariant_under_length_scaling() {
    let mut frame = initial();
    let mut a = MotionMeter::new(164.0, 0.1, &frame).unwrap();
    let mut b = MotionMeter::new(328.0, 0.1, &scaled_sample(&frame, 2.0)).unwrap();
    assert!(a.measurement().is_err());
    for (i, speed) in [10.0, 20.0, 10.0, 0.0].into_iter().enumerate() {
        frame.tick += 1;
        frame.body.vel = speed;
        frame.body.pos = frame.body.pos + Vec2::new(speed * 0.1, 0.0);
        frame.body.omega = 0.2;
        // Four legs complete one step, the other four remain in stance.
        for leg in &mut frame.legs[..4] {
            leg.stance = i >= 2;
            if i == 2 {
                leg.foot_world = leg.foot_world + Vec2::new(16.4, 0.0);
            }
        }
        a.observe(&frame).unwrap();
        b.observe(&scaled_sample(&frame, 2.0)).unwrap();
    }
    let x = a.measurement().unwrap();
    let y = b.measurement().unwrap();
    close(x.elapsed_s, 0.4);
    close(x.travel_bl, 4.0 / 164.0);
    close(x.mean_speed_bl_s, 10.0 / 164.0);
    close(x.peak_speed_bl_s, 20.0 / 164.0);
    close(x.peak_acceleration_bl_s2, 100.0 / 164.0);
    close(x.peak_braking_bl_s2, 100.0 / 164.0);
    close(x.peak_yaw_rad_s, 0.2);
    close(x.elapsed_s, y.elapsed_s);
    close(x.travel_bl, y.travel_bl);
    close(x.mean_speed_bl_s, y.mean_speed_bl_s);
    close(x.peak_speed_bl_s, y.peak_speed_bl_s);
    close(x.peak_acceleration_bl_s2, y.peak_acceleration_bl_s2);
    close(x.peak_braking_bl_s2, y.peak_braking_bl_s2);
    close(x.peak_yaw_rad_s, y.peak_yaw_rad_s);
    assert_eq!(x.legs.iter().map(|l| l.touchdowns).sum::<u64>(), 4);
    for (l, r) in x.legs.iter().zip(&y.legs) {
        assert_eq!(l.name, r.name);
        assert_eq!(l.touchdowns, r.touchdowns);
        close(l.cadence_hz, r.cadence_hz);
        close(l.stance_fraction, r.stance_fraction);
        if l.touchdowns == 1 {
            close(l.cadence_hz, 2.5);
            close(l.stance_fraction, 0.5);
            close(l.mean_stride_bl.unwrap(), 0.1);
            close(l.mean_stride_bl.unwrap(), r.mean_stride_bl.unwrap());
        } else {
            assert_eq!(l.touchdowns, 0);
            close(l.cadence_hz, 0.0);
            close(l.stance_fraction, 1.0);
            assert!(l.mean_stride_bl.is_none() && r.mean_stride_bl.is_none());
        }
    }
}

#[test]
fn observer_rejects_nonsequential_or_malformed_frames_transactionally() {
    let frame = initial();
    let mut meter = MotionMeter::new(164.0, 1.0 / 60.0, &frame).unwrap();
    let before = meter.clone();
    assert!(meter.observe(&frame).is_err());
    assert_eq!(meter, before);
    let mut bad = frame.clone();
    bad.tick += 1;
    bad.legs[7].name = bad.legs[0].name.clone();
    assert!(meter.observe(&bad).is_err());
    assert_eq!(meter, before);
    bad = frame.clone();
    bad.tick += 1;
    bad.legs[0].foot_world = bad.legs[0].foot_world + Vec2::new(1.0, 0.0);
    assert!(meter.observe(&bad).is_err());
    assert_eq!(meter, before);
    bad = frame.clone();
    bad.tick += 1;
    bad.body.vel = f64::NAN;
    assert!(meter.observe(&bad).is_err());
    assert_eq!(meter, before);
    bad = frame;
    bad.tick += 1;
    meter.observe(&bad).unwrap();
    assert_eq!(meter.measurement().unwrap().ticks, 1);
}

#[test]
fn actual_certified_walk_and_stop_produce_body_relative_measurements() {
    let mut runtime = fixture();
    let start = runtime.simulation().clone().initial_frame().unwrap();
    let mut meter = MotionMeter::new(REFERENCE_L, 1.0 / 60.0, &start).unwrap();
    runtime
        .issue(FreeCommand::GoTo {
            target: Vec2::new(1700.0, 900.0),
            tolerance: 6.0,
        })
        .unwrap();
    for _ in 0..180 {
        let tick = runtime.tick().unwrap();
        assert!(!runtime.latched());
        meter.observe(&tick.frame).unwrap();
    }
    runtime.issue(FreeCommand::Hold).unwrap();
    for _ in 0..300 {
        let tick = runtime.tick().unwrap();
        assert!(!runtime.latched());
        meter.observe(&tick.frame).unwrap();
        if runtime.settled() {
            break;
        }
    }
    assert!(runtime.settled());
    assert!(runtime.audit().passed());
    let m = meter.measurement().unwrap();
    close(m.peak_speed_bl_s, 45.0 / REFERENCE_L);
    close(m.peak_acceleration_bl_s2, 180.0 / REFERENCE_L);
    close(m.peak_braking_bl_s2, 180.0 / REFERENCE_L);
    assert!(m.travel_bl > 0.5);
    assert!(m
        .legs
        .iter()
        .all(|l| l.touchdowns > 0 && l.mean_stride_bl.is_some_and(|x| x > 0.0)));
    close(
        m.travel_bl,
        runtime.simulation().body.pos.dist(start.body.pos) / REFERENCE_L,
    );
    println!("generic reference walk: {m:?}");
}
