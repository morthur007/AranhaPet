//! Pipeline canônico compartilhado pela aplicação e pelos ensaios.
#![forbid(unsafe_code)]

pub mod scenario;
mod world_input;

pub use world_input::{SupportTransition, WorldInput, WorldUpdate};

use spider_core::gait::TurnEntry;
use spider_core::{FrameReport, Simulation, Vec2};
use spider_world::invariants::{first_invalid_path_edge, first_path_point_outside_safe_zone};
use spider_world::motor::{MotorController, MotorIntent, MotorPhase};
use spider_world::navigation::signed_heading_error;
use spider_world::{
    ControlOutput, NavCommand, NavConfig, NavState, NavigationGraph, Navigator, SupportFrame, World,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    Creep,
    Walk,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Source {
    Navigation,
    Face(Vec2),
    Hold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavEvent {
    Arrived,
    Blocked,
    Reentered,
    SupportTransferred,
    SupportReleased,
    GoalReplaced,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BodyStatus {
    pub stopped: bool,
    pub motor_phase: Option<MotorPhase>,
    pub turn_entry: TurnEntry,
}

pub struct RuntimeFrame {
    pub frame: FrameReport,
    pub control: ControlOutput,
    pub invalid_path_edge: Option<usize>,
    pub unsafe_path_point: Option<usize>,
    pub world_update: WorldUpdate,
    pub support_before_control: SupportFrame,
    pub support_transferred: bool,
}

pub struct Runtime {
    motor: Option<MotorController>,
    pace: Option<Pace>,
    source: Source,
    requested_source: Source,
    previous_nav_state: Option<NavState>,
    pending_events: Vec<NavEvent>,
    events: Vec<NavEvent>,
}

impl Runtime {
    pub fn new(config: &NavConfig, simulation: &Simulation) -> Result<Self, String> {
        config.validate()?;
        let motor = config
            .motor
            .clone()
            .map(|config| MotorController::new(config, simulation))
            .transpose()?;
        Ok(Self {
            motor,
            pace: None,
            source: Source::Navigation,
            requested_source: Source::Navigation,
            previous_nav_state: None,
            pending_events: Vec::new(),
            events: Vec::new(),
        })
    }

    pub fn motor_phase(&self) -> Option<MotorPhase> {
        self.motor.as_ref().map(MotorController::phase)
    }

    pub fn body_status(&self, sim: &Simulation) -> BodyStatus {
        let motor_phase = self.motor_phase();
        let turn_entry = sim.turn_entry();
        let stopped = sim.body.vel.abs() < 1e-8
            && sim.body.omega.abs() < 1e-8
            && turn_entry.settled
            && motor_phase.is_none_or(|phase| phase == MotorPhase::Walking);
        BodyStatus {
            stopped,
            motor_phase,
            turn_entry,
        }
    }

    /// Applies an explicit pace on the next navigation tick. The initial
    /// regime uses the input configuration unchanged.
    pub fn set_pace(&mut self, pace: Pace) -> Result<(), String> {
        match pace {
            Pace::Run => Err("Run indisponível: envelope de corrida ainda sem certificação".into()),
            _ => {
                self.pace = Some(pace);
                Ok(())
            }
        }
    }

    pub fn request_source(&mut self, source: Source) -> Result<(), String> {
        if let Source::Face(target) = source {
            if self.motor.is_none() || !target.x.is_finite() || !target.y.is_finite() {
                return Err("Face requer motor rotacional e alvo finito".into());
            }
        }
        self.requested_source = source;
        Ok(())
    }

    /// Minimum contiguous visible length, expressed as a fraction of the
    /// canonical reach supplied by the species boundary.
    pub fn walkable(world: &World, rail: &str, r_canon: f64, min_walkable_len: f64) -> bool {
        let threshold = r_canon * min_walkable_len;
        threshold.is_finite()
            && r_canon > 0.0
            && min_walkable_len >= 0.0
            && world.rail(rail).is_some_and(|rail| {
                rail.visible
                    .iter()
                    .any(|interval| interval.end - interval.start >= threshold)
            })
    }

    /// A rejected command leaves the active route intact.
    pub fn issue(
        &mut self,
        nav: &mut Navigator,
        world: &World,
        graph: &NavigationGraph,
        sim: &Simulation,
        command: NavCommand,
        config: &NavConfig,
    ) -> Result<(), String> {
        let mut next = nav.clone();
        next.issue_with_graph(world, graph, sim.body.pos, command, config)?;
        self.note_replaced(&nav.command, &next.command);
        *nav = next;
        self.requested_source = Source::Navigation;
        Ok(())
    }

    fn note_replaced(&mut self, before: &NavCommand, after: &NavCommand) {
        if matches!(before, NavCommand::Goal { .. }) && before != after {
            self.pending_events.push(NavEvent::GoalReplaced);
        }
    }

    /// Events from the last successful tick. Previous events are overwritten.
    pub fn events(&self) -> &[NavEvent] {
        &self.events
    }

    fn publish_events(&mut self, navigator: &Navigator, transfers_before: u64, reentered: bool) {
        self.events.clear();
        self.events.append(&mut self.pending_events);
        let state = navigator.state;
        if self.previous_nav_state != Some(state) {
            match state {
                NavState::Arrived => self.events.push(NavEvent::Arrived),
                NavState::Blocked => self.events.push(NavEvent::Blocked),
                _ => {}
            }
        }
        if reentered {
            self.events.push(NavEvent::Reentered);
        }
        if navigator.transfer_count() != transfers_before {
            self.events.push(NavEvent::SupportTransferred);
        }
        self.previous_nav_state = Some(state);
    }

    /// Applies canonical world inputs, then advances exactly one motor tick.
    /// A returned frame retains gait violations for the caller's policy.
    pub fn tick(
        &mut self,
        sim: &mut Simulation,
        navigator: &mut Navigator,
        world: &mut World,
        graph: &mut NavigationGraph,
        config: &NavConfig,
        changes: &[WorldInput],
    ) -> Result<RuntimeFrame, String> {
        let world_update =
            self.apply_world_changes(sim, navigator, world, graph, config, changes)?;
        let support_before_control = navigator.support.clone();
        let next_tick = sim.tick + 1;
        let transfers_before = navigator.transfer_count();
        let was_reentering = navigator.reentering;
        let switching =
            std::mem::discriminant(&self.source) != std::mem::discriminant(&self.requested_source);

        let mut override_config;
        let config = match self.pace {
            Some(Pace::Creep) => {
                override_config = config.clone();
                override_config.v_cruise = override_config.v_cruise.min(15.0);
                &override_config
            }
            _ => config,
        };
        let (control, intent) = if switching {
            (ControlOutput::stopped(NavState::Idle), MotorIntent::Stop)
        } else {
            self.source = self.requested_source;
            match self.source {
                Source::Navigation => {
                    let control = navigator
                        .update_with_graph(world, graph, sim.body, config, sim.dt, next_tick)?;
                    let intent = match control.state {
                        NavState::Turning => MotorIntent::Turn {
                            omega: control.omega_des,
                        },
                        NavState::Following | NavState::Reentering => MotorIntent::Walk {
                            v: control.v_des,
                            omega: control.omega_des,
                        },
                        _ => MotorIntent::Stop,
                    };
                    (control, intent)
                }
                Source::Hold => (ControlOutput::stopped(NavState::Idle), MotorIntent::Stop),
                Source::Face(target) => {
                    let motor = config
                        .motor
                        .as_ref()
                        .ok_or("Face requer configuração rotacional")?;
                    let error = if target == sim.body.pos {
                        0.0
                    } else {
                        signed_heading_error(sim.body, target)
                    };
                    let mut control = ControlOutput::stopped(NavState::Turning);
                    if error.abs() <= motor.alignment_tolerance_rad {
                        control.state = NavState::Arrived;
                        (control, MotorIntent::Stop)
                    } else {
                        control.omega_des = (error / sim.dt)
                            .clamp(-motor.max_stationary_omega, motor.max_stationary_omega);
                        let intent = MotorIntent::Turn {
                            omega: control.omega_des,
                        };
                        (control, intent)
                    }
                }
            }
        };
        let invalid_path_edge =
            first_invalid_path_edge(world, &navigator.path, navigator.reentry_connector_len());
        let unsafe_path_point = first_path_point_outside_safe_zone(world, &navigator.path);
        let result = match self.motor.as_mut() {
            Some(motor) => motor.step(sim, intent),
            None => sim.step(control.v_des, control.omega_des),
        };
        let frame =
            result.map_err(|error| format!("motor/navigation tick {next_tick}: {error}"))?;
        debug_assert_eq!(frame.tick, next_tick);

        if switching && self.body_status(sim).stopped {
            self.source = self.requested_source;
        }
        let reentered = was_reentering
            && !navigator.reentering
            && matches!(
                navigator.state,
                NavState::Following | NavState::Arrived | NavState::Turning
            );
        self.publish_events(navigator, transfers_before, reentered);
        Ok(RuntimeFrame {
            frame,
            control,
            invalid_path_edge,
            unsafe_path_point,
            world_update,
            support_before_control,
            support_transferred: navigator.transfer_count() != transfers_before,
        })
    }
}
