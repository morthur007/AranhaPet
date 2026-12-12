use spider_bridge::envelope::{BodyPart, Envelope, PartKind};
use spider_bridge::invariants::check_leg_body_clearance;
use spider_bridge::{
    canonical_reach, CanonVec2, CanonicalSpecies, Scale, ScaleError, ScreenRect, ScreenVec2, Size,
};
use spider_core::{Body, BodyLimits, Simulation, Vec2};
use spider_world::motor::{MotorController, MotorIntent};
use spider_world::{calculate_r_max, load_species, Rect, World, WorldConfig};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn species() -> CanonicalSpecies {
    CanonicalSpecies::load(&root().join("species/generic.ron")).expect("canonical generic")
}
fn sim(sp: &CanonicalSpecies) -> Simulation {
    let s = sp.loaded();
    Simulation::new(
        Body::new(Vec2::new(1200.0, 900.0), 0.0),
        BodyLimits {
            max_accel: s.nav.max_accel,
            max_decel: s.nav.max_decel,
            max_omega: s.nav.max_omega,
        },
        s.gait.clone(),
        1.0 / 60.0,
    )
    .expect("sim")
}
fn screen(factor: f64) -> ScreenRect {
    ScreenRect {
        min: ScreenVec2::new(0.0, 0.0),
        max: ScreenVec2::new(2400.0 * factor, 1800.0 * factor),
    }
}
fn close(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0),
        "{a} != {b}"
    );
}
#[test]
fn canonical_radius_margin_and_legacy_variants() {
    let s = species();
    close(calculate_r_max(&s.loaded().gait.legs), canonical_reach());
    let w = World::build(
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).expect("rect"),
            windows: vec![],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        canonical_reach().max(s.envelope().extent()),
    )
    .expect("world");
    assert_eq!(w.screen_margin.to_bits(), 280.0_f64.to_bits());
    assert!(CanonicalSpecies::load(&root().join("species/generic_swapped.ron")).is_ok());
    for name in ["generic_wide10.ron", "generic_wide20.ron"] {
        let p = root().join("species").join(name);
        assert!(load_species(&p).is_ok());
        assert!(CanonicalSpecies::load(&p)
            .expect_err("noncanonical wide")
            .contains("noncanonical"));
    }
}
#[test]
fn affine_roundtrips_and_vectors() {
    for k in [0.05, 0.1, 0.2, 0.25, 0.37, 0.5, 1.0, 1.7, 2.0, 3.1] {
        let scale =
            Scale::new(k, ScreenVec2::new(17.0, -11.0), 1.0, screen(k), 10.0, 0.0).expect("scale");
        let p = CanonVec2::new(1234.125, 789.25);
        let a = scale
            .to_canon(scale.to_screen(p).expect("screen point"))
            .expect("canon point")
            .into_core();
        close(a.x, 1234.125);
        close(a.y, 789.25);
        let a = scale
            .vector_to_screen(CanonVec2::new(5.0, -3.0))
            .expect("screen delta")
            .xy();
        close(a.0, 5.0 * k);
        close(a.1, -3.0 * k);
        let a = scale
            .vector_to_canon(ScreenVec2::new(a.0, a.1))
            .expect("canon delta")
            .into_core();
        close(a.x, 5.0);
        close(a.y, -3.0);
        close(
            scale
                .linear_to_canon(scale.linear_to_screen(180.0).expect("a"))
                .expect("a"),
            180.0,
        );
    }
    let s = Scale::new(1.0, ScreenVec2::new(0.0, 0.0), 1.0, screen(1.0), 10.0, 0.0).expect("scale");
    assert_eq!(
        s.to_canon(ScreenVec2::new(4.0, 2.0))
            .expect("point")
            .into_core(),
        Vec2::new(4.0, 2.0)
    );
}
#[test]
fn rejects_bad_scales_and_growth_while_busy() {
    for k in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            Scale::new(k, ScreenVec2::new(0.0, 0.0), 1.0, screen(1.0), 10.0, 0.0),
            Err(ScaleError::InvalidScale)
        );
    }
    assert_eq!(
        Scale::new(3.1, ScreenVec2::new(0.0, 0.0), 1.0, screen(1.0), 10.0, 0.0),
        Err(ScaleError::ScreenTooSmall)
    );
    assert!(Scale::new(
        1e-300,
        ScreenVec2::new(0.0, 0.0),
        1.0,
        screen(1.0),
        10.0,
        0.0
    )
    .is_err());
    assert!(Scale::new(
        1e300,
        ScreenVec2::new(0.0, 0.0),
        1.0,
        screen(1.0),
        10.0,
        0.0
    )
    .is_err());
    assert!(Scale::new(1.0, ScreenVec2::new(0.0, 0.0), 2.0, screen(1.0), 10.0, 0.0).is_err());
    let s = species();
    let mut sim = sim(&s);
    let mut motor =
        MotorController::new(s.loaded().nav.motor.clone().expect("motor"), &sim).expect("motor");
    let scale =
        Scale::from_size(s.size(), screen(1.0), 10.0, s.envelope().extent()).expect("scale");
    let before = sim.trajectory_hash();
    let next = scale
        .rescale(0.5, &sim, &motor, screen(1.0), 10.0, s.envelope().extent())
        .expect("rescale");
    let p = CanonVec2::from_core(sim.body.pos);
    assert_eq!(next.to_screen(p), scale.to_screen(p));
    assert_eq!(before, sim.trajectory_hash());
    motor
        .step(
            &mut sim,
            MotorIntent::Walk {
                v: 45.0,
                omega: 0.0,
            },
        )
        .expect("walk");
    assert_eq!(
        scale.rescale(0.5, &sim, &motor, screen(1.0), 10.0, s.envelope().extent()),
        Err(ScaleError::Busy)
    );
}
#[test]
fn explicit_envelope_and_negative_cases() {
    let s = species();
    let envelope: Envelope = ron::from_str(include_str!(
        "../../../species/envelopes/generic_example.ron"
    ))
    .expect("envelope");
    envelope
        .validate(&s.loaded().gait.legs)
        .expect("valid geometry");
    let e = CanonicalSpecies::with_envelope(s.loaded().clone(), Size::default(), envelope.clone())
        .expect("valid initial envelope");
    assert!(e.envelope().extent() > s.envelope().extent());
    let mut bad = envelope.clone();
    bad.com_offset = (1000.0, 0.0);
    assert!(bad
        .validate(&s.loaded().gait.legs)
        .expect_err("bad COM")
        .contains("COM"));
    let mut bad = envelope;
    bad.parts.push(BodyPart {
        kind: PartKind::Abdomen,
        polygon: vec![
            (-200.0, -200.0),
            (200.0, -200.0),
            (200.0, 200.0),
            (-200.0, 200.0),
        ],
        hosts_hips: false,
        collides_with_legs: true,
    });
    let frame = sim(&s).initial_frame().expect("frame");
    assert!(check_leg_body_clearance(&bad, &frame)
        .expect_err("wide abdomen")
        .contains("check_leg_body_clearance"));
}

