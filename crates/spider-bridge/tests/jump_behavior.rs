use spider_brain::{Action, Kind, Point, Stimulus, Temperament};
use spider_bridge::{
    brain_host::{
        jump_behavior::{BehaviorTick, JumpBrainHost, JumpCause},
        BrainHost,
    },
    eco_host::{habitat_from_world, jumping::JumpEcoSession},
    spatial_audit::AuditLimits,
    CanonVec2, CanonicalSpecies, Scale, ScreenRect, ScreenVec2,
};
use spider_core::{biomechanics::jump::JumpPhase, Vec2};
use spider_eco::{Eco, EcoConfig, EcoEvent, PreyKind};
use spider_runtime::WorldInput;
use spider_world::{Rect, Window, WorldConfig};
use std::path::Path;

fn fixture(x: f64) -> (BrainHost, Scale) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = CanonicalSpecies::load(&root.join("species/generic.ron")).expect("species");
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
    .expect("scale");
    let mut host = BrainHost::new(
        species,
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).expect("screen"),
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1900.0, 1100.0))
                    .expect("window"),
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        CanonVec2::new(x, 700.0),
        0.0,
        Temperament::load(include_str!("../../../species/temperament/generic.ron"))
            .expect("temperament"),
        17,
    )
    .expect("host")
    .with_spatial(
        &root.join("species/anatomy/generic.ron"),
        AuditLimits::load(&root.join("species/biomechanics/generic.ron")).expect("limits"),
    )
    .expect("spatial");
    host.brain_mut().drives.hunger = 1.0;
    (host, scale)
}

fn fly(host: &BrainHost, distance: f64) -> Stimulus {
    Stimulus {
        id: 1,
        kind: Kind::Fly,
        pos: Point::new(host.pose().mouth.x + distance, host.pose().mouth.y),
        vel: Point::default(),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 20.0,
        landed: true,
    }
}

#[test]
fn stationary_target_bote_is_real_and_capture_waits_for_ground_tick() {
    let (ground, _) = fixture(1100.0);
    let prey = fly(&ground, 45.0);
    let mut host = JumpBrainHost::new(ground).expect("jump host");
    let mut launched = false;
    let mut flew = false;
    let mut landed = false;
    let mut ack = None;
    for tick in 0..180 {
        let old_hunger = host.brain().drives.hunger;
        let stimuli = if ack.is_some() {
            &[][..]
        } else {
            std::slice::from_ref(&prey)
        };
        let out = host
            .tick_canonical(stimuli, &[], 12, false, false, ack)
            .expect("behaviour tick");
        assert_eq!(out.tick(), tick + 1);
        assert_eq!(out.decision().tick, tick);
        assert_eq!(host.clock(), tick + 1);
        if ack.is_some() {
            assert!(host.brain().drives.hunger < old_hunger);
            assert!(launched && flew && landed);
            assert_eq!(host.stats().hunts, 1);
            return;
        }
        match &out {
            BehaviorTick::Jump(j) => {
                if let Some(launch) = j.launch {
                    assert_eq!(launch.cause, JumpCause::Hunt(prey.id));
                    assert_eq!(j.decision.action, Action::Hunt);
                    launched = true;
                }
                assert!(j.decision.capture.is_none());
                assert_eq!(j.motion.samples.len(), 16);
                flew |= j
                    .motion
                    .samples
                    .iter()
                    .any(|s| s.phase == JumpPhase::Flight);
                landed |= j.motion.landed;
            }
            BehaviorTick::Ground(g) => {
                assert!(g.min_clearance >= 8.0);
                if g.decision.capture.is_some() {
                    assert!(landed && launched);
                    ack = g.decision.capture;
                    assert_eq!(ack, Some(prey.id));
                }
            }
        }
    }
    panic!(
        "no postlanding capture: {:?}, {:?}",
        host.stats(),
        host.last_rejection()
    );
}

