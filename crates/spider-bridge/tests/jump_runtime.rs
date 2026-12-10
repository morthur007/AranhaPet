use spider_bridge::{
    canonical_reach,
    dynamic_jump::SpringContext,
    jump_runtime::{JumpRuntime, Tick},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::jump::{JumpPhase, SUBSTEPS_PER_TICK},
    Body, Vec2,
};
use spider_runtime::WorldInput;
use spider_world::{NavCommand, Rect, Window, World, WorldConfig};
use std::path::Path;

fn fixture(pos: Vec2, heading: f64) -> (CanonicalSpecies, AuditLimits, JumpRuntime) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits");
    let world = World::build(
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(4000.0, 3400.0)).expect("screen"),
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(3000.0, 2700.0))
                    .expect("window"),
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        canonical_reach(),
    )
    .expect("world");
    let runtime = JumpRuntime::new(
        &species,
        &root.join("species/anatomy/generic.ron"),
        limits,
        world,
        Body::new(pos, heading),
    )
    .expect("runtime");
    (species, limits, runtime)
}

#[test]
fn exact_physical_samples_clock_contacts_and_ground_reentry() {
    let (species, limits, mut host) = fixture(Vec2::new(1100.0, 700.0), 0.0);
    assert!(matches!(
        host.tick(&[]).expect("initial hold"),
        Tick::Ground { .. }
    ));
    let start = host.ground_state().expect("ground").clone();
    let pose = host.pose().expect("spatial initial").clone();
    let (cfg, evidence) = SpringContext {
        sim: &start,
        pose: &pose,
        world: host.world(),
        rail_id: "window:main",
        envelope: species.envelope(),
        limits,
    }
    .search(50.0, 10.0)
    .expect("offline reference");
    let reference = SpringContext {
        sim: &start,
        pose: &pose,
        world: host.world(),
        rail_id: "window:main",
        envelope: species.envelope(),
        limits,
    }
    .plan(cfg)
    .expect("reference plan");
    assert_eq!(
        host.begin_jump("window:main", 50.0, 10.0).expect("begin"),
        (cfg, evidence.evidence)
    );
    assert_eq!(host.clock(), start.tick);
    assert!(host.ground_state().is_none());
    assert!(host.issue(NavCommand::Stop).is_err());
    assert!(host.begin_jump("window:main", 20.0, 10.0).is_err());
    let mut cursor = 0;
    let mut zero_stance = false;
    while host.jumping() {
        let Tick::Jump(tick) = host.tick(&[]).expect("jump tick") else {
            panic!("walking in jump")
        };
        assert_eq!(tick.samples.len(), SUBSTEPS_PER_TICK as usize);
        let next = cursor + tick.samples.len();
        assert_eq!(
            tick.samples.as_slice(),
            &reference.plan.samples[cursor + 1..=next]
        );
        assert_eq!(
            tick.tick,
            start.tick + (next / SUBSTEPS_PER_TICK as usize) as u64
        );
        assert_eq!(host.clock(), tick.tick);
        zero_stance |= tick
            .samples
            .iter()
            .any(|s| s.phase == JumpPhase::Flight && s.pose.legs.iter().all(|l| !l.stance));
        cursor = next;
        assert_eq!(tick.landed, !host.jumping());
    }
    assert!(zero_stance);
    assert_eq!(cursor + 1, reference.plan.samples.len());
    let landed = host.ground_state().expect("landed");
    assert!(landed.turn_entry().settled);
    assert!((landed.body.pos.x - start.body.pos.x - evidence.evidence.range).abs() < 1e-7);
    assert_ne!(landed.trajectory_hash(), start.trajectory_hash());
    for (a, b) in landed.legs.iter().zip(&start.legs) {
        assert_eq!(a.transition_count, b.transition_count + 2);
        assert!(a
            .last_transition_tick
            .is_some_and(|t| t <= landed.tick && t > start.tick));
    }
    let mut expected = start.clone();
    expected
        .commit_preflighted_jump(&reference.plan)
        .expect("independent commit");
    assert_eq!(landed, &expected);
    let mut bad_plan = reference.plan.clone();
    let _ = bad_plan.samples.pop();
    let mut rejected = start.clone();
    assert!(rejected.commit_preflighted_jump(&bad_plan).is_err());
    assert_eq!(rejected, start);
    assert_eq!(host.transport_ticks(), 0);
    let landing_tick = host.clock();
    assert_eq!(host.pose().expect("landed spatial").tick, landing_tick);
    let Tick::Ground { frame, .. } = host.tick(&[]).expect("first ground hold") else {
        panic!("not grounded")
    };
    assert_eq!(frame.frame.tick, landing_tick + 1);
    assert!(frame.frame.violations.is_empty());
    assert!(!frame.world_update.carried);
    assert_eq!(
        host.stats().ground_ticks + host.stats().jump_ticks,
        host.clock()
    );
    assert_eq!(host.ground_audit().frames, host.stats().ground_ticks);
    // A fresh command after touchdown starts from the actual new position.
    host.issue(NavCommand::Goal {
        rail: "window:main".into(),
        s: 500.0,
    })
    .expect("new route");
    let x = host.ground_state().expect("ground").body.pos.x;
    for _ in 0..60 {
        assert!(matches!(
            host.tick(&[]).expect("walk after jump"),
            Tick::Ground { .. }
        ));
    }
    assert!(host.ground_state().expect("ground").body.pos.x > x);
    assert!(host.ground_audit().passed());
}

