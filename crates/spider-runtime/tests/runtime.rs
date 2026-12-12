use spider_core::{Body, BodyLimits, Simulation, Vec2};
use spider_runtime::scenario::{load_scenario, load_species};
use spider_runtime::{NavEvent, Pace, Runtime, RuntimeFrame, Source, WorldInput};
use spider_world::{
    calculate_r_max, NavCommand, NavConfig, NavState, NavigationGraph, Navigator, World,
};
use std::path::Path;

struct Fixture {
    run: Runtime,
    sim: Simulation,
    nav: Navigator,
    world: World,
    graph: NavigationGraph,
    config: NavConfig,
}

impl Fixture {
    fn new(name: &str) -> (Self, NavCommand) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let file = load_scenario(&root.join(format!("scenarios/world/{name}.ron"))).unwrap();
        let species = load_species(&root.join("species/generic.ron")).unwrap();
        let config = species.nav;
        let world = World::build(
            file.world.try_into().unwrap(),
            calculate_r_max(&species.gait.legs),
        )
        .unwrap();
        let graph = NavigationGraph::build(&world);
        let sim = Simulation::new(
            Body::new(file.start.into(), file.heading),
            BodyLimits {
                max_accel: config.max_accel,
                max_decel: config.max_decel,
                max_omega: config.max_omega,
            },
            species.gait,
            1.0 / 60.0,
        )
        .unwrap();
        let run = Runtime::new(&config, &sim).unwrap();
        let nav = Navigator::default();
        let command = if file.command.kind == "Follow" {
            NavCommand::Follow {
                rail: file.command.rail,
                dir: file.command.dir,
            }
        } else {
            NavCommand::Goal {
                rail: file.command.rail,
                s: file.command.s,
            }
        };
        (
            Self {
                run,
                sim,
                nav,
                world,
                graph,
                config,
            },
            command,
        )
    }

    fn issue(&mut self, command: NavCommand) -> Result<(), String> {
        self.run.issue(
            &mut self.nav,
            &self.world,
            &self.graph,
            &self.sim,
            command,
            &self.config,
        )
    }

    fn tick(&mut self) -> RuntimeFrame {
        let next = self.sim.tick + 1;
        let report = self
            .run
            .tick(
                &mut self.sim,
                &mut self.nav,
                &mut self.world,
                &mut self.graph,
                &self.config,
                &[],
            )
            .unwrap();
        assert_eq!(report.frame.tick, next);
        assert!(
            report.frame.violations.is_empty(),
            "{:?}",
            report.frame.violations
        );
        report
    }

    fn step_until(&mut self, event: NavEvent, ticks: usize) {
        for _ in 0..ticks {
            self.tick();
            if self.run.events().contains(&event) {
                self.tick();
                assert!(!self.run.events().contains(&event), "{event:?} repeated");
                return;
            }
        }
        panic!("{event:?} absent after {ticks} ticks");
    }
}

#[test]
fn arrived_is_an_edge() {
    let (mut f, command) = Fixture::new("rail_straight");
    f.issue(command).unwrap();
    f.step_until(NavEvent::Arrived, 1200);
}

#[test]
fn a_degenerate_goal_reports_blocked_once() {
    let (mut f, _) = Fixture::new("rail_straight");
    f.issue(NavCommand::Goal {
        rail: "window:main".into(),
        s: 100.0,
    })
    .unwrap();
    f.step_until(NavEvent::Blocked, 3);
}

#[test]
fn reentry_finishes_on_the_visible_rail() {
    let (mut f, command) = Fixture::new("rail_straight");
    // Create legs in the same offset frame as the body.
    f.sim.apply_frame_delta(Vec2::new(0.0, 10.0)).unwrap();
    f.issue(command).unwrap();
    assert!(f.nav.reentering);
    f.step_until(NavEvent::Reentered, 2500);
    assert!(!f.nav.reentering);
}

#[test]
fn planned_support_transfer_is_reported() {
    let (mut f, command) = Fixture::new("rail_switch_T");
    f.issue(command).unwrap();
    f.step_until(NavEvent::SupportTransferred, 2000);
}