fn eco_fixture(distance: f64) -> (JumpEcoSession, u64) {
    let (host, scale) = fixture(1100.0);
    let habitat = habitat_from_world(host.world(), scale).expect("habitat");
    let x = (host.pose().mouth.x + distance) * 0.4;
    let span = habitat
        .spans()
        .iter()
        .find(|s| {
            let (ax, ay) = s.a.xy();
            let (bx, by) = s.b.xy();
            s.id.starts_with("window:main:")
                && (ay - 280.0).abs() < 1e-8
                && (by - 280.0).abs() < 1e-8
                && ax.min(bx) <= x
                && ax.max(bx) >= x
        })
        .expect("top span");
    let (ax, _) = span.a.xy();
    let (bx, _) = span.b.xy();
    let mut cfg =
        EcoConfig::load(include_str!("../../../species/ecology/generic.ron")).expect("eco config");
    cfg.ant_spawn_per_s = 0.0;
    cfg.fly_spawn_per_s = 0.0;
    let mut eco = Eco::new(cfg, 17).expect("eco");
    let id = eco
        .introduce_on_span(&habitat, PreyKind::Fly, &span.id, (x - ax) / (bx - ax), 1)
        .expect("fly");
    (
        JumpEcoSession::new(JumpBrainHost::new(host).expect("host"), eco, scale).expect("session"),
        id,
    )
}

#[test]
fn real_fly_can_escape_and_clocks_do_not_pause() {
    let (mut session, id) = eco_fixture(45.0);
    let mut took_off = false;
    let mut launched = false;
    for tick in 0..120 {
        let out = session.tick(&[], &[], 12, false, false).expect("eco tick");
        assert_eq!(out.brain.tick(), tick + 1);
        assert_eq!(session.ecology().tick(), tick + 1);
        assert_eq!(session.host().clock(), tick + 1);
        if let BehaviorTick::Jump(j) = &out.brain {
            launched |= j.launch.is_some();
            assert!(
                out.confirmed.is_none()
                    && out.acknowledged.is_none()
                    && out.brain.decision().capture.is_none()
            );
            took_off |= out.events.contains(&EcoEvent::TookOff(id));
            if j.motion.landed {
                assert!(
                    launched && took_off,
                    "fly takeoff must remain active during the jump"
                );
                assert_eq!(session.host().stats().landings, 1);
                assert!(session.host().ground_host().is_some());
                return;
            }
        }
    }
    panic!(
        "real ecological launch absent: {:?}, {:?}",
        session.host().stats(),
        session.host().last_rejection()
    );
}

#[test]
fn grounded_ecological_capture_has_same_physical_ack_contract() {
    let (mut session, id) = eco_fixture(5.0);
    let capture = session.tick(&[], &[], 12, false, false).expect("capture");
    assert_eq!(capture.confirmed, Some(id));
    let proof = capture.evidence.expect("pre-tick capture proof");
    assert!(proof.landed && proof.distance_px <= proof.radius_px);
    let hunger = session.host().brain().drives.hunger;
    let ack = session.tick(&[], &[], 12, false, false).expect("ack");
    assert_eq!(ack.acknowledged, Some(id));
    assert!(session.host().brain().drives.hunger < hunger);
    assert_eq!(session.host().stats().hunts, 0);
}

#[test]
fn rear_vibration_selects_forward_escape_and_deferred_world_is_applied_after_landing() {
    let (ground, _) = fixture(1100.0);
    let vibration = Stimulus {
        id: 7,
        kind: Kind::Vibration,
        pos: Point::new(1000.0, 700.0),
        vel: Point::default(),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 0.0,
        landed: false,
    };
    let mut host = JumpBrainHost::new(ground).expect("host");
    let first = host
        .tick_canonical(&[vibration], &[], 12, false, true, None)
        .expect("escape");
    let BehaviorTick::Jump(first) = first else {
        panic!(
            "expected brain-selected forward escape: {:?}",
            host.last_rejection()
        );
    };
    assert_eq!(first.launch.expect("launch").cause, JumpCause::Flee);
    assert_eq!(first.decision.action, Action::Flee);
    let old_world = host.world().clone();
    let change = WorldInput::Move {
        id: "main".into(),
        delta: Vec2::new(1.0, 0.0),
    };
    let mut pending = Some(change);
    while host.jumping() {
        let batch = pending.take().into_iter().collect::<Vec<_>>();
        let out = host
            .tick_canonical(&[], &batch, 12, false, false, None)
            .expect("jump");
        assert!(matches!(out, BehaviorTick::Jump(_)));
        assert_eq!(host.world(), &old_world);
    }
    assert_eq!(host.pending_inputs().len(), 1);
    let out = host
        .tick_canonical(&[], &[], 12, false, false, None)
        .expect("reconcile");
    let BehaviorTick::Ground(g) = out else {
        panic!("pending world must be reconciled before new jump");
    };
    assert!(g.runtime.world_update.changed);
    assert!(!g.runtime.world_update.carried);
    assert!(host.pending_inputs().is_empty());
    assert_ne!(host.world(), &old_world);
}

