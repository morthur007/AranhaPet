//! Pipeline canônico compartilhado pela aplicação e pelos ensaios.
#![forbid(unsafe_code)]

mod margin;
pub mod scenario;
pub mod transaction;
mod world_input;

pub use margin::{MarginGuard, MarginStats};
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

/// Generic Run ceiling below the A2.3 emergency-step transition.
pub const RUN_CANDIDATE: f64 = 200.0;

/// Build the sampled profile only for the exact generic configuration.
pub fn running_config(config: &NavConfig, sim: &Simulation) -> Option<NavConfig> {
    use spider_world::scenario::SpeciesFile;
    let file: SpeciesFile = ron::from_str(include_str!("../../../species/generic.ron")).ok()?;
    let mut expected = NavConfig::from(file.nav.clone());
    expected.motor = Some(ron::from_str(include_str!("../../../species/motor/generic.ron")).ok()?);
    expected.yaw_table =
        Some(ron::from_str(include_str!("../../../species/yaw/generic.ron")).ok()?);
    let generic = spider_core::gait::SpeciesConfig::from(file);
    if config != &expected
        || sim.dt != 1.0 / 60.0
        || sim.body_limits.max_accel != config.max_accel
        || sim.body_limits.deceleration() != config.deceleration()
        || sim.body_limits.max_omega != config.max_omega
        || sim.gait != generic.gait
        || sim.neighbor_pairs != generic.neighbor_pairs
        || !sim.legs.iter().map(|leg| &leg.config).eq(&generic.legs)
    {
        return None;
    }
    expected.v_cruise = RUN_CANDIDATE;
    // Use the sampled 0.20 rad/s stationary profile after running approaches.
    expected.motor.as_mut()?.max_stationary_omega = 0.20;
    let yaw = expected.yaw_table.as_mut()?;
    for speed in [60.0, 80.0, 100.0, 130.0, 160.0, RUN_CANDIDATE] {
        yaw.moving.push(spider_world::yaw::YawCell {
            speed,
            cw: 0.12,
            ccw: 0.12,
        });
    }
    Some(expected)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Runtime {
    motor: Option<MotorController>,
    pace: Option<Pace>,
    run_config: Option<NavConfig>,
    clamped_events: u64,
    margin_guard: Option<margin::MarginGuard>,
    braking_for_reentry: bool,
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
            run_config: running_config(config, simulation),
            clamped_events: 0,
            margin_guard: None,
            braking_for_reentry: false,
            source: Source::Navigation,
            requested_source: Source::Navigation,
            previous_nav_state: None,
            pending_events: Vec::new(),
            events: Vec::new(),
        })
    }

    pub fn clamped_events(&self) -> u64 {
        self.clamped_events
    }

    /// Enable the existing host's 8 u reserve before the first tick.
    /// The standalone Runtime/scenario runners remain unchanged by default.
    pub fn enable_planar_margin_guard(&mut self, sim: &Simulation) -> Result<(), String> {
        if self.motor.is_none() || self.margin_guard.is_some() || sim.tick != 0 {
            return Err("planar margin guard requires a fresh persistent motor".into());
        }
        self.margin_guard = Some(margin::MarginGuard::default());
        Ok(())
    }

    pub fn margin_stats(&self) -> Option<MarginStats> {
        self.margin_guard.as_ref().map(|guard| guard.stats)
    }

    // A2.1: lower directional limit across all entries and accelerations.
    // The navigator still applies the species table at measured body speed.
    fn govern(&mut self, intent: MotorIntent) -> Result<MotorIntent, String> {
        let MotorIntent::Walk { v, omega } = intent else {
            return Ok(intent);
        };
        let limit = if v.abs() <= RUN_CANDIDATE {
            0.12
        } else {
            return Err("velocidade fora do envelope de marcha".into());
        };
        if omega.abs() > limit {
            self.clamped_events += 1;
            return Ok(MotorIntent::Walk {
                v,
                omega: omega.clamp(-limit, limit),
            });
        }
        Ok(intent)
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
            Pace::Run if self.run_config.is_none() => {
                Err("Run requer o perfil generic validado a 60 Hz".into())
            }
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
            Some(Pace::Run) => self.run_config.as_ref().ok_or("perfil Run ausente")?,
            Some(Pace::Creep) => {
                override_config = config.clone();
                override_config.v_cruise = override_config.v_cruise.min(15.0);
                &override_config
            }
            _ => config,
        };
        // A detached body can travel farther than the cross-track tolerance
        // before stopping. Build its connector from the actual stopping pose.
        if config.v_cruise > 45.0
            && navigator.reentering
            && world_update.transitions.iter().any(|t| t.released)
            && sim.body.vel.abs() > 1e-8
        {
            self.braking_for_reentry = true;
        }
        if self.braking_for_reentry && sim.body.vel.abs() <= 1e-8 {
            navigator.issue_with_graph(
                world,
                graph,
                sim.body.pos,
                navigator.command.clone(),
                config,
            )?;
            self.braking_for_reentry = false;
        }
        let (mut control, intent) = if self.braking_for_reentry {
            (
                ControlOutput::stopped(NavState::Reentering),
                MotorIntent::Stop,
            )
        } else if switching {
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
        let intent = self.govern(intent)?;
        if let MotorIntent::Walk { omega, .. } = intent {
            control.omega_des = omega;
        }
        let result = match (&mut self.motor, &mut self.margin_guard) {
            (Some(motor), Some(guard)) => {
                guard
                    .step(sim, motor, intent, world)
                    .map(|(frame, applied)| {
                        if applied != intent {
                            // Keep the route/state; expose the actual accepted motor command.
                            (control.v_des, control.omega_des) = match applied {
                                MotorIntent::Walk { v, omega } => (v, omega),
                                MotorIntent::Turn { omega } => (0.0, omega),
                                MotorIntent::Stop => (0.0, 0.0),
                            };
                        }
                        frame
                    })
            }
            (Some(motor), None) => motor.step(sim, intent),
            (None, _) => sim.step(control.v_des, control.omega_des),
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

#[cfg(test)]
mod tests {
    use super::*;
    use spider_core::{Body, BodyLimits};
    use std::path::Path;

    #[test]
    fn physical_failures_from_original_probe_are_clamped_and_replayed() {
        let species = scenario::load_species(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron"),
        )
        .unwrap();
        let mut cases = 0;
        for accel in [180.0, 360.0, 720.0] {
            for yaw in [-0.30, 0.20, 0.30] {
                if yaw < 0.0 && accel != 180.0 {
                    continue;
                }
                let mut sim = Simulation::new(
                    Body::new(Vec2::new(1400.0, 700.0), std::f64::consts::FRAC_PI_2),
                    BodyLimits {
                        max_accel: accel,
                        max_decel: None,
                        max_omega: species.nav.max_omega,
                    },
                    species.gait.clone(),
                    1.0 / 60.0,
                )
                .unwrap();
                let mut runtime = Runtime::new(&species.nav, &sim).unwrap();
                let brake = (45.0 / (accel * sim.dt)).ceil() as usize;
                let prefix = if yaw < 0.0 { 0 } else { 127 + brake };
                for tick in 0..prefix + 600 + brake {
                    let request = if tick >= prefix && tick < prefix + 600 {
                        MotorIntent::Walk {
                            v: 45.0,
                            omega: yaw,
                        }
                    } else if tick < prefix && tick < 127 {
                        MotorIntent::Walk {
                            v: 45.0,
                            omega: 0.0,
                        }
                    } else {
                        MotorIntent::Stop
                    };
                    let intent = runtime.govern(request).unwrap();
                    if let MotorIntent::Walk { omega, .. } = intent {
                        assert!(omega.abs() <= 0.12);
                    }
                    let frame = runtime
                        .motor
                        .as_mut()
                        .unwrap()
                        .step(&mut sim, intent)
                        .unwrap();
                    assert!(frame.violations.is_empty());
                }
                assert_eq!(runtime.clamped_events(), 600);
                cases += 1;
            }
        }
        assert_eq!(cases, 7);
    }
}
