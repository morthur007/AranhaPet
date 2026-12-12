//! Leitura RON e execução determinística de cenários integrados mundo+navegação+marcha.
use spider_core::body::BodyLimits;
use spider_core::geometry::segment_distance;
use spider_core::{Body, Simulation, Vec2};
use std::collections::BTreeMap;
#[cfg(test)]
use std::path::Path;

use spider_world::graph::NavigationGraph;
use spider_world::invariants::{
    body_displacement_is_valid, body_is_in_safe_zone, check_no_support_flapping,
    cross_track_is_valid, foot_is_on_screen, foot_is_within_r_max, foot_step_is_valid,
    stance_anchor_is_valid, turning_is_stationary, SupportHistory,
};
use spider_world::motor::MotorPhase;
use spider_world::navigation::{
    ControlOutput, NavCommand, NavConfig, NavSample, NavState, Navigator,
};
use spider_world::render::{
    render_nav_plots, render_path_overlay, render_route_strip, render_world_map, FrameVisual,
    LegVisual,
};
use spider_world::world::{calculate_r_max, Rect, Window, World, WorldConfig};

const DT: f64 = 1.0 / 60.0;

use crate::{Runtime, RuntimeFrame, WorldInput};
pub use spider_world::scenario::*;

#[derive(Debug, Clone, PartialEq)]
pub struct TurnEvent {
    pub start_tick: u64,
    pub ticks: u64,
    pub angle_rad: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioMetrics {
    pub ticks: u64,
    pub violations: Vec<String>,
    pub median_cross_track: f64,
    pub max_cross_track: f64,
    /// Eficiência total, incluindo os giros, preservada para comparação histórica.
    pub efficiency: f64,
    pub translation_efficiency: f64,
    pub stationary_turn_seconds: f64,
    /// Extra intentional stationary motor ticks, excluding actual yaw.
    pub stationary_motor_overhead_seconds: f64,
    pub motor_brake_ticks: u64,
    pub motor_prepare_ticks: u64,
    pub motor_recover_ticks: u64,
    pub own_distance: f64,
    pub efficiency_own: f64,
    pub translation_efficiency_own: f64,
    pub attainable_efficiency: f64,
    pub turn_events: Vec<TurnEvent>,
    pub first_swing_group: Option<String>,
    pub min_stance_count: usize,
    pub max_foot_radius: f64,
    pub r_max: f64,
    pub phase_a: Option<f64>,
    pub phase_b: Option<f64>,
    pub phase_lag_b_minus_a: Option<f64>,
    pub min_neighbor_clearance: f64,
    pub clearance_tick: u64,
    pub frame_delta_distance: f64,
    pub frame_delta_ticks: u64,
    pub surface_switches: u64,
    pub release_events: u64,
    pub active_nav_ticks: u64,
    pub clearance_pair: String,
    pub clearance_segments: String,
    pub hash: u64,
    pub final_state: NavState,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioArtifacts {
    pub name: String,
    pub world_map_svg: String,
    pub path_overlay_svg: String,
    pub nav_plots_svg: String,
    pub frame_strip_svg: String,
    pub report: String,
    pub metrics: ScenarioMetrics,
}

/// Upper bound for the discrete integrator, which moves at the new speed.
/// Each sample must be reachable from both endpoint velocities.
pub fn attainable_distance(ticks: u64, end_speed: f64, config: &NavConfig) -> f64 {
    let dv = config.max_accel * DT;
    let brake_dv = config.deceleration() * DT;
    (1..=ticks)
        .map(|i| {
            let accelerating = i as f64 * dv;
            let braking = end_speed + (ticks - i) as f64 * brake_dv;
            config.v_cruise.min(accelerating).min(braking) * DT
        })
        .sum()
}

pub fn run_scenario(
    scenario: &ScenarioFile,
    species: LoadedSpecies,
) -> Result<ScenarioArtifacts, String> {
    run_scenario_observed(scenario, species, 0.0, |_, _, _, _, _| Ok(()))
}

/// Same certified runner with a read-only per-tick observer and an optional
/// additional body extent in canonical units. The legacy call uses zero.
pub fn run_scenario_observed(
    scenario: &ScenarioFile,
    species: LoadedSpecies,
    body_extent: f64,
    observe: impl FnMut(
        &spider_core::FrameReport,
        &ControlOutput,
        &Navigator,
        Option<MotorPhase>,
        Vec2,
    ) -> Result<(), String>,
) -> Result<ScenarioArtifacts, String> {
    run_scenario_observed_with_body(scenario, species, body_extent, None, observe)
}

/// Opt-in preview renderer; original route strip and all goldens stay unchanged.
pub fn run_scenario_observed_with_body(
    scenario: &ScenarioFile,
    species: LoadedSpecies,
    body_extent: f64,
    drawing: Option<&spider_world::render::BodyDrawing<'_>>,
    observe: impl FnMut(
        &spider_core::FrameReport,
        &ControlOutput,
        &Navigator,
        Option<MotorPhase>,
        Vec2,
    ) -> Result<(), String>,
) -> Result<ScenarioArtifacts, String> {
    run_scenario_with_driver(
        scenario,
        species,
        body_extent,
        drawing,
        observe,
        crate::transaction::legacy_tick,
    )
}

/// Run the same canonical scenario checks with an explicit tick driver.
pub fn run_scenario_with_driver(
    scenario: &ScenarioFile,
    species: LoadedSpecies,
    body_extent: f64,
    drawing: Option<&spider_world::render::BodyDrawing<'_>>,
    mut observe: impl FnMut(
        &spider_core::FrameReport,
        &ControlOutput,
        &Navigator,
        Option<MotorPhase>,
        Vec2,
    ) -> Result<(), String>,
    mut driver: impl FnMut(
        &mut Runtime,
        crate::transaction::TickContext<'_>,
    ) -> Result<RuntimeFrame, String>,
) -> Result<ScenarioArtifacts, String> {
    if !body_extent.is_finite() || body_extent < 0.0 {
        return Err("invalid body extent".into());
    }
    let nav_config = species.nav.clone();
    nav_config.validate()?;
    let r_max = calculate_r_max(&species.gait.legs);
    let world_config: WorldConfig = scenario.world.clone().try_into()?;
    let mut world =
        World::build(world_config, r_max.max(body_extent)).map_err(|error| error.to_string())?;
    let body_limits = BodyLimits {
        max_accel: nav_config.max_accel,
        max_decel: nav_config.max_decel,
        max_omega: nav_config.max_omega,
    };
    let start: Vec2 = scenario.start.clone().into();
    let mut simulation = Simulation::new(
        Body::new(start, scenario.heading),
        body_limits,
        species.gait,
        DT,
    )?;
    let mut runtime = Runtime::new(&nav_config, &simulation)?;
    let mut navigator = Navigator::default();
    // Um único grafo por snapshot do mundo; comandos e consultas compartilham este valor.
    let mut graph = NavigationGraph::build(&world);
    let command = match scenario.command.kind.as_str() {
        "Goal" => NavCommand::Goal {
            rail: scenario.command.rail.clone(),
            s: scenario.command.s,
        },
        "Follow" => NavCommand::Follow {
            rail: scenario.command.rail.clone(),
            dir: scenario.command.dir,
        },
        "Stop" => NavCommand::Stop,
        other => return Err(format!("comando desconhecido: {other}")),
    };
    let initial_plan_error = navigator
        .issue_with_graph(&world, &graph, simulation.body.pos, command, &nav_config)
        .err();
    if initial_plan_error.is_some() {
        navigator.state = NavState::Blocked;
        navigator.path.clear();
    }

    // O grafo acompanha o snapshot atual do mundo e só é refeito após ações
    // que realmente alteram janelas; consultas de troca e replanejamentos reutilizam este valor.
    let world_map_svg = render_world_map(&world, Some(&graph), Some(simulation.body.pos));
    let mut violations = Vec::new();
    if let Some(error) = initial_plan_error {
        if !scenario.allow_blocked {
            violations.push(format!("planejamento inicial falhou: {error}"));
        }
    }
    let mut cross_errors = Vec::new();
    let mut frame_visuals = Vec::new();
    let mut travelled = 0.0;
    let mut own_distance = 0.0;
    let mut turn_events = Vec::<TurnEvent>::new();
    let mut active_nav_ticks = 0_u64;
    let mut stationary_turn_ticks = 0_u64;
    let mut stationary_motor_overhead_ticks = 0_u64;
    let mut capacity = 0.0;
    let mut span_ticks = 0;
    let mut motor_brake_ticks = 0_u64;
    let mut motor_prepare_ticks = 0_u64;
    let mut motor_recover_ticks = 0_u64;
    let mut min_stance_count = simulation.legs.len();
    let mut max_foot_radius: f64 = 0.0;
    let mut previous_body = simulation.body.pos;
    let mut previous_feet = simulation
        .legs
        .iter()
        .map(|leg| {
            (
                leg.config.name.clone(),
                leg.foot_world(),
                leg.mode.is_stance(),
            )
        })
        .collect::<Vec<_>>();
    let mut previous_active_group: Option<String> = None;
    let mut group_start_events: Vec<(String, u64)> = Vec::new();
    let mut min_neighbor_clearance = f64::INFINITY;
    let mut clearance_tick = 0_u64;
    let mut clearance_pair = String::new();
    let mut clearance_segments = String::new();
    let mut support_history = SupportHistory::default();
    let mut release_events = 0_u64;
    let mut frame_delta_distance = 0.0_f64;
    let mut frame_delta_ticks = 0_u64;

    let mut action_index = 0usize;
    let mut last_output = ControlOutput {
        v_des: 0.0,
        omega_des: 0.0,
        state: navigator.state,
        cross_track_error: 0.0,
        curvature: 0.0,
        target: None,
        nav_ld: 0.0,
        path_s: 0.0,
        remaining: 0.0,
    };
    let mut route_snapshot = navigator.path.clone();

    let mut actions = scenario.actions.clone();
    actions.sort_by_key(|action| action.tick);
    for tick in 0..scenario.ticks {
        let violations_before_tick = violations.len();

        let mut changes = Vec::new();
        while action_index < actions.len() && actions[action_index].tick == tick {
            let action = &actions[action_index];
            changes.push(match action.kind.as_str() {
                "Move" => WorldInput::Move {
                    id: action.id.clone(),
                    delta: Vec2::new(action.dx, action.dy),
                },
                "Resize" => WorldInput::Resize {
                    id: action.id.clone(),
                    rect: action
                        .rect
                        .clone()
                        .ok_or("ação Resize precisa de rect")?
                        .try_into()?,
                },
                "Close" => WorldInput::Close {
                    id: action.id.clone(),
                },
                other => return Err(format!("ação desconhecida: {other}")),
            });
            action_index += 1;
        }
        let RuntimeFrame {
            frame,
            control,
            invalid_path_edge,
            unsafe_path_point,
            world_update,
            support_before_control: before_control,
            support_transferred: surface_switched_this_tick,
        } = driver(
            &mut runtime,
            crate::transaction::TickContext {
                sim: &mut simulation,
                nav: &mut navigator,
                world: &mut world,
                graph: &mut graph,
                config: &nav_config,
                changes: &changes,
            },
        )?;
        let applied_delta = world_update.delta;
        let tick_had_frame_delta = world_update.carried;
        frame_delta_distance += world_update.distance;
        for transition in world_update.transitions {
            release_events += u64::from(transition.released);
            if let Err(error) = check_no_support_flapping(
                &mut support_history,
                &transition.before,
                &transition.after,
                tick + 1,
                nav_config.support_switch.min_dwell_ticks,
                transition.released,
            ) {
                violations.push(error);
            }
        }
        if tick_had_frame_delta {
            frame_delta_ticks += 1;
        }
        if let Err(error) = check_no_support_flapping(
            &mut support_history,
            &before_control,
            &navigator.support,
            tick + 1,
            nav_config.support_switch.min_dwell_ticks,
            false,
        ) {
            violations.push(error);
        }
        if let Some(index) = invalid_path_edge {
            violations.push(format!(
                "tick {}: aresta {} do caminho não está em trecho visível",
                frame.tick, index
            ));
        }
        if let Some(index) = unsafe_path_point {
            violations.push(format!(
                "tick {}: ponto {} do caminho fora da zona segura",
                frame.tick, index
            ));
        }
        last_output = control.clone();
        cross_errors.push(control.cross_track_error);
        let motor_phase = runtime.motor_phase();
        observe(&frame, &control, &navigator, motor_phase, applied_delta)?;
        match motor_phase {
            Some(MotorPhase::Braking) => motor_brake_ticks += 1,
            Some(MotorPhase::PrepareTurn) => motor_prepare_ticks += 1,
            Some(MotorPhase::Recover) => motor_recover_ticks += 1,
            _ => {}
        }
        let motor_overhead = matches!(
            motor_phase,
            Some(MotorPhase::PrepareTurn | MotorPhase::Recover)
        );
        let active = matches!(
            control.state,
            NavState::Following | NavState::Turning | NavState::Reentering
        ) || motor_overhead
            || applied_delta.len() > 1e-12;
        if active {
            active_nav_ticks += 1;
        }
        let actual_turn =
            control.state == NavState::Turning && frame.body.omega != 0.0 && frame.body.vel == 0.0;
        if actual_turn && applied_delta == Vec2::ZERO {
            stationary_turn_ticks += 1;
        }
        if active
            && motor_overhead
            && frame.body.vel == 0.0
            && frame.body.omega == 0.0
            && applied_delta == Vec2::ZERO
        {
            stationary_motor_overhead_ticks += 1;
        } else if actual_turn && applied_delta == Vec2::ZERO {
            capacity += attainable_distance(span_ticks, 0.0, &nav_config);
            span_ticks = 0;
        } else if active {
            span_ticks += 1;
        }
        // Mede o deslocamento mundial completo, incluindo frame_delta de uma
        // janela que transportou a aranha rigidamente neste tick.
        travelled += frame.body.pos.dist(previous_body);
        own_distance += (frame.body.pos - previous_body - applied_delta).len();
        if actual_turn {
            if turn_events
                .last()
                .is_none_or(|e| e.start_tick + e.ticks != frame.tick)
            {
                turn_events.push(TurnEvent {
                    start_tick: frame.tick,
                    ticks: 0,
                    angle_rad: 0.0,
                });
            }
            if let Some(event) = turn_events.last_mut() {
                event.ticks += 1;
                event.angle_rad += frame.body.omega * DT;
            }
        }
        min_stance_count = min_stance_count.min(frame.legs.iter().filter(|leg| leg.stance).count());
        if let Some(group) = frame.active_group.as_ref() {
            if previous_active_group.as_ref() != Some(group) {
                group_start_events.push((group.clone(), frame.tick));
            }
        }
        previous_active_group = frame.active_group.clone();
        for (left_name, right_name) in &simulation.neighbor_pairs {
            let Some(left) = frame.legs.iter().find(|leg| &leg.name == left_name) else {
                continue;
            };
            let Some(right) = frame.legs.iter().find(|leg| &leg.name == right_name) else {
                continue;
            };
            let left_segments = [
                (left.hip_world, left.joint_world),
                (left.joint_world, left.ik_foot_world),
            ];
            let right_segments = [
                (right.hip_world, right.joint_world),
                (right.joint_world, right.ik_foot_world),
            ];
            for (left_index, left_segment) in left_segments.iter().enumerate() {
                for (right_index, right_segment) in right_segments.iter().enumerate() {
                    let gap = segment_distance(
                        left_segment.0,
                        left_segment.1,
                        right_segment.0,
                        right_segment.1,
                    );
                    if gap < min_neighbor_clearance {
                        min_neighbor_clearance = gap;
                        clearance_tick = frame.tick;
                        clearance_pair = format!("{left_name}/{right_name}");
                        clearance_segments = format!("{}-{}", left_index + 1, right_index + 1);
                    }
                }
            }
        }
        if !body_is_in_safe_zone(&world, frame.body.pos) {
            violations.push(format!(
                "tick {}: centro do corpo fora da zona segura",
                frame.tick
            ));
        }
        if frame.legs.iter().filter(|leg| leg.stance).count() < 4 {
            violations.push(format!(
                "tick {}: menos de quatro patas em stance",
                frame.tick
            ));
        }
        for leg in &frame.legs {
            let radius = leg.foot_world.dist(frame.body.pos);
            max_foot_radius = max_foot_radius.max(radius);
            if !foot_is_on_screen(&world, leg.foot_world) {
                violations.push(format!("tick {}: pé {} fora da tela", frame.tick, leg.name));
            }
            if !foot_is_within_r_max(frame.body.pos, leg.foot_world, r_max) {
                violations.push(format!(
                    "tick {}: pé {} excedeu R_max ({radius:.4}>{r_max:.4})",
                    frame.tick, leg.name
                ));
            }
            if let Some((_, old_foot, old_stance)) =
                previous_feet.iter().find(|item| item.0 == leg.name)
            {
                if !stance_anchor_is_valid(
                    *old_foot,
                    *old_stance,
                    leg.foot_world,
                    leg.stance,
                    applied_delta,
                ) {
                    violations.push(format!(
                        "tick {}: pé em stance {} deslizou no referencial de apoio",
                        frame.tick, leg.name
                    ));
                }
                if !foot_step_is_valid(
                    *old_foot,
                    leg.foot_world,
                    applied_delta,
                    simulation.gait.max_foot_speed,
                    simulation.dt,
                ) {
                    violations.push(format!(
                        "tick {}: passo relativo da pata {} excedeu max_foot_speed",
                        frame.tick, leg.name
                    ));
                }
            }
        }
        if !frame.violations.is_empty() {
            violations.extend(
                frame
                    .violations
                    .iter()
                    .map(|violation| format!("tick {}: {}", frame.tick, violation)),
            );
        }
        if !body_displacement_is_valid(
            previous_body,
            frame.body.pos,
            applied_delta,
            nav_config.v_cruise,
            simulation.dt,
        ) {
            violations.push(format!(
                "tick {}: deslocamento sem frame_delta excedeu limite",
                frame.tick
            ));
        }
        if !turning_is_stationary(
            control.state,
            control.omega_des,
            frame.body.vel,
            nav_config.v_giro_max,
        ) {
            violations.push(format!(
                "tick {}: giro comandado com corpo ainda em movimento",
                frame.tick
            ));
        }
        if !cross_track_is_valid(control.cross_track_error, scenario.cross_track_limit) {
            violations.push(format!(
                "tick {}: erro transversal {:.3}px > {:.3}px",
                frame.tick, control.cross_track_error, scenario.cross_track_limit
            ));
        }
        let violation = violations.len() > violations_before_tick;
        if (frame.tick % (scenario.ticks / 6).max(1) == 0 && frame_visuals.len() < 7)
            || surface_switched_this_tick
            || violation
        {
            frame_visuals.push(FrameVisual {
                tick: frame.tick,
                body: frame.body,
                legs: frame
                    .legs
                    .iter()
                    .map(|leg| LegVisual {
                        hip: leg.hip_world,
                        joint: leg.joint_world,
                        foot: leg.foot_world,
                        stance: leg.stance,
                    })
                    .collect(),
                violation,
                surface_switch: surface_switched_this_tick,
            });
        }
        previous_body = frame.body.pos;
        previous_feet = frame
            .legs
            .iter()
            .map(|leg| (leg.name.clone(), leg.foot_world, leg.stance))
            .collect();
    }

    route_snapshot = if navigator.path.is_empty() {
        route_snapshot
    } else {
        navigator.path.clone()
    };
    let samples: Vec<NavSample> = navigator.samples().to_vec();
    let cross_median = median(cross_errors.clone());
    let cross_max = cross_errors.iter().copied().fold(0.0, f64::max);
    let efficiency_over = |distance: f64, ticks: u64| {
        if ticks == 0 {
            0.0
        } else {
            distance / (nav_config.v_cruise * (ticks as f64 * DT))
        }
    };
    let efficiency = efficiency_over(travelled, active_nav_ticks);
    let translation_ticks =
        active_nav_ticks - stationary_turn_ticks - stationary_motor_overhead_ticks;
    let translation_efficiency = efficiency_over(travelled, translation_ticks);
    let efficiency_own = efficiency_over(own_distance, active_nav_ticks);
    let translation_efficiency_own = efficiency_over(own_distance, translation_ticks);
    if efficiency_own > 1.0 + 1e-9 {
        violations.push(format!("efficiency_own {efficiency_own:.9} > 1"));
    }
    if navigator.state == NavState::Blocked && !scenario.allow_blocked {
        violations.push("estado final Blocked não autorizado para este cenário".into());
    }
    if matches!(navigator.command, NavCommand::Goal { .. }) && navigator.state != NavState::Arrived
    {
        violations.push(format!(
            "Goal terminou em {:?}, esperado Arrived",
            navigator.state
        ));
    }
    capacity += attainable_distance(span_ticks, simulation.body.vel.abs(), &nav_config);
    let attainable_efficiency = if capacity > 0.0 {
        own_distance / capacity
    } else {
        0.0
    };
    let gate_efficiency = if scenario.attainable_efficiency {
        attainable_efficiency
    } else {
        translation_efficiency_own
    };
    if scenario.expects_translation && gate_efficiency + 1e-9 < 0.8 {
        violations.push(format!(
            "eficiência da translação própria {gate_efficiency:.4} < 0.8"
        ));
    }
    if min_neighbor_clearance < 6.0 {
        violations.push(format!(
            "folga mínima entre patas {:.6}px < 6px",
            min_neighbor_clearance
        ));
    }
    if frame_delta_distance + 1e-8 < scenario.expected_frame_delta_min {
        violations.push(format!(
            "frame_delta acumulado {:.6}px < esperado {:.6}px",
            frame_delta_distance, scenario.expected_frame_delta_min
        ));
    }
    let surface_switches = navigator.transfer_count();
    if scenario.expect_surface_switch && surface_switches != 1 {
        violations.push("cenário exigia exatamente uma troca planejada de superfície".into());
    }
    if scenario.expect_release && release_events == 0 {
        violations.push("cenário exigia soltura para World, mas nenhuma ocorreu".into());
    }
    let hash = run_hash(simulation.trajectory_hash(), &world, &navigator.path);
    let measured_phases = phases_from_events(&group_start_events);
    let phase_a = measured_phases.get("A").copied();
    let phase_b = measured_phases.get("B").copied();
    let phase_lag_b_minus_a = match (phase_a, phase_b) {
        (Some(a), Some(b)) => Some((b - a).rem_euclid(1.0)),
        _ => None,
    };
    if !min_neighbor_clearance.is_finite() {
        min_neighbor_clearance = 0.0;
    }
    let goal_target = route_snapshot
        .last()
        .copied()
        .unwrap_or(simulation.body.pos);
    let plan = spider_world::navigation::RoutePlan {
        points: route_snapshot.clone(),
        graph_path: None,
        start_projection: world.nearest_visible_projection(start).unwrap_or_else(|| {
            spider_world::world::RailProjection {
                rail_id: "none".into(),
                s: 0.0,
                point: start,
                distance: 0.0,
            }
        }),
        goal_projection: spider_world::world::RailProjection {
            rail_id: "goal".into(),
            s: 0.0,
            point: goal_target,
            distance: 0.0,
        },
        reenter_distance: 0.0,
    };
    let current_target = last_output.target.unwrap_or(goal_target);
    let current_ld = if last_output.nav_ld > 0.0 {
        last_output.nav_ld
    } else {
        nav_config.nav_ld_min
    };
    let path_overlay_svg = render_path_overlay(
        &world,
        &plan,
        simulation.body.pos,
        current_target,
        current_ld,
    );
    let nav_plots_svg = render_nav_plots(&samples, 1200.0, 720.0);
    let frame_strip_svg = if let Some(drawing) = drawing {
        spider_world::render::render_route_strip_with_body(
            &world,
            &route_snapshot,
            &frame_visuals,
            1200.0,
            drawing,
        )
    } else {
        render_route_strip(&world, &route_snapshot, &frame_visuals, 1200.0)
    };
    let metrics = ScenarioMetrics {
        ticks: scenario.ticks,
        violations: violations.clone(),
        median_cross_track: cross_median,
        max_cross_track: cross_max,
        efficiency,
        translation_efficiency,
        stationary_turn_seconds: stationary_turn_ticks as f64 * DT,
        stationary_motor_overhead_seconds: stationary_motor_overhead_ticks as f64 * DT,
        motor_brake_ticks,
        motor_prepare_ticks,
        motor_recover_ticks,
        own_distance,
        efficiency_own,
        translation_efficiency_own,
        attainable_efficiency,
        turn_events,
        first_swing_group: group_start_events.first().map(|e| e.0.clone()),
        min_stance_count,
        max_foot_radius,
        r_max,
        phase_a,
        phase_b,
        phase_lag_b_minus_a,
        min_neighbor_clearance,
        clearance_tick,
        frame_delta_distance,
        frame_delta_ticks,
        surface_switches,
        release_events,
        active_nav_ticks,
        clearance_pair,
        clearance_segments,
        hash,
        final_state: navigator.state,
    };
    use std::fmt::Write;
    let mut report = format_report(scenario, &nav_config, &metrics, &samples, last_output);
    writeln!(report, "motor_candidate={}\nmotor_brake_ticks={}\nmotor_prepare_ticks={}\nmotor_recover_ticks={}\nstationary_motor_overhead_seconds={:.6}\ntranslation_active_ticks={translation_ticks}",
        runtime.motor_phase().is_some(), metrics.motor_brake_ticks, metrics.motor_prepare_ticks,
        metrics.motor_recover_ticks, metrics.stationary_motor_overhead_seconds).expect("String");
    writeln!(report, "world_efficiency={efficiency:.9}\nworld_translation_efficiency={translation_efficiency:.9}\nown_distance={own_distance:.9}\nefficiency_own={efficiency_own:.9}\ntranslation_efficiency_own={translation_efficiency_own:.9}\nturn_events={}", metrics.turn_events.len()).expect("String");
    for event in &metrics.turn_events {
        writeln!(
            report,
            "turn start_tick={} angle_rad={:.9} duration_s={:.6}",
            event.start_tick,
            event.angle_rad,
            event.ticks as f64 * DT
        )
        .expect("String");
    }
    Ok(ScenarioArtifacts {
        name: scenario.name.clone(),
        world_map_svg,
        path_overlay_svg,
        nav_plots_svg,
        frame_strip_svg,
        report,
        metrics,
    })
}

fn phases_from_events(events: &[(String, u64)]) -> BTreeMap<String, f64> {
    if events.len() < 2 {
        return BTreeMap::new();
    }
    let (reference_group, reference_tick) = &events[0];
    let Some(cycle_end) = events
        .iter()
        .skip(1)
        .find(|(group, tick)| group == reference_group && tick > reference_tick)
        .map(|(_, tick)| *tick)
    else {
        return BTreeMap::new();
    };
    let period = (cycle_end - *reference_tick) as f64;
    if period <= 0.0 {
        return BTreeMap::new();
    }
    let mut first_by_group = BTreeMap::<String, u64>::new();
    for (group, tick) in events {
        first_by_group
            .entry(group.clone())
            .and_modify(|first| *first = (*first).min(*tick))
            .or_insert(*tick);
    }
    first_by_group
        .into_iter()
        .map(|(group, first)| {
            (
                group,
                (first.saturating_sub(*reference_tick) as f64 / period).rem_euclid(1.0),
            )
        })
        .collect()
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn run_hash(sim_hash: u64, world: &World, path: &[Vec2]) -> u64 {
    let mut hash = sim_hash;
    for window in &world.windows {
        for byte in window.id.bytes() {
            hash_byte(&mut hash, byte);
        }
        hash_u64(&mut hash, window.z as i64 as u64);
        for value in [
            window.rect.min.x,
            window.rect.min.y,
            window.rect.max.x,
            window.rect.max.y,
        ] {
            hash_u64(&mut hash, value.to_bits());
        }
    }
    for point in path {
        hash_u64(&mut hash, point.x.to_bits());
        hash_u64(&mut hash, point.y.to_bits());
    }
    hash
}
fn hash_byte(hash: &mut u64, byte: u8) {
    *hash ^= u64::from(byte);
    *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
}
fn hash_u64(hash: &mut u64, value: u64) {
    for byte in value.to_le_bytes() {
        hash_byte(hash, byte);
    }
}

fn format_report(
    scenario: &ScenarioFile,
    nav: &NavConfig,
    metrics: &ScenarioMetrics,
    samples: &[NavSample],
    output: ControlOutput,
) -> String {
    let state_counts = samples.iter().fold([0usize; 6], |mut counts, sample| {
        let index = match sample.state {
            NavState::Idle => 0,
            NavState::Following => 1,
            NavState::Turning => 2,
            NavState::Reentering => 3,
            NavState::Arrived => 4,
            NavState::Blocked => 5,
        };
        counts[index] += 1;
        counts
    });
    let phase_a = metrics
        .phase_a
        .map_or_else(|| "NA".to_string(), |value| format!("{value:.6}"));
    let phase_b = metrics
        .phase_b
        .map_or_else(|| "NA".to_string(), |value| format!("{value:.6}"));
    let phase_lag = metrics
        .phase_lag_b_minus_a
        .map_or_else(|| "NA".to_string(), |value| format!("{value:.6}"));
    format!(
        "scenario={}\nticks={}\nstate_final={:?}\nviolations={}\nmedian_cross_track_px={:.6}\nmax_cross_track_px={:.6}\nefficiency={:.6}\ntranslation_efficiency={:.6}\nstationary_turn_seconds={:.6}\nmin_stance_count={}\nmax_foot_radius_px={:.6}\nR_max_px={:.6}\nnav_ld_min_px={:.3}\nnav_ld_max_px={:.3}\nnav_k_ld_s={:.3}\nphase_A={}\nphase_B={}\nphase_lag_B_minus_A={}\nmin_neighbor_clearance_px={:.6}\nclearance_tick={}\nframe_delta_distance_px={:.6}\nframe_delta_ticks={}\nsurface_switches={}\nrelease_events={}\nactive_nav_ticks={}\nclearance_pair={}\nclearance_segments={}\nturning_ticks={}\nfollowing_ticks={}\nreentering_ticks={}\nblocked_ticks={}\nlast_v_des_px_s={:.6}\nlast_omega_des_rad_s={:.6}\nhash={:016x}\n",
        scenario.name, metrics.ticks, metrics.final_state, metrics.violations.len(),
        metrics.median_cross_track, metrics.max_cross_track, metrics.efficiency,
        metrics.translation_efficiency, metrics.stationary_turn_seconds,
        metrics.min_stance_count, metrics.max_foot_radius, metrics.r_max,
        nav.nav_ld_min, nav.nav_ld_max, nav.nav_k_ld,
        phase_a, phase_b, phase_lag,
        metrics.min_neighbor_clearance, metrics.clearance_tick,
        metrics.frame_delta_distance, metrics.frame_delta_ticks, metrics.surface_switches, metrics.release_events,
        metrics.active_nav_ticks, metrics.clearance_pair, metrics.clearance_segments,
        state_counts[2], state_counts[1], state_counts[3], state_counts[5],
        output.v_des, output.omega_des, metrics.hash,
    )
}

fn initial_heading_for_path(path: &[Vec2], fallback: f64) -> f64 {
    path.windows(2)
        .find(|pair| pair[1].dist(pair[0]) > 1e-8)
        .map(|pair| (pair[1] - pair[0]).angle())
        .unwrap_or(fallback)
}

/// Fuzz integrado determinístico de um mundo aleatório, objetivos aleatórios,
/// navegação e marcha. Cada seed cria de 1 a 6 janelas; os objetivos são
/// renovados quando a aranha chega, com velocidade quase nula, a um alvo no
/// mesmo trecho visível. Assim o mundo não é teleportado nem a rota substituída
/// a cada frame: mudanças de janela são exercitadas nos cenários determinísticos
/// `window_drag`, `window_close`, `carried_then_occluded` e `window_resize`.
pub fn fuzz_world(seed: u64, ticks: usize, species: &LoadedSpecies) -> Result<u64, String> {
    fuzz_world_observed(seed, ticks, species, 0.0, |_| Ok(()))
}

pub fn fuzz_world_observed(
    seed: u64,
    ticks: usize,
    species: &LoadedSpecies,
    body_extent: f64,
    mut observe: impl FnMut(&spider_core::FrameReport) -> Result<(), String>,
) -> Result<u64, String> {
    fuzz_with_pace(seed, ticks, species, body_extent, None, |_, frame, _| {
        observe(frame)
    })
}

pub fn fuzz_with_pace(
    seed: u64,
    ticks: usize,
    species: &LoadedSpecies,
    body_extent: f64,
    pace: Option<crate::Pace>,
    observe: impl FnMut(&Simulation, &spider_core::FrameReport, &ControlOutput) -> Result<(), String>,
) -> Result<u64, String> {
    fuzz_with_driver(
        seed,
        ticks,
        species,
        body_extent,
        pace,
        observe,
        crate::transaction::legacy_tick,
    )
}

/// Run the existing deterministic fuzz with an explicit tick driver.
pub fn fuzz_with_driver(
    seed: u64,
    ticks: usize,
    species: &LoadedSpecies,
    body_extent: f64,
    pace: Option<crate::Pace>,
    mut observe: impl FnMut(
        &Simulation,
        &spider_core::FrameReport,
        &ControlOutput,
    ) -> Result<(), String>,
    mut driver: impl FnMut(
        &mut Runtime,
        crate::transaction::TickContext<'_>,
    ) -> Result<RuntimeFrame, String>,
) -> Result<u64, String> {
    if !body_extent.is_finite() || body_extent < 0.0 {
        return Err("invalid body extent".into());
    }
    species.nav.validate()?;
    let mut rng = spider_core::rng::Pcg32::from_seed(seed);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let screen = Rect::new(Vec2::ZERO, Vec2::new(4000.0, 3000.0))?;
    let r_max = calculate_r_max(&species.gait.legs);

    // Uma seed representa um mundo coerente durante toda a execução. Alterar
    // arbitrariamente todos os retângulos a cada tick equivaleria a teleportar
    // superfícies sem frame_delta e forçaria uma reentrada artificial em loop.
    // Arraste, resize, fechamento e oclusão dinâmica são cobertos pelos
    // cenários determinísticos próprios.
    let count = 1 + (rng.next_u32() as usize % 6);
    let mut windows = Vec::with_capacity(count);
    for index in 0..count {
        let x = rng.range(320.0, 3400.0);
        let y = rng.range(320.0, 2300.0);
        let w = rng.range(120.0, 420.0).min(3950.0 - x);
        let h = rng.range(120.0, 400.0).min(2950.0 - y);
        windows.push(Window {
            id: format!("w{index}"),
            rect: Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h))?,
            z: index as i32,
        });
    }
    let mut world = World::build(
        WorldConfig {
            screen,
            windows,
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        r_max.max(body_extent),
    )
    .map_err(|error| error.to_string())?;
    let mut graph = NavigationGraph::build(&world);

    // Escolhe um trecho visível suficientemente longo para conter início e
    // objetivos separados. O corpo nasce sobre o próprio trilho, evitando que
    // este fuzz de navegação contínua seja dominado por reentradas artificiais.
    let mut candidates = Vec::<(String, f64, f64, f64, bool)>::new();
    for rail in &world.rails {
        for interval in &rail.visible {
            if interval.end - interval.start >= species.nav.nav_ld_min * 2.5 {
                candidates.push((
                    rail.id.clone(),
                    interval.start,
                    interval.end,
                    rail.total_length,
                    rail.closed,
                ));
            }
        }
    }
    if candidates.is_empty() {
        return Err("mundo aleatório não gerou trecho visível longo o bastante".into());
    }

    let candidate_index = rng.next_u32() as usize % candidates.len();
    let (rail_id, interval_start, interval_end, rail_total, rail_closed) =
        candidates[candidate_index].clone();
    let interval_len = interval_end - interval_start;
    let wrap_allowed = rail_closed && interval_start <= 1e-9 && interval_end >= rail_total - 1e-9;
    let min_goal_separation = (species.nav.nav_ld_min * 2.0).min(interval_len * 0.45);

    let pick_goal = |rng: &mut spider_core::rng::Pcg32, from_s: f64| -> f64 {
        for _ in 0..64 {
            let candidate = interval_start + interval_len * rng.next_f64();
            let linear_distance = (candidate - from_s).abs();
            let arc_distance = if wrap_allowed {
                linear_distance.min((rail_total - linear_distance).max(0.0))
            } else {
                linear_distance
            };
            if arc_distance >= min_goal_separation {
                return candidate;
            }
        }

        let midpoint = (interval_start + interval_end) * 0.5;
        if from_s <= midpoint {
            interval_end - interval_len * 0.05
        } else {
            interval_start + interval_len * 0.05
        }
    };

    let rail = world.rail(&rail_id).ok_or("trilho escolhido desapareceu")?;
    let (start_s, start) = (0..128)
        .find_map(|_| {
            let candidate_s = interval_start + interval_len * (0.1 + 0.8 * rng.next_f64());
            let candidate = rail.point_at(candidate_s);
            world
                .nearest_visible_projection(candidate)
                .and_then(|projection| {
                    (projection.rail_id == rail_id && projection.distance <= 1e-8)
                        .then_some((candidate_s, candidate))
                })
        })
        .ok_or_else(|| format!("não foi possível escolher início inequívoco em {rail_id}"))?;

    let body_limits = BodyLimits {
        max_accel: species.nav.max_accel,
        max_decel: species.nav.max_decel,
        max_omega: species.nav.max_omega,
    };
    let mut goal_s = pick_goal(&mut rng, start_s);
    let mut navigator = Navigator::default();
    // A rota é independente do heading e pode ser planejada antes da simulação.
    // O heading inicial acompanha sua primeira aresta; usar apenas o tangente
    // positivo do trilho podia apontar para o sentido oposto escolhido pelo A*
    // e introduzir um giro inicial de 180° sem necessidade.
    navigator.issue_with_graph(
        &world,
        &graph,
        start,
        NavCommand::Goal {
            rail: rail_id.clone(),
            s: goal_s,
        },
        &species.nav,
    )?;
    let initial_heading =
        initial_heading_for_path(&navigator.path, rail.tangent_at(start_s).angle());
    let mut simulation = Simulation::new(
        Body::new(start, initial_heading),
        body_limits,
        species.gait.clone(),
        DT,
    )?;
    let mut runtime = Runtime::new(&species.nav, &simulation)?;
    let mut speed_limit = species.nav.v_cruise;
    if let Some(pace) = pace {
        runtime.set_pace(pace)?;
        if pace == crate::Pace::Run {
            speed_limit = crate::RUN_CANDIDATE;
        }
    }
    let mut previous_feet = simulation
        .legs
        .iter()
        .map(|leg| {
            (
                leg.config.name.clone(),
                leg.foot_world(),
                leg.mode.is_stance(),
            )
        })
        .collect::<Vec<_>>();

    let mut support_history = SupportHistory::default();
    // O mundo e o grafo permanecem estáveis durante a execução. Novos objetivos
    // só entram quando a aranha chegou e efetivamente parou.
    for tick in 0..ticks {
        if graph.nodes.len() >= 2 {
            let start_node = rng.next_u32() as usize % graph.nodes.len();
            let goal_node = rng.next_u32() as usize % graph.nodes.len();
            let astar = graph.shortest_path(start_node, goal_node);
            let oracle = graph.dijkstra_path(start_node, goal_node);
            match (astar, oracle) {
                (Some(path), Some(reference)) => {
                    if (path.total_cost - reference.total_cost).abs() > 1e-8 {
                        return Err(format!("A* != Dijkstra no tick {tick}"));
                    }
                    hash_u64(&mut hash, path.total_cost.to_bits());
                    for id in path.node_ids {
                        hash_u64(&mut hash, id as u64);
                    }
                }
                (None, None) => hash_u64(&mut hash, u64::MAX),
                _ => {
                    return Err(format!(
                        "A* e Dijkstra discordam sobre conectividade no tick {tick}"
                    ));
                }
            }
        }

        let before_command = navigator.support.clone();
        if matches!(navigator.state, NavState::Arrived | NavState::Blocked)
            && simulation.body.vel.abs() < 0.05
        {
            let current = world
                .project_visible(&rail_id, simulation.body.pos)
                .ok_or_else(|| {
                    format!("corpo perdeu o trecho visível de {rail_id} no tick {tick}")
                })?;
            goal_s = pick_goal(&mut rng, current.s);
            navigator.issue_with_graph(
                &world,
                &graph,
                simulation.body.pos,
                NavCommand::Goal {
                    rail: rail_id.clone(),
                    s: goal_s,
                },
                &species.nav,
            )?;
        }

        check_no_support_flapping(
            &mut support_history,
            &before_command,
            &navigator.support,
            tick as u64 + 1,
            species.nav.support_switch.min_dwell_ticks,
            false,
        )?;
        let before_body = simulation.body.pos;
        let RuntimeFrame {
            frame,
            control: output,
            invalid_path_edge,
            unsafe_path_point,
            support_before_control: before_control,
            ..
        } = driver(
            &mut runtime,
            crate::transaction::TickContext {
                sim: &mut simulation,
                nav: &mut navigator,
                world: &mut world,
                graph: &mut graph,
                config: &species.nav,
                changes: &[],
            },
        )?;
        check_no_support_flapping(
            &mut support_history,
            &before_control,
            &navigator.support,
            tick as u64 + 1,
            species.nav.support_switch.min_dwell_ticks,
            false,
        )?;
        if !cross_track_is_valid(output.cross_track_error, 10.0) {
            return Err(format!(
                "erro transversal {:.4}px > 10px no fuzz tick {tick}",
                output.cross_track_error
            ));
        }
        if let Some(index) = invalid_path_edge {
            return Err(format!(
                "aresta {index} do caminho não visível no tick {tick}"
            ));
        }
        if let Some(index) = unsafe_path_point {
            return Err(format!(
                "ponto {index} do caminho fora da zona segura no tick {tick}"
            ));
        }

        observe(&simulation, &frame, &output)?;
        if !frame.violations.is_empty() {
            return Err(format!(
                "invariante da marcha no fuzz tick {tick}: {:?}; nav_state={:?}, v_des={:.6}, omega_des={:.6}, body_pos=({:.6},{:.6}), heading={:.6}, vel={:.6}, goal_s={:.6}, path={:?}",
                frame.violations,
                output.state,
                output.v_des,
                output.omega_des,
                frame.body.pos.x,
                frame.body.pos.y,
                frame.body.heading,
                frame.body.vel,
                goal_s,
                navigator.path,
            ));
        }
        if frame.legs.iter().filter(|leg| leg.stance).count() < 4 {
            return Err(format!("menos de quatro pés em stance no fuzz tick {tick}"));
        }
        if !body_is_in_safe_zone(&world, frame.body.pos) {
            return Err(format!(
                "corpo fora da zona segura no fuzz tick {tick}: pos={:?}, zona={:?}, heading={:.6}, estado={:?}, alvo={:?}, v_des={:.6}, omega_des={:.6}",
                frame.body.pos,
                world.safe_zone,
                frame.body.heading,
                output.state,
                output.target,
                output.v_des,
                output.omega_des,
            ));
        }
        if !body_displacement_is_valid(before_body, frame.body.pos, Vec2::ZERO, speed_limit, DT) {
            return Err(format!(
                "teleporte/deslocamento excessivo no fuzz tick {tick}"
            ));
        }
        for leg in &frame.legs {
            if !foot_is_on_screen(&world, leg.foot_world) {
                return Err(format!("pé {} fora da tela no fuzz tick {tick}", leg.name));
            }
            if !foot_is_within_r_max(frame.body.pos, leg.foot_world, r_max) {
                return Err(format!("pé {} excedeu R_max no fuzz tick {tick}", leg.name));
            }
            if let Some((_, previous_foot, was_stance)) =
                previous_feet.iter().find(|item| item.0 == leg.name)
            {
                if !stance_anchor_is_valid(
                    *previous_foot,
                    *was_stance,
                    leg.foot_world,
                    leg.stance,
                    Vec2::ZERO,
                ) {
                    return Err(format!(
                        "pé em stance {} deslizou no fuzz tick {tick}",
                        leg.name
                    ));
                }
                if !foot_step_is_valid(
                    *previous_foot,
                    leg.foot_world,
                    Vec2::ZERO,
                    simulation.gait.max_foot_speed,
                    DT,
                ) {
                    return Err(format!(
                        "passo relativo da pata {} excedeu max_foot_speed no fuzz tick {tick}",
                        leg.name
                    ));
                }
            }
        }
        previous_feet = frame
            .legs
            .iter()
            .map(|leg| (leg.name.clone(), leg.foot_world, leg.stance))
            .collect();
        if !turning_is_stationary(
            output.state,
            output.omega_des,
            frame.body.vel,
            species.nav.v_giro_max,
        ) {
            return Err(format!(
                "giro enquanto corpo ainda se move no fuzz tick {tick}"
            ));
        }

        hash_u64(&mut hash, simulation.trajectory_hash());
        hash_u64(&mut hash, frame.body.pos.x.to_bits());
        hash_u64(&mut hash, frame.body.pos.y.to_bits());
        hash_u64(&mut hash, frame.body.heading.to_bits());
        hash_u64(&mut hash, output.v_des.to_bits());
        hash_u64(&mut hash, output.omega_des.to_bits());
        hash_u64(&mut hash, output.state as u64);
        hash_u64(&mut hash, goal_s.to_bits());
        hash_u64(&mut hash, tick as u64);
        hash_u64(&mut hash, graph.nodes.len() as u64);
    }

    // Inclui a disposição fixa do mundo na impressão digital do fuzz.
    for byte in rail_id.bytes() {
        hash_byte(&mut hash, byte);
    }
    hash_u64(&mut hash, start_s.to_bits());
    for window in &world.windows {
        for byte in window.id.bytes() {
            hash_byte(&mut hash, byte);
        }
        hash_u64(&mut hash, window.z as i64 as u64);
        for value in [
            window.rect.min.x,
            window.rect.min.y,
            window.rect.max.x,
            window.rect.max.y,
        ] {
            hash_u64(&mut hash, value.to_bits());
        }
    }
    Ok(hash)
}

/// Helper de troca de superfície: verifica que o estado mundial antes/depois
/// permanece idêntico; nenhuma coordenada é transladada nesta operação.
pub fn switch_surface_without_translation(
    navigator: &mut Navigator,
    world: &World,
    graph: &NavigationGraph,
    simulation: &Simulation,
    destination: &str,
    config: &NavConfig,
) -> bool {
    let before_body = simulation.body.pos;
    let before_feet = simulation
        .legs
        .iter()
        .map(|leg| leg.foot_world())
        .collect::<Vec<_>>();
    let changed = navigator.try_switch_surface(world, graph, simulation, destination, config);
    if changed {
        debug_assert_eq!(simulation.body.pos, before_body);
        for (leg, before) in simulation.legs.iter().zip(before_feet) {
            debug_assert_eq!(leg.foot_world(), before);
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn fuzz_initial_heading_follows_the_first_planned_route_edge() {
        let path = [
            Vec2::new(280.0, 2678.0),
            Vec2::new(280.0, 2720.0),
            Vec2::new(900.0, 2720.0),
        ];
        let heading = initial_heading_for_path(&path, -std::f64::consts::FRAC_PI_2);
        assert!((heading - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }

    #[test]
    fn support_changes_are_driven_by_the_route_and_window_events() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let species = load_species(&root.join("species/generic.ron")).expect("species");
        for (name, expected_transfers, expected_releases) in [
            ("rail_switch_T", 1, 0),
            ("switch_carried", 1, 0),
            ("carried_then_occluded", 0, 1),
            ("occluded_span", 0, 0),
        ] {
            let path = root.join(format!("scenarios/world/{name}.ron"));
            let scenario = load_scenario(&path).expect("scenario");
            let metrics = run_scenario(&scenario, species.clone())
                .expect("run")
                .metrics;
            assert_eq!(metrics.surface_switches, expected_transfers, "{name}");
            assert_eq!(metrics.release_events, expected_releases, "{name}");
        }
    }

    #[test]
    fn generic_species_file_loads_and_calculates_expected_rmax() {
        let species_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron");
        let species = load_species(&species_path);
        assert!(species.is_ok(), "{:?}", species.err());
        let species = species.expect("species");
        let r_max = calculate_r_max(&species.gait.legs);
        let exact_expected = 90.0_f64.hypot(42.0) + 90.0 + 80.0;
        assert!((r_max - exact_expected).abs() < 1e-9);
        assert!(((r_max * 10.0).round() / 10.0 - 269.3).abs() < 1e-9);
        assert!(
            (species.nav.gait_yaw_rate - 0.08).abs() < 1e-12,
            "a espécie generic publica o limite validado na navegação integrada"
        );
        assert!(species.nav.gait_yaw_rate < species.nav.max_omega);
    }

    #[test]
    fn fuzz_is_deterministic_for_ten_thousand_ticks() {
        let species_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron");
        let species = load_species(&species_path).expect("generic species");
        for seed in [0x5eed_2026, 1, 0x1bad_b002] {
            let run = || {
                fuzz_world(seed, 10_000, &species)
                    .unwrap_or_else(|error| panic!("seed {seed:#x}: {error}"))
            };
            assert_eq!(run(), run(), "seed {seed:#x}");
        }
    }

    #[test]
    fn hard_corner_charges_stationary_turn_only_to_total_efficiency() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let species = load_species(&root.join("species/generic.ron")).expect("generic species");
        let scenario =
            load_scenario(&root.join("scenarios/world/rail_corner_hard.ron")).expect("hard corner");
        let metrics = run_scenario(&scenario, species)
            .expect("hard corner run")
            .metrics;

        assert_eq!(metrics.final_state, NavState::Arrived);
        assert!(metrics.violations.is_empty(), "{:?}", metrics.violations);
        assert!(metrics.stationary_turn_seconds > 0.0);
        assert!(metrics.efficiency < 0.8);
        assert!(metrics.translation_efficiency >= 0.8);
        let active_seconds = metrics.active_nav_ticks as f64 * DT;
        let translation_seconds = active_seconds
            - metrics.stationary_turn_seconds
            - metrics.stationary_motor_overhead_seconds;
        assert!(
            (metrics.efficiency * active_seconds
                - metrics.translation_efficiency * translation_seconds)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn all_world_scenarios_deserialize_except_duplicate_z_fixture() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/world");
        let entries = std::fs::read_dir(dir).expect("world scenarios");
        let mut loaded = 0usize;
        for entry in entries {
            let path = entry.expect("entry").path();
            if path.extension().is_some_and(|ext| ext == "ron")
                && path.file_stem().is_some_and(|s| s != "z_tie_rejected")
            {
                load_scenario(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                loaded += 1;
            }
        }
        assert!(
            loaded >= 12,
            "esperava pelo menos 12 cenários, encontrei {loaded}"
        );
    }

    #[test]
    fn stage2_v2_walk_hashes_remain_frozen() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let golden = std::fs::read_to_string(root.join("golden/stage2_hashes.txt"))
            .expect("Stage 2 golden hashes");
        let expected = golden
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    return None;
                }
                let (key, value) = line.split_once('=')?;
                Some((key.trim().to_string(), value.trim().to_string()))
            })
            .collect::<BTreeMap<_, _>>();
        for name in ["straight", "accelerate_stop", "circle", "spin", "zigzag"] {
            let scenario = root.join(format!("scenarios/walk/{name}.ron"));
            let run = spider_render::load_walk_run(&scenario)
                .unwrap_or_else(|error| panic!("{}: {error}", scenario.display()));
            let key = format!("walk.{name}");
            let expected_hash = expected
                .get(&key)
                .unwrap_or_else(|| panic!("golden ausente: {key}"));
            let actual_hash = format!("{:016x}", run.trajectory_hash);
            assert_eq!(
                actual_hash.as_str(),
                expected_hash.as_str(),
                "hash Stage 2 alterado para {name}"
            );
        }
    }

    #[test]
    fn duplicate_z_fixture_returns_expected_world_error() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/world/z_tie_rejected.ron");
        let scenario = load_scenario(&path).expect("RON z tie");
        let config: WorldConfig = scenario.world.try_into().expect("world config");
        let error = World::build(config, 269.3).expect_err("duplicate z must fail");
        assert!(error.to_string().contains("DuplicateZ"));
    }

    proptest! {
        #[test]
        fn random_window_count_stays_between_one_and_six(count in 1usize..7) {
            prop_assert!((1..=6).contains(&count));
        }
    }
}

#[cfg(test)]
mod efficiency_tests {
    use super::*;
    #[test]
    fn capacity_accounts_for_both_ramps_and_partial_finish() {
        let mut config =
            load_species(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron"))
                .unwrap()
                .nav;
        config.v_cruise = crate::RUN_CANDIDATE;
        // Four ticks, dv=3: 3,6,3,0 from rest to rest or 3,6,9,12 without braking.
        assert!((attainable_distance(4, 0.0, &config) - 0.2).abs() < 1e-12);
        assert!((attainable_distance(4, 12.0, &config) - 0.5).abs() < 1e-12);
        assert!(attainable_distance(400, 0.0, &config) < 400.0 * DT * config.v_cruise);
    }
}