#[test]
fn no_jump_when_low_energy_or_no_valid_forward_goal() {
    let (mut ground, _) = fixture(1100.0);
    ground.brain_mut().drives.energy = 0.2;
    let prey = fly(&ground, 45.0);
    let mut host = JumpBrainHost::new(ground).expect("host");
    let out = host
        .tick_canonical(&[prey], &[], 12, false, false, None)
        .expect("normal ground");
    assert!(matches!(out, BehaviorTick::Ground(_)));
    assert_eq!(host.stats().attempts, 0);
}

#[test]
fn no_jump_keeps_original_b6_frames_and_brain_decisions() {
    let (mut base, _) = fixture(1100.0);
    let (mut opt, _) = fixture(1100.0);
    base.brain_mut().drives.energy = 0.1;
    opt.brain_mut().drives.energy = 0.1;
    let prey = fly(&base, 45.0);
    let mut opt = JumpBrainHost::new(opt).expect("opt-in host");
    for _ in 0..60 {
        let a = base
            .tick_canonical(std::slice::from_ref(&prey), &[], 12, false, false, None)
            .expect("B6");
        let b = opt
            .tick_canonical(std::slice::from_ref(&prey), &[], 12, false, false, None)
            .expect("opt-in");
        let BehaviorTick::Ground(b) = b else {
            panic!("unexpected jump at low energy");
        };
        assert_eq!(a.decision, b.decision);
        assert_eq!(a.runtime.frame, b.runtime.frame);
        assert_eq!(a.feedback, b.feedback);
    }
    assert_eq!(
        base.brain().save().expect("save"),
        opt.brain().save().expect("save")
    );
    assert_eq!(opt.stats().attempts, 0);
}

#[test]
fn rejected_preload_near_vertex_falls_back_to_ground_without_jump() {
    let (ground, _) = fixture(900.1);
    let prey = fly(&ground, 45.0);
    let mut host = JumpBrainHost::new(ground).expect("host");
    let out = host
        .tick_canonical(&[prey], &[], 12, false, false, None)
        .expect("fallback");
    let BehaviorTick::Ground(g) = out else {
        panic!("preload crossed the initial rail vertex");
    };
    assert_eq!(g.decision.action, Action::Hunt);
    assert!(g.min_clearance >= 8.0);
    assert_eq!(host.stats().attempts, 1);
    assert_eq!(host.stats().rejected, 1);
    assert!(host.last_rejection().is_some());
    assert_eq!(host.clock(), 1);
}

#[test]
fn jump_metabolic_cost_is_charged_once_on_admitted_launch() {
    let (ground, _) = fixture(1100.0);
    let (other, _) = fixture(1100.0);
    let prey = fly(&ground, 45.0);
    let mut base = JumpBrainHost::new(ground).expect("base");
    let mut cost = JumpBrainHost::new(other)
        .expect("host")
        .with_jump_energy_cost(1.0)
        .expect("cost");
    let stimuli = std::slice::from_ref(&prey);
    let a = base
        .tick_canonical(stimuli, &[], 12, false, false, None)
        .expect("base tick");
    let b = cost
        .tick_canonical(stimuli, &[], 12, false, false, None)
        .expect("cost tick");
    let (BehaviorTick::Jump(a), BehaviorTick::Jump(b)) = (a, b) else {
        panic!("expected admitted hunt jump");
    };
    assert_eq!(a.launch, b.launch);
    assert_eq!(a.motion.samples, b.motion.samples);
    let launch = b.launch.expect("launch");
    let expected = 0.004 * launch.evidence.preload_energy / 20_000.0;
    assert!(expected > 0.0);
    assert!((cost.jump_energy_spent() - expected).abs() < 1e-12);
    assert!((base.brain().drives.energy - cost.brain().drives.energy - expected).abs() < 1e-12);
    while cost.jumping() {
        cost.tick_canonical(stimuli, &[], 12, false, false, None)
            .expect("jump tick");
        assert!((cost.jump_energy_spent() - expected).abs() < 1e-12);
    }
}