#[test]
fn small_window_is_geometry_not_species_filter() {
    let s = species();
    let mut f = spider_world::load_scenario(&root().join("scenarios/world/rail_straight.ron"))
        .expect("fixture");
    f.world.windows[0].rect.min.x = 1000.0;
    f.world.windows[0].rect.max.x = 1020.0;
    f.world.windows[0].rect.min.y = 700.0;
    f.world.windows[0].rect.max.y = 720.0;
    f.start.x = 1010.0;
    f.start.y = 700.0;
    f.command.kind = "Follow".into();
    f.command.s = 0.0;
    f.command.dir = 1;
    f.ticks = 1800;
    f.expects_translation = false;
    f.allow_blocked = true;
    let world = World::build(
        WorldConfig::try_from(f.world.clone()).expect("config"),
        canonical_reach(),
    )
    .expect("world");
    assert!(
        world
            .rail("window:main")
            .expect("positive tiny window has rail")
            .total_length
            < canonical_reach()
    );
    let run = s.run_scenario(&f).expect("tiny window run");
    assert!(
        run.metrics.violations.is_empty(),
        "{:?}",
        run.metrics.violations
    );
}

#[test]
fn source_loader_accepts_size_and_exclusive_envelope() {
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir =
        Cleanup(std::env::temp_dir().join(format!("aranha-stage31-source-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).expect("tmpdir");
    let source = std::fs::read_to_string(root().join("species/generic.ron")).expect("source");
    let raw = include_str!("../../../species/envelopes/generic_example.ron");
    let envelope = raw
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let old = "    body_contour: (half_length: 110.0, half_width: 50.0),";
    assert!(source.contains(old));
    let explicit = source.replace(
        old,
        &format!("    size: (reach_px: 108.0, time_scale: 1.0),\n    envelope: {envelope},"),
    );
    let path = dir.0.join("test.ron");
    std::fs::write(&path, &explicit).expect("write");
    let loaded = CanonicalSpecies::load(&path).expect("explicit source");
    assert_eq!(loaded.size().reach_px.to_bits(), 108.0_f64.to_bits());
    assert_eq!(loaded.envelope().parts.len(), 3);
    let both = explicit.replace("    size:", &format!("{old}\n    size:"));
    std::fs::write(&path, both).expect("write");
    assert!(CanonicalSpecies::load(&path)
        .expect_err("both representations")
        .contains("exactly one"));
    std::fs::write(
        &path,
        explicit.replace("time_scale: 1.0", "time_scale: 2.0"),
    )
    .expect("write");
    assert!(CanonicalSpecies::load(&path)
        .expect_err("time scale")
        .contains("time_scale"));
}

#[test]
fn window_motion_distinguishes_deltas_from_rectangle_points() {
    use spider_bridge::ScreenWorldInput;
    use spider_runtime::WorldInput;

    let scale = Scale::new(
        0.5,
        ScreenVec2::new(17.0, -11.0),
        1.0,
        screen(0.5),
        10.0,
        0.0,
    )
    .expect("scale");
    let id = "main".to_string();
    let moved = scale.world_input_to_canon(ScreenWorldInput::Move {
        id: id.clone(),
        delta: ScreenVec2::new(2.5, -1.5),
    });
    assert_eq!(
        moved,
        Ok(WorldInput::Move {
            id: id.clone(),
            delta: Vec2::new(5.0, -3.0)
        })
    );
    let resized = scale.world_input_to_canon(ScreenWorldInput::Resize {
        id: id.clone(),
        rect: ScreenRect {
            min: ScreenVec2::new(67.0, 39.0),
            max: ScreenVec2::new(117.0, 89.0),
        },
    });
    assert_eq!(
        resized,
        Ok(WorldInput::Resize {
            id,
            rect: Rect::new(Vec2::new(100.0, 100.0), Vec2::new(200.0, 200.0)).unwrap()
        })
    );
}

#[test]
fn canonical_loading_rejects_acceleration_above_run_envelope() {
    let generic = species();
    let mut loaded = generic.loaded().clone();
    loaded.nav.max_accel = 181.0;
    let error = CanonicalSpecies::new(loaded, generic.size()).unwrap_err();
    assert!(error.contains("accel_safe"), "{error}");
}