#[test]
fn window_close_reports_support_release() {
    let (mut f, command) = Fixture::new("window_close");
    f.issue(command).unwrap();
    for _ in 0..180 {
        f.tick();
    }
    f.run
        .tick(
            &mut f.sim,
            &mut f.nav,
            &mut f.world,
            &mut f.graph,
            &f.config,
            &[WorldInput::Close {
                id: "mobile".into(),
            }],
        )
        .unwrap();
    assert!(f.run.events().contains(&NavEvent::SupportReleased));
    f.tick();
    assert!(!f.run.events().contains(&NavEvent::SupportReleased));
}

#[test]
fn cost_is_exact_and_rejected_replacement_is_atomic() {
    let (mut f, command) = Fixture::new("rail_straight");
    let original = f.nav.clone();
    assert_eq!(
        f.nav.plan_cost(
            &f.world,
            &f.graph,
            f.sim.body.pos,
            "window:main",
            520.0,
            &f.config
        ),
        Some(420.0)
    );
    assert_eq!(f.nav, original);
    f.issue(command).unwrap();
    f.tick();
    let active = f.nav.clone();
    assert!(f
        .issue(NavCommand::Goal {
            rail: "missing".into(),
            s: 1.0
        })
        .is_err());
    assert_eq!(f.nav, active);
    f.issue(NavCommand::Goal {
        rail: "window:main".into(),
        s: 450.0,
    })
    .unwrap();
    f.step_until(NavEvent::GoalReplaced, 1);
}

#[test]
fn source_change_stops_before_face() {
    let (mut f, command) = Fixture::new("rail_straight");
    assert!(Runtime::walkable(&f.world, "window:main", 269.3, 1.0));
    assert!(!Runtime::walkable(&f.world, "window:main", 269.3, 10.0));
    f.run.set_pace(Pace::Creep).unwrap();

    f.issue(command).unwrap();
    for _ in 0..40 {
        assert!(f.tick().control.v_des <= 15.0);
    }
    assert!(f.sim.body.vel > 0.0);
    f.run
        .request_source(Source::Face(Vec2::new(
            f.sim.body.pos.x,
            f.sim.body.pos.y + 100.0,
        )))
        .unwrap();
    let mut saw_stop = false;
    for _ in 0..500 {
        let before = f.run.body_status(&f.sim);
        let control = f.tick().control;
        if control.state == NavState::Idle {
            assert_eq!((control.v_des, control.omega_des), (0.0, 0.0));
            saw_stop = true;
        } else {
            assert!(saw_stop && before.stopped);
            assert_eq!(control.state, NavState::Turning);
            assert_eq!(control.v_des, 0.0);
            assert!(control.omega_des > 0.0 && control.omega_des <= 0.30);
            return;
        }
    }
    panic!("Face never started");
}

#[test]
fn failed_world_batch_leaves_world_graph_and_pose_intact() {
    let (mut f, command) = Fixture::new("window_close");
    f.issue(command).unwrap();
    let original_world = f.world.clone();
    let original_nav = f.nav.clone();
    let original_sim = f.sim.clone();
    let original_nodes = f.graph.nodes.clone();
    let error = f.run.tick(
        &mut f.sim,
        &mut f.nav,
        &mut f.world,
        &mut f.graph,
        &f.config,
        &[
            WorldInput::Close {
                id: "mobile".into(),
            },
            WorldInput::Close {
                id: "missing".into(),
            },
        ],
    );
    assert!(error.is_err());
    assert_eq!(f.world, original_world);
    assert_eq!(f.nav, original_nav);
    assert_eq!(f.sim, original_sim);
    assert_eq!(f.graph.nodes, original_nodes);
    f.tick();
    assert!(!f.run.events().contains(&NavEvent::SupportReleased));
}

#[test]
fn run_uses_generic_profile_and_returns_to_walk() {
    let (mut f, command) = Fixture::new("rail_straight");
    f.issue(command).unwrap();
    f.run.set_pace(Pace::Run).unwrap();
    for _ in 0..80 {
        f.tick();
    }
    assert_eq!(f.sim.body.vel, spider_runtime::RUN_CANDIDATE);
    assert_eq!(f.run.clamped_events(), 0);
    f.run.set_pace(Pace::Walk).unwrap();
    assert!(f.tick().control.v_des <= 45.0);
    f.sim.gait.k += 1.0;
    let mut altered = Runtime::new(&f.config, &f.sim).unwrap();
    assert!(altered.set_pace(Pace::Run).is_err());
}