// Only the directed visual probe enables this trace. Output precedes each
// assertion, so a failing test still leaves all committed frames available.
fn trace_hunt(host: &JumpBrainHost, prey: &Stimulus, out: &BehaviorTick) {
    if std::env::var_os("B4B_VISUAL").is_none() {
        return;
    }
    let Some(frame) = host.spatial_pose() else {
        return;
    };
    let body = frame.body;
    let pose = host.pose();
    let d = out.decision();
    let (mode, stopped, launched, landed) = match out {
        BehaviorTick::Ground(g) => ("ground", g.feedback.stopped, false, false),
        BehaviorTick::Jump(j) => ("jump", j.motion.landed, j.launch.is_some(), j.motion.landed),
    };
    let legs = frame
        .legs
        .iter()
        .map(|leg| {
            let points = leg.geometry.as_ref().map_or_else(
                |_| String::new(),
                |g| {
                    g.joints
                        .iter()
                        .map(|p| format!("{},{},{}", p.x, p.y, p.z))
                        .collect::<Vec<_>>()
                        .join("/")
                },
            );
            format!("{}:{}:{}", leg.name, leg.stance, points)
        })
        .collect::<Vec<_>>()
        .join(";");
    let rejection = host
        .last_rejection()
        .unwrap_or("")
        .replace(['\t', '\n'], " ");
    eprintln!("B4B_FRAME\t{}\t{:?}\t{:?}\t{:?}\t{:?}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}\t{}\t{}\t{:?}",
        host.clock(), d.action, d.phase, d.goal, host.last_gate(), host.last_preparation_veto(),
        mode, stopped, launched, landed, body.origin.x, body.origin.y, body.origin.z,
        body.yaw, pose.speed, body.pitch, body.roll, body.abdomen_pitch, body.abdomen_yaw,
        pose.mouth.x, pose.mouth.y, prey.pos.x, prey.pos.y, host.jump_energy_spent(),
        host.preparing_hunt(), host.preparation_stats(), rejection, legs, d.capture);
}

fn approach_until_preparation() -> (JumpBrainHost, Stimulus) {
    let (ground, _) = fixture(1100.0);
    let prey = fly(&ground, 80.0);
    let mut host = JumpBrainHost::new(ground)
        .expect("host")
        .with_jump_energy_cost(1.0)
        .expect("cost")
        .with_deliberate_hunt()
        .expect("deliberate hunt");
    let mut moved = false;
    for _ in 0..240 {
        let out = host
            .tick_canonical(std::slice::from_ref(&prey), &[], 12, false, false, None)
            .expect("approach");
        trace_hunt(&host, &prey, &out);
        let BehaviorTick::Ground(g) = out else {
            panic!("jump before deliberate preparation");
        };
        moved |= g.runtime.frame.body.vel.abs() > 1.0;
        if host.last_gate() == spider_bridge::brain_host::jump_behavior::JumpGate::PreparingHunt {
            assert!(moved, "preparation must interrupt real movement");
            assert_eq!(g.decision.action, Action::Hunt);
            assert_eq!(g.decision.goal, spider_brain::Goal::Hold);
            assert!(g.decision.capture.is_none());
            assert_eq!(host.preparation_stats().started, 1);
            assert_eq!(host.stats().attempts, 0);
            assert_eq!(host.jump_energy_spent(), 0.0);
            return (host, prey);
        }
    }
    panic!("no preparation: {:?}", host.last_gate());
}

