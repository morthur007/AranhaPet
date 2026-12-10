//! H1.5: offline compatibility only; active continuous jumps belong to H5.
use spider_bridge::{
    compact::constraints,
    dynamic_jump::spring_candidates,
    free_runtime::FreeRuntime,
    invariants::check_envelope_frame,
    jump_world::{check_continuous_world, preview_landing},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::jump::{dynamics::plan_spring_jump, plan_jump},
    Body, Vec2,
};
use spider_world::{
    calculate_r_max,
    continuous::{ContinuousWorld, ScreenEnvelope},
    Rect,
};
use std::path::Path;

fn fixture(pos: Vec2, heading: f64) -> (FreeRuntime, CanonicalSpecies, AuditLimits) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).unwrap();
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).unwrap();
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
    let r = FreeRuntime::new(
        world,
        &species,
        Body::new(pos, heading),
        &root.join("species/anatomy/generic.ron"),
        limits,
    )
    .unwrap();
    (r, species, limits)
}

#[test]
fn j1_plan_works_off_rails_in_multiple_headings_without_advancing_clock() {
    for heading in [
        0.0,
        std::f64::consts::FRAC_PI_4,
        -std::f64::consts::FRAC_PI_2,
    ] {
        let (r, species, limits) = fixture(Vec2::new(1200.0, 900.0), heading);
        let before = r.simulation().clone();
        let plan = plan_jump(
            r.pose(),
            70.0,
            constraints(limits),
            limits.min_gap,
            r.simulation().gait.max_foot_speed,
        )
        .unwrap();
        check_continuous_world(&plan, r.world()).unwrap();
        let frame = preview_landing(r.simulation(), &plan).unwrap();
        check_envelope_frame(species.envelope(), &frame).unwrap();
        assert_eq!(frame.tick, before.tick);
        assert_eq!(r.simulation(), &before);
        assert!(
            frame
                .body
                .pos
                .dist(before.body.pos + Vec2::from_angle(heading) * 70.0)
                < 1e-7
        );
    }
}

#[test]
fn j1_outward_landing_rejected_without_mutation() {
    let (r, _, limits) = fixture(Vec2::new(2100.0, 900.0), 0.0);
    let before = r.simulation().clone();
    let plan = plan_jump(
        r.pose(),
        70.0,
        constraints(limits),
        limits.min_gap,
        r.simulation().gait.max_foot_speed,
    )
    .unwrap();
    assert!(check_continuous_world(&plan, r.world()).is_err());
    assert_eq!(r.simulation(), &before);
}

#[test]
fn j2_spring_preflight_preserves_loading_and_landing_checks() {
    let (r, species, limits) = fixture(Vec2::new(1200.0, 900.0), 0.0);
    let before = r.simulation().clone();
    // The original J2b calibration grid: no enlarged range, changed spring
    // coefficients, or weakened limits. Pick the first feasible old candidate.
    let (cfg, jump) = spring_candidates()
        .into_iter()
        .find_map(|cfg| {
            let j = plan_spring_jump(
                r.pose(),
                cfg,
                constraints(limits),
                limits.min_gap,
                r.simulation().gait.max_foot_speed,
            )
            .ok()?;
            check_continuous_world(&j.plan, r.world()).ok()?;
            check_envelope_frame(
                species.envelope(),
                &preview_landing(r.simulation(), &j.plan).ok()?,
            )
            .ok()?;
            Some((cfg, j))
        })
        .expect("one old spring candidate should fit continuous ground");
    println!("J2 offline range_u={} cfg={cfg:?}", jump.evidence.range);
    assert_eq!(r.simulation(), &before);
    let (edge, _, edge_limits) = fixture(Vec2::new(280.01, 900.0), 0.0);
    let edge_before = edge.simulation().clone();
    let edge_jump = plan_spring_jump(
        edge.pose(),
        cfg,
        constraints(edge_limits),
        edge_limits.min_gap,
        edge.simulation().gait.max_foot_speed,
    )
    .unwrap();
    // Rear preload crosses the safe boundary even if landing is in bounds.
    assert!(check_continuous_world(&edge_jump.plan, edge.world()).is_err());
    assert_eq!(edge.simulation(), &edge_before);
}
