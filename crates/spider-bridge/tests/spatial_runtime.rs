use spider_bridge::{
    spatial_audit::AuditLimits, spatial_runtime::SpatialRuntime, CanonicalSpecies,
};
use spider_core::{Body, BodyLimits, Simulation, Vec2};
use spider_runtime::{
    transaction::{legacy_tick, TickContext, TickDisposition, TransactionPolicy},
    Runtime, Source, WorldInput,
};
use spider_world::{
    load_scenario, NavCommand, NavConfig, NavigationGraph, Navigator, World, WorldConfig,
};
use std::path::PathBuf;

#[derive(Clone)]
struct Fixture {
    sim: Simulation,
    nav: Navigator,
    world: World,
    graph: NavigationGraph,
    config: NavConfig,
    runtime: Runtime,
}

impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
        let loaded = species.loaded();
        let s = load_scenario(&root.join("scenarios/world/rail_straight.ron")).expect("scenario");
        let config = loaded.nav.clone();
        let world = World::build(
            WorldConfig::try_from(s.world).expect("world config"),
            spider_bridge::canonical_reach().max(species.envelope().extent()),
        )
        .expect("world");
        let graph = NavigationGraph::build(&world);
        let sim = Simulation::new(
            Body::new(s.start.into(), s.heading),
            BodyLimits {
                max_accel: config.max_accel,
                max_decel: config.max_decel,
                max_omega: config.max_omega,
            },
            loaded.gait.clone(),
            1.0 / 60.0,
        )
        .expect("sim");
        let mut runtime = Runtime::new(&config, &sim).expect("runtime");
        let mut nav = Navigator::default();
        runtime
            .issue(
                &mut nav,
                &world,
                &graph,
                &sim,
                NavCommand::Goal {
                    rail: s.command.rail,
                    s: s.command.s,
                },
                &config,
            )
            .expect("goal");
        Self {
            sim,
            nav,
            world,
            graph,
            config,
            runtime,
        }
    }

    fn split<'a>(&'a mut self, changes: &'a [WorldInput]) -> (&'a mut Runtime, TickContext<'a>) {
        (
            &mut self.runtime,
            TickContext {
                sim: &mut self.sim,
                nav: &mut self.nav,
                world: &mut self.world,
                graph: &mut self.graph,
                config: &self.config,
                changes,
            },
        )
    }

    fn same(&self, other: &Self) {
        assert_eq!(self.sim, other.sim);
        assert_eq!(self.runtime, other.runtime);
        assert_eq!(self.nav, other.nav);
        assert_eq!(self.world, other.world);
        assert_eq!(self.graph, other.graph);
    }
}

#[test]
fn full_world_batch_rolls_back_and_retries_once() {
    let mut f = Fixture::new();
    let before = f.clone();
    let changes = [WorldInput::Move {
        id: "main".into(),
        delta: Vec2::new(1.0, 0.0),
    }];
    let mut state = 0_u64;
    let mut policy = TransactionPolicy::default();
    let (r, ctx) = f.split(&changes);
    assert!(policy
        .tick(r, ctx, &mut state, |v, _, _, _| {
            *v += 1;
            Err("injected double rejection".into())
        })
        .is_err());
    f.same(&before);
    assert_eq!(state, 0);
    assert_eq!(policy.rejected, 1);
    assert!(!policy.latched());
    let mut expected = before;
    let (r, ctx) = expected.split(&changes);
    let e = legacy_tick(r, ctx).expect("legacy batch");
    let (r, ctx) = f.split(&changes);
    let (a, disposition) = policy
        .tick(r, ctx, &mut state, |v, _, _, _| {
            *v += 1;
            Ok(())
        })
        .expect("retry");
    assert_eq!(disposition, TickDisposition::Requested);
    assert_eq!(a.frame, e.frame);
    assert_eq!(a.world_update.delta, e.world_update.delta);
    assert_eq!(state, 1);
    f.same(&expected);
}