#[test]
fn moving_hunter_prepares_then_launches_and_captures() {
    let (mut host, prey) = approach_until_preparation();
    let mut landed = false;
    let mut ack = None;
    for _ in 0..240 {
        let stimuli = if ack.is_some() {
            &[][..]
        } else {
            std::slice::from_ref(&prey)
        };
        let before_hunger = host.brain().drives.hunger;
        let out = host
            .tick_canonical(stimuli, &[], 12, false, false, ack)
            .expect("hunt");
        trace_hunt(&host, &prey, &out);
        if ack.is_some() {
            assert!(landed);
            assert!(host.brain().drives.hunger < before_hunger);
            assert_eq!(host.preparation_stats().launched, 1);
            assert!(
                host.preparation_stats().spatial_wait_ticks > 0,
                "fixture must exercise spatial settling"
            );
            assert_eq!(host.stats().hunts, 1);
            assert!(host.jump_energy_spent() > 0.0);
            return;
        }
        match out {
            BehaviorTick::Jump(j) => {
                assert!(j.decision.capture.is_none());
                landed |= j.motion.landed;
            }
            BehaviorTick::Ground(g) => {
                if g.decision.capture.is_some() {
                    assert!(landed, "capture before prepared jump landed: tick={} gate={:?} veto={:?} prep={:?} rejection={:?}", host.clock(), host.last_gate(), host.last_preparation_veto(), host.preparation_stats(), host.last_rejection());
                    ack = g.decision.capture;
                    assert_eq!(ack, Some(prey.id));
                }
            }
        }
    }
    panic!(
        "no capture: {:?}, {:?}",
        host.preparation_stats(),
        host.last_rejection()
    );
}

#[test]
fn preparation_aborts_if_fly_takes_off() {
    let (mut host, mut prey) = approach_until_preparation();
    prey.landed = false;
    let out = host
        .tick_canonical(&[prey], &[], 12, false, false, None)
        .expect("takeoff");
    assert!(matches!(out, BehaviorTick::Ground(_)));
    assert!(out.decision().capture.is_none());
    assert!(host.preparing_hunt().is_none());
    assert_eq!(host.preparation_stats().cancelled, 1);
    assert_eq!(host.stats().attempts, 0);
    assert_eq!(host.jump_energy_spent(), 0.0);
}

#[test]
fn preparation_yields_to_quiet_without_charging_energy() {
    let (mut host, prey) = approach_until_preparation();
    let out = host
        .tick_canonical(&[prey], &[], 12, true, true, None)
        .expect("quiet");
    assert!(matches!(out, BehaviorTick::Ground(_)));
    assert_eq!(out.decision().action, Action::Rest);
    assert!(host.preparing_hunt().is_none());
    assert_eq!(host.preparation_stats().cancelled, 1);
    assert_eq!(host.stats().attempts, 0);
    assert_eq!(host.jump_energy_spent(), 0.0);
}

#[test]
fn preparation_yields_to_reflex() {
    let (mut host, prey) = approach_until_preparation();
    let p = host.pose();
    let threat = Stimulus {
        id: 7,
        kind: Kind::Vibration,
        pos: Point::from(p.center.vec() - Vec2::from_angle(p.heading) * 50.0),
        vel: Point::default(),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: 0.0,
        landed: false,
    };
    let out = host
        .tick_canonical(&[prey, threat], &[], 12, false, true, None)
        .expect("reflex");
    assert!(out.decision().reflex);
    assert!(matches!(
        out.decision().action,
        Action::Flee | Action::Freeze
    ));
    assert!(out.decision().capture.is_none());
    assert!(host.preparing_hunt().is_none());
    assert_eq!(host.preparation_stats().cancelled, 1);
    assert_eq!(host.stats().hunts, 0);
}

#[test]
fn rejected_preflight_does_not_charge_energy() {
    let (ground, _) = fixture(900.1);
    let prey = fly(&ground, 45.0);
    let mut host = JumpBrainHost::new(ground)
        .expect("host")
        .with_jump_energy_cost(1.0)
        .expect("cost");
    let out = host
        .tick_canonical(&[prey], &[], 12, false, false, None)
        .expect("fallback");
    assert!(matches!(out, BehaviorTick::Ground(_)));
    assert_eq!(host.stats().rejected, 1);
    assert_eq!(host.jump_energy_spent(), 0.0);
}