#[test]
fn deferred_move_does_not_retroactively_carry_the_spider() {
    let (_, _, mut host) = fixture(Vec2::new(1100.0, 700.0), 0.0);
    // Attach by the real navigator, then stop before the first motor tick.
    host.issue(NavCommand::Goal {
        rail: "window:main".into(),
        s: 500.0,
    })
    .expect("attach");
    host.issue(NavCommand::Stop).expect("stop");
    host.tick(&[]).expect("hold");
    host.begin_jump("window:main", 20.0, 10.0).expect("begin");
    let snapshot = host.world().clone();
    let move_window = WorldInput::Move {
        id: "main".into(),
        delta: Vec2::new(3.0, 0.0),
    };
    let Tick::Jump(first) = host
        .tick(std::slice::from_ref(&move_window))
        .expect("queue")
    else {
        panic!("not jump")
    };
    assert_eq!(first.deferred, 1);
    assert_eq!(host.world(), &snapshot);
    assert_eq!(host.pending_inputs(), std::slice::from_ref(&move_window));
    assert!(host.take_deferred_inputs().is_err());
    let mut released = false;
    while host.jumping() {
        let Tick::Jump(tick) = host.tick(&[]).expect("advance") else {
            panic!("not jump")
        };
        released |= tick.released_support;
        assert_eq!(host.world(), &snapshot);
    }
    assert!(released, "test did not exercise attached support release");
    let landed = host.ground_state().expect("landed").body.pos;
    assert!(host.issue(NavCommand::Stop).is_err());
    let Tick::Ground { frame, .. } = host.tick(&[]).expect("apply queued input") else {
        panic!("not ground")
    };
    assert!(frame.world_update.changed);
    assert!(!frame.world_update.carried);
    assert_eq!(frame.world_update.delta, Vec2::ZERO);
    assert_eq!(host.ground_state().expect("ground").body.pos, landed);
    assert!(host.pending_inputs().is_empty());
    assert_ne!(host.world(), &snapshot);
    assert_eq!(host.stats().deferred_inputs, 1);
}

#[test]
fn failed_preflight_preserves_every_public_clock_and_ground_hash() {
    let (_, _, mut host) = fixture(Vec2::new(900.0, 700.0), 0.0);
    host.tick(&[]).expect("hold");
    let before = host.ground_state().expect("ground").clone();
    let pose = host.pose().expect("pose").clone();
    let stats = host.stats();
    // Rear loading would recede past the top-left vertex.
    assert!(host.begin_jump("window:main", 50.0, 10.0).is_err());
    assert_eq!(host.ground_state(), Some(&before));
    assert_eq!(host.pose(), Some(&pose));
    assert_eq!(host.stats(), stats);
    assert_eq!(host.clock(), before.tick);
}

#[test]
fn rejected_deferred_batch_is_not_lost_or_counted_as_a_tick() {
    let (_, _, mut host) = fixture(Vec2::new(1100.0, 700.0), 0.0);
    host.begin_jump("window:main", 20.0, 10.0).expect("begin");
    let change = WorldInput::Close {
        id: "missing-window".into(),
    };
    host.tick(std::slice::from_ref(&change)).expect("queue");
    while host.jumping() {
        host.tick(&[]).expect("jump");
    }
    let before = host.ground_state().expect("ground").clone();
    let stats = host.stats();
    assert!(host.tick(&[]).is_err());
    assert_eq!(host.ground_state(), Some(&before));
    assert_eq!(host.stats(), stats);
    assert_eq!(host.pending_inputs(), std::slice::from_ref(&change));
    assert_eq!(
        host.take_deferred_inputs().expect("recover batch"),
        vec![change]
    );
    assert!(matches!(
        host.tick(&[]).expect("continue"),
        Tick::Ground { .. }
    ));
}

#[test]
fn second_jump_advances_the_same_clock_without_resetting_ground_history() {
    let (_, _, mut host) = fixture(Vec2::new(1100.0, 700.0), 0.0);
    host.tick(&[]).expect("initial hold");
    let original = host.ground_state().expect("ground").body.pos;
    let mut range = 0.0;
    for _ in 0..2 {
        let before = host.clock();
        let (_, evidence) = host.begin_jump("window:main", 20.0, 10.0).expect("jump");
        range += evidence.range;
        while host.jumping() {
            host.tick(&[]).expect("advance");
        }
        assert_eq!(
            host.clock(),
            before + u64::from(evidence.end / SUBSTEPS_PER_TICK)
        );
        assert!(matches!(
            host.tick(&[]).expect("ground handoff"),
            Tick::Ground { .. }
        ));
    }
    let end = host.ground_state().expect("ground");
    assert!((end.body.pos.x - original.x - range).abs() < 1e-7);
    assert!(end.legs.iter().all(|l| l.transition_count == 4));
    assert_eq!(host.stats().jumps, 2);
    assert_eq!(host.ground_audit().frames, 3);
    assert_eq!(
        host.stats().ground_ticks + host.stats().jump_ticks,
        host.clock()
    );
}