#[test]
fn injected_rejection_brakes_latches_and_resumes_from_actual_position() {
    let mut f = Fixture::new();
    for _ in 0..30 {
        let (r, ctx) = f.split(&[]);
        legacy_tick(r, ctx).expect("accelerate");
    }
    let speed = f.sim.body.vel.abs();
    assert!(speed > 1.0);
    let mut expected = f.clone();
    expected.runtime.request_source(Source::Hold).expect("hold");
    let (r, ctx) = expected.split(&[]);
    let brake = legacy_tick(r, ctx).expect("reference brake");
    let mut policy = TransactionPolicy::default();
    let mut committed = 0_u64;
    let (r, ctx) = f.split(&[]);
    let (actual, disposition) = policy
        .tick(r, ctx, &mut committed, |count, frame, _, _| {
            *count += 1;
            if frame.frame.body.vel.abs() >= speed - 1e-8 {
                Err("injected moving rejection".into())
            } else {
                Ok(())
            }
        })
        .expect("brake");
    assert!(matches!(disposition, TickDisposition::Brake { .. }));
    assert_eq!(actual.frame, brake.frame);
    f.same(&expected);
    assert_eq!(committed, 1);
    assert!(policy.latched());
    let (r, ctx) = f.split(&[]);
    assert!(policy.resume(r, ctx).is_err());
    for _ in 0..600 {
        if f.runtime.body_status(&f.sim).stopped {
            break;
        }
        let (r, ctx) = f.split(&[]);
        let (_, d) = policy
            .tick(r, ctx, &mut committed, |count, _, _, _| {
                *count += 1;
                Ok(())
            })
            .expect("hold");
        assert_eq!(d, TickDisposition::Held);
    }
    assert!(
        f.runtime.body_status(&f.sim).stopped,
        "hold failed to settle"
    );
    let (r, ctx) = f.split(&[]);
    policy.resume(r, ctx).expect("explicit resume");
    assert!(!policy.latched());
    let mut moved = false;
    for _ in 0..120 {
        let (r, ctx) = f.split(&[]);
        let (frame, d) = policy
            .tick(r, ctx, &mut committed, |count, _, _, _| {
                *count += 1;
                Ok(())
            })
            .expect("resume tick");
        assert_eq!(d, TickDisposition::Requested);
        moved |= frame.frame.body.vel.abs() > 1.0;
    }
    assert!(moved, "route did not resume");
}

#[test]
fn compact_adapter_is_identical_to_runtime_with_real_transport() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits");
    let mut guard =
        SpatialRuntime::new(&species, &root.join("species/anatomy/generic.ron"), limits)
            .expect("guard");
    let mut f = Fixture::new();
    let mut expected = f.clone();
    for _ in 0..60 {
        let changes = [WorldInput::Move {
            id: "main".into(),
            delta: Vec2::new(1.0, 0.0),
        }];
        let (r, ctx) = expected.split(&changes);
        let e = legacy_tick(r, ctx).expect("legacy");
        let (r, ctx) = f.split(&changes);
        let (a, d) = guard.tick(r, ctx).expect("guard");
        assert_eq!(d, TickDisposition::Requested);
        assert_eq!(a.frame, e.frame);
        assert_eq!(a.world_update.delta, e.world_update.delta);
        f.same(&expected);
    }
    assert_eq!(guard.policy().accepted, 60);
    assert!(guard.transport_ticks() > 0);
    assert!(guard.audit().passed());
    assert_eq!(guard.last_pose().expect("pose").tick, f.sim.tick);
}

#[test]
fn actual_spatial_rate_gate_rejects_motion_and_commits_stationary_hold() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
    let mut limits =
        AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits");
    // Artificial fault envelope, not a proposed production parameter.
    limits.max_segment_rate_deg_s = 0.01;
    let mut guard =
        SpatialRuntime::new(&species, &root.join("species/anatomy/generic.ron"), limits)
            .expect("guard");
    let mut f = Fixture::new();
    let mut expected = f.clone();
    expected.runtime.request_source(Source::Hold).expect("hold");
    let (r, ctx) = expected.split(&[]);
    let e = legacy_tick(r, ctx).expect("brake reference");
    let (r, ctx) = f.split(&[]);
    let (a, disposition) = guard.tick(r, ctx).expect("actual spatial fallback");
    assert!(matches!(disposition, TickDisposition::Brake { .. }));
    assert_eq!(a.frame, e.frame);
    f.same(&expected);
    assert!(guard.policy().latched());
    assert_eq!(guard.policy().brakes, 1);
    assert!(guard.audit().passed());
}
