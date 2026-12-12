//! Planejador de rota, Pure Pursuit clássico e transporte entre referenciais.
use spider_core::{Body, Simulation, Vec2};

use crate::geometry::wrap_pi;
use crate::graph::{GraphPath, NavigationGraph, RailPosition};
use crate::world::{RailProjection, SurfaceRef, WindowChange, World};

const EPS: f64 = 1e-9;
const PATH_POINT_EPS: f64 = 1e-8;
const SCREEN_STEERING_INSET: f64 = 2.0;
const CORNER_ALIGNMENT: f64 = 5.0_f64.to_radians();
// Navigation waypoint capture, not an IK or invariant tolerance. The screen
// inset deliberately retains the previous boundary-corner policy.
const INTERIOR_CORNER_CAPTURE_PX: f64 = 0.05;

fn inside_steering_inset(world: &World, point: Vec2) -> bool {
    world.safe_zone.inset(SCREEN_STEERING_INSET).is_ok_and(|r| {
        point.x >= r.min.x && point.x <= r.max.x && point.y >= r.min.y && point.y <= r.max.y
    })
}

fn turn_speed_threshold(config: &NavConfig) -> f64 {
    config.motor.as_ref().map_or(config.v_giro_max, |_| 1e-8)
}

fn turn_alignment(config: &NavConfig, legacy: f64) -> f64 {
    config
        .motor
        .as_ref()
        .map_or(legacy, |motor| motor.alignment_tolerance_rad)
}

fn turning_omega(error: f64, vel: f64, config: &NavConfig, dt: f64) -> f64 {
    if let Some(motor) = &config.motor {
        // Use the prepared stationary envelope only; do not modify YawTable.
        return if vel.abs() < turn_speed_threshold(config) {
            (error / dt).clamp(-motor.max_stationary_omega, motor.max_stationary_omega)
        } else {
            0.0
        };
    }
    if vel.abs() < config.v_giro_max {
        let limit = config
            .yaw_table
            .as_ref()
            .map_or(config.gait_yaw_rate, |table| table.stationary(error));
        error.clamp(-limit, limit)
    } else {
        0.0
    }
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct SupportSwitchConfig {
    pub exit_radius_factor: f64,
    pub min_dwell_ticks: u64,
}

impl Default for SupportSwitchConfig {
    fn default() -> Self {
        ron::from_str(include_str!("../../../species/navigation/support.ron"))
            .expect("configuração de suporte distribuída com spider-world")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NavConfig {
    pub v_cruise: f64,
    pub nav_ld_min: f64,
    pub nav_ld_max: f64,
    pub nav_k_ld: f64,
    pub vertex_turn_angle: f64,
    pub vertex_tol: f64,
    pub turn_stop_angle: f64,
    pub turn_resume_angle: f64,
    pub goal_tolerance: f64,
    pub attach_dist: f64,
    pub support_switch: SupportSwitchConfig,
    pub max_frame_speed: f64,
    pub max_accel: f64,
    pub max_decel: Option<f64>,
    /// Teto angular do corpo, em rad/s. O giro no lugar não usa este valor como comando.
    pub max_omega: f64,
    /// Limite de guinada da marcha, em rad/s.
    pub gait_yaw_rate: f64,
    pub yaw_table: Option<crate::yaw::YawTable>,
    pub v_giro_max: f64,
    pub motor: Option<crate::motor::MotorConfig>,
}

/// A2.3 generic moving probe at 200 u/s, all required entries.
pub const RUN_ACCEL_SAFE: f64 = 180.0;

const BRAKE_FRACTION: f64 = 0.8;

impl NavConfig {
    #[must_use]
    pub fn deceleration(&self) -> f64 {
        self.max_decel.unwrap_or(self.max_accel)
    }

    pub fn validate(&self) -> Result<(), String> {
        if let Some(motor) = &self.motor {
            motor.validate(self.max_omega)?;
            if self.max_accel > RUN_ACCEL_SAFE {
                return Err("max_accel excede accel_safe da corrida".into());
            }
        }
        if let Some(table) = &self.yaw_table {
            table.validate(self.max_omega, self.v_cruise)?;
        }
        let positives = [
            self.v_cruise,
            self.nav_ld_min,
            self.nav_ld_max,
            self.nav_k_ld,
            self.vertex_tol,
            self.goal_tolerance,
            self.attach_dist,
            self.max_frame_speed,
            self.max_accel,
            self.deceleration(),
            self.max_omega,
            self.gait_yaw_rate,
            self.v_giro_max,
        ];
        if positives
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        {
            return Err("NavConfig contém parâmetro positivo inválido".into());
        }
        if !self.support_switch.exit_radius_factor.is_finite()
            || self.support_switch.exit_radius_factor <= 1.0
            || self.support_switch.min_dwell_ticks == 0
        {
            return Err("histerese de suporte inválida".into());
        }
        if self.nav_ld_min > self.nav_ld_max {
            return Err("nav_ld_min > nav_ld_max".into());
        }
        if self.gait_yaw_rate > self.max_omega {
            return Err("gait_yaw_rate excede o teto max_omega do corpo".into());
        }
        if !(self.vertex_turn_angle.is_finite()
            && self.turn_stop_angle.is_finite()
            && self.turn_resume_angle.is_finite()
            && self.vertex_turn_angle >= 0.0
            && self.vertex_turn_angle <= std::f64::consts::PI
            && self.turn_stop_angle > self.turn_resume_angle
            && self.turn_resume_angle > 0.0
            && self.turn_stop_angle <= std::f64::consts::PI)
        {
            return Err("limiares angulares inválidos".into());
        }
        Ok(())
    }
}

/// Signed shortest rotation toward a world point, in radians.
pub fn signed_heading_error(body: Body, target: Vec2) -> f64 {
    wrap_pi((target - body.pos).angle() - body.heading)
}

#[derive(Debug, Clone, PartialEq)]
pub enum NavCommand {
    Goal { rail: String, s: f64 },
    Follow { rail: String, dir: i8 },
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavState {
    Idle,
    Following,
    Turning,
    Reentering,
    Arrived,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupportFrame {
    World,
    Surface(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControlOutput {
    pub v_des: f64,
    pub omega_des: f64,
    pub state: NavState,
    pub cross_track_error: f64,
    pub curvature: f64,
    pub target: Option<Vec2>,
    pub nav_ld: f64,
    pub path_s: f64,
    pub remaining: f64,
}

impl ControlOutput {
    pub fn stopped(state: NavState) -> Self {
        Self {
            v_des: 0.0,
            omega_des: 0.0,
            state,
            cross_track_error: 0.0,
            curvature: 0.0,
            target: None,
            nav_ld: 0.0,
            path_s: 0.0,
            remaining: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NavSample {
    pub tick: u64,
    pub cross_track_error: f64,
    pub v_des: f64,
    pub omega_des: f64,
    pub curvature: f64,
    pub state: NavState,
}

#[derive(Debug, Clone, PartialEq)]
struct PlannedTransfer {
    node: Vec2,
    from: String,
    to: String,
}

#[derive(Debug, Clone, PartialEq)]
struct PreviousTransfer {
    left: String,
    node: Vec2,
    tick: u64,
    exited: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Navigator {
    pub command: NavCommand,
    pub state: NavState,
    pub support: SupportFrame,
    pub path: Vec<Vec2>,
    pub reentering: bool,
    pending_transfers: std::collections::VecDeque<PlannedTransfer>,
    previous_transfer: Option<PreviousTransfer>,
    pub(crate) transfer_count: u64,
    turning_target: Option<f64>,
    turning_exit: f64,
    turning_vertex_s: Option<f64>,
    released_hard_vertex_s: Option<f64>,
    reenter_rail: Option<String>,
    occluded_support: Option<String>,
    reenter_segment_s: f64,
    reentry_connector_len: f64,
    last_samples: Vec<NavSample>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoutePlan {
    pub points: Vec<Vec2>,
    pub graph_path: Option<GraphPath>,
    pub start_projection: RailProjection,
    pub goal_projection: RailProjection,
    pub reenter_distance: f64,
}

impl RoutePlan {
    fn transfers(&self) -> std::collections::VecDeque<PlannedTransfer> {
        let mut changes = std::collections::VecDeque::new();
        if let Some(path) = &self.graph_path {
            let mut rail = &self.start_projection.rail_id;
            for (node, next) in path.points.iter().zip(&path.edge_rails) {
                if next != rail {
                    changes.push_back(PlannedTransfer {
                        node: *node,
                        from: rail.clone(),
                        to: next.clone(),
                    });
                    rail = next;
                }
            }
        }
        changes
    }
}

impl Default for Navigator {
    fn default() -> Self {
        Self {
            command: NavCommand::Stop,
            state: NavState::Idle,
            support: SupportFrame::World,
            path: Vec::new(),
            reentering: false,
            pending_transfers: Default::default(),
            previous_transfer: None,
            transfer_count: 0,
            turning_target: None,
            turning_exit: 0.0,
            turning_vertex_s: None,
            released_hard_vertex_s: None,
            reenter_rail: None,
            occluded_support: None,
            reenter_segment_s: 0.0,
            reentry_connector_len: 0.0,
            last_samples: Vec::new(),
        }
    }
}

impl Navigator {
    fn record_output(&mut self, tick: u64, output: ControlOutput) -> ControlOutput {
        self.last_samples.push(NavSample {
            tick,
            cross_track_error: output.cross_track_error,
            v_des: output.v_des,
            omega_des: output.omega_des,
            curvature: output.curvature,
            state: output.state,
        });
        output
    }

    /// Atalho para chamadas isoladas: constrói um grafo para este snapshot.
    /// O pipeline por tick deve preferir `issue_with_graph` e reutilizar o grafo.
    pub fn issue(
        &mut self,
        world: &World,
        body_pos: Vec2,
        command: NavCommand,
        config: &NavConfig,
    ) -> Result<(), String> {
        let graph = NavigationGraph::build(world);
        self.issue_with_graph(world, &graph, body_pos, command, config)
    }

    fn route_start(
        &self,
        world: &World,
        body_pos: Vec2,
        config: &NavConfig,
    ) -> (Option<RailProjection>, Option<RailProjection>) {
        let attached_start = match &self.support {
            SupportFrame::Surface(id) => {
                let rail = format!("window:{id}");
                world.project_full(&rail, body_pos).filter(|p| {
                    p.distance <= config.attach_dist
                        && world.rail(&rail).is_some_and(|r| r.is_visible(p.s))
                })
            }
            SupportFrame::World => None,
        };
        let alternate_start = self
            .occluded_support
            .as_deref()
            .and_then(|rail| nearest_visible_projection_excluding(world, body_pos, rail));
        (attached_start, alternate_start)
    }

    /// Uses the same temporary graph attachments as issuing the goal.
    /// The initial connector from the body to the visible rail is excluded.
    pub fn plan_cost(
        &self,
        world: &World,
        graph: &NavigationGraph,
        body_pos: Vec2,
        rail: &str,
        s: f64,
        config: &NavConfig,
    ) -> Option<f64> {
        let (attached, alternate) = self.route_start(world, body_pos, config);
        plan_goal(
            world,
            graph,
            body_pos,
            rail,
            s,
            attached.as_ref().or(alternate.as_ref()),
        )
        .ok()?
        .graph_path
        .map(|path| path.total_cost)
    }

    pub fn issue_with_graph(
        &mut self,
        world: &World,
        graph: &NavigationGraph,
        body_pos: Vec2,
        command: NavCommand,
        config: &NavConfig,
    ) -> Result<(), String> {
        config.validate()?;
        let (attached_start, alternate_start) = self.route_start(world, body_pos, config);
        let route_start = attached_start.as_ref().or(alternate_start.as_ref());
        self.pending_transfers.clear();
        self.command = command.clone();
        self.turning_target = None;
        self.turning_vertex_s = None;
        self.released_hard_vertex_s = None;
        self.reentering = false;
        self.reenter_rail = None;
        self.reenter_segment_s = 0.0;
        self.reentry_connector_len = 0.0;
        match command {
            NavCommand::Stop => {
                self.path.clear();
                self.state = NavState::Idle;
                Ok(())
            }
            NavCommand::Goal { rail, s } => {
                let plan = plan_goal(world, graph, body_pos, &rail, s, route_start)?;
                self.pending_transfers = plan.transfers();
                // `push_unique` descarta pontos separados por <= PATH_POINT_EPS.
                // Não marque como reentrada um conector que não entrou no path:
                // isso deixaria o estado Reentering ativo sobre a primeira aresta.
                self.reentering = plan.reenter_distance > PATH_POINT_EPS;
                self.reenter_rail = self
                    .reentering
                    .then(|| plan.start_projection.rail_id.clone());
                self.reenter_segment_s = if self.reentering {
                    body_pos.dist(plan.start_projection.point)
                } else {
                    0.0
                };
                self.reentry_connector_len = if self.reentering {
                    plan.reenter_distance
                } else {
                    0.0
                };
                self.path = plan.points;
                self.support = if self.reentering && attached_start.is_none() {
                    SupportFrame::World
                } else {
                    support_for_rail(world, &plan.start_projection.rail_id)
                };
                self.state = if self.reentering {
                    NavState::Reentering
                } else {
                    NavState::Following
                };
                if self.path.len() < 2 {
                    self.state = NavState::Blocked;
                }
                Ok(())
            }
            NavCommand::Follow { rail, dir } => {
                if dir != -1 && dir != 1 {
                    return Err("Follow.dir precisa ser -1 ou +1".into());
                }
                let plan = plan_follow(world, graph, body_pos, &rail, dir, route_start)?;
                self.pending_transfers = plan.transfers();
                self.reentering = plan.reenter_distance > PATH_POINT_EPS;
                self.reenter_rail = self
                    .reentering
                    .then(|| plan.start_projection.rail_id.clone());
                self.reenter_segment_s = if self.reentering {
                    plan.reenter_distance
                } else {
                    0.0
                };
                self.reentry_connector_len = if self.reentering {
                    plan.reenter_distance
                } else {
                    0.0
                };
                self.support = if self.reentering && attached_start.is_none() {
                    SupportFrame::World
                } else {
                    support_for_rail(world, &plan.start_projection.rail_id)
                };
                self.path = plan.points;
                self.state = if self.reentering {
                    NavState::Reentering
                } else {
                    NavState::Following
                };
                if self.path.len() < 2 {
                    self.state = NavState::Blocked;
                }
                Ok(())
            }
        }
    }

    pub fn replan(
        &mut self,
        world: &World,
        body_pos: Vec2,
        config: &NavConfig,
    ) -> Result<(), String> {
        let graph = NavigationGraph::build(world);
        let command = self.command.clone();
        self.issue_with_graph(world, &graph, body_pos, command, config)
    }

    /// Gera comandos para `Simulation::step`; nunca altera a pose diretamente.
    /// Atalho para chamadas isoladas. O loop integrado usa `update_with_graph`.
    pub fn update(
        &mut self,
        world: &World,
        body: Body,
        config: &NavConfig,
        dt: f64,
        tick: u64,
    ) -> Result<ControlOutput, String> {
        let graph = NavigationGraph::build(world);
        self.update_with_graph(world, &graph, body, config, dt, tick)
    }

    pub fn update_with_graph(
        &mut self,
        world: &World,
        graph: &NavigationGraph,
        body: Body,
        config: &NavConfig,
        dt: f64,
        tick: u64,
    ) -> Result<ControlOutput, String> {
        config.validate()?;
        if !(dt.is_finite() && dt > 0.0) {
            return Err("dt inválido no navegador".into());
        }
        // Follow em trilho fechado é contínuo: ao concluir uma volta, a rota
        // é reancorada na projeção atual sem teleporte nem alteração de pose.
        if let NavCommand::Follow { rail, dir } = self.command.clone() {
            let closed_visible = world.rail(&rail).is_some_and(|item| {
                item.closed
                    && item.visible_at(0.0).is_some()
                    && item.visible_at(item.total_length).is_some()
                    && item.visible.len() == 1
            });
            if closed_visible && !self.reentering && self.path.len() >= 2 {
                let metric = PathMetric::new(&self.path);
                let remaining = (metric.total - metric.project(body.pos).s).max(0.0);
                // A corner immediately beyond the lap seam must enter the
                // path before its braking horizon, including discrete capture.
                let brake_horizon = body.vel.abs() * 2.0 * dt
                    + body.vel * body.vel / (2.0 * BRAKE_FRACTION * config.deceleration());
                if remaining <= (config.nav_ld_min * 0.5).max(brake_horizon) {
                    // A new lap is not a new attachment. Do not manufacture a
                    // perpendicular reentry connector from normal cross-track
                    // error when already following the same interior surface.
                    let continuation = if config.motor.is_some()
                        && self.state == NavState::Following
                        && self.turning_target.is_none()
                        && self.pending_transfers.is_empty()
                        && (matches!(&self.support, SupportFrame::Surface(_))
                            || (rail == "screen" && config.v_cruise > 45.0))
                        && self.support == support_for_rail(world, &rail)
                    {
                        world.project_visible(&rail, body.pos).filter(|p| {
                            p.distance <= config.vertex_tol
                                && (inside_steering_inset(world, p.point)
                                    || (rail == "screen" && config.v_cruise > 45.0))
                        })
                    } else {
                        None
                    };
                    if let Some(projection) = continuation {
                        self.path = follow_path(world, &projection, dir)?;
                        self.turning_vertex_s = None;
                        self.released_hard_vertex_s = None;
                        self.reentry_connector_len = 0.0;
                    } else {
                        self.issue_with_graph(
                            world,
                            graph,
                            body.pos,
                            NavCommand::Follow { rail, dir },
                            config,
                        )?;
                    }
                }
            }
        }
        if matches!(self.command, NavCommand::Stop) {
            self.state = NavState::Idle;
            let output = ControlOutput::stopped(self.state);
            return Ok(self.record_output(tick, output));
        }
        if self.state == NavState::Blocked || self.path.len() < 2 {
            self.state = NavState::Blocked;
            let output = ControlOutput::stopped(self.state);
            return Ok(self.record_output(tick, output));
        }

        self.advance_planned_support(world, graph, body.pos, tick, config);
        let path = PathMetric::new(&self.path);
        if path.total <= EPS {
            self.state = NavState::Blocked;
            let output = ControlOutput::stopped(self.state);
            return Ok(self.record_output(tick, output));
        }
        let projection = path.project(body.pos);
        let remaining = (path.total - projection.s).max(0.0);
        if self.reentering && projection.s + EPS >= self.reenter_segment_s {
            if let Some(rail_id) = self.reenter_rail.take() {
                self.support = support_for_rail(world, &rail_id);
            }
            self.reentering = false;
            self.occluded_support = None;
        }
        if matches!(self.command, NavCommand::Follow { .. }) && remaining <= 1e-6 {
            self.state = NavState::Blocked;
            let output = ControlOutput {
                state: self.state,
                cross_track_error: projection.distance,
                path_s: projection.s,
                remaining,
                ..ControlOutput::stopped(self.state)
            };
            return Ok(self.record_output(tick, output));
        }

        // Chegada: tolerância de arco e velocidade quase nula.
        if matches!(self.command, NavCommand::Goal { .. })
            && remaining < config.goal_tolerance
            && body.vel.abs() < 1.0
        {
            self.state = NavState::Arrived;
            self.reentering = false;
            let output = ControlOutput {
                state: self.state,
                cross_track_error: projection.distance,
                path_s: projection.s,
                remaining,
                ..ControlOutput::stopped(self.state)
            };
            return Ok(self.record_output(tick, output));
        }

        // Giro geral ao entrar, receber objetivo ou reentrar no trilho. Usa o
        // mesmo alvo de Pure Pursuit (Ld à frente), limitado ao próximo vértice
        // duro. Um ponto a apenas 1 px da projeção aponta quase perpendicular
        // ao trilho quando o corpo está deslocado lateralmente e pode provocar
        // uma rotação para o lado errado.
        let turn_ld =
            (config.nav_k_ld * body.vel.abs()).clamp(config.nav_ld_min, config.nav_ld_max);
        let mut turn_target_s = (projection.s + turn_ld).min(path.total);
        let capture = config.vertex_tol.min(INTERIOR_CORNER_CAPTURE_PX);
        let precise_approach = config.motor.is_some() && !self.reentering;
        let precise_corner = |point| precise_approach && inside_steering_inset(world, point);
        // Keep the interior vertex eligible at equality and while within its
        // capture radius. After release, the same shifted arc retains the
        // release marker until the body has actually left that neighborhood.
        let capture_from_s = projection.s - capture - 2.0 * EPS;
        let corner_from_s = if path
            .next_hard_vertex(capture_from_s, config.vertex_turn_angle)
            .is_some_and(|(_, index, _)| precise_corner(path.points[index]))
        {
            capture_from_s
        } else {
            projection.s
        };
        let next_corner = path.next_hard_vertex_with_release(
            corner_from_s,
            config.vertex_turn_angle,
            &mut self.released_hard_vertex_s,
        );
        if let Some((hard_s, _, _)) = next_corner {
            turn_target_s = turn_target_s.min(hard_s);
        }
        let mut turn_target = path.point_at(turn_target_s);
        // At running speed align to the same inset lane as Pure Pursuit.
        if config.v_cruise > 45.0 {
            if let Ok(inset) = world.safe_zone.inset(SCREEN_STEERING_INSET) {
                turn_target.x = turn_target.x.clamp(inset.min.x, inset.max.x);
                turn_target.y = turn_target.y.clamp(inset.min.y, inset.max.y);
            }
        }
        let at_precise_corner = next_corner.is_some_and(|(_, index, _)| {
            precise_corner(path.points[index]) && body.pos.dist(path.points[index]) <= capture
        });

        let initial_error = signed_heading_error(body, turn_target);
        if self.turning_target.is_none()
            && !at_precise_corner
            && !(config.v_cruise > 45.0 && turn_target.dist(body.pos) <= capture)
            && initial_error.abs() > config.turn_stop_angle
        {
            self.turning_target = Some((turn_target - body.pos).angle());
            // Retomar o conector ainda desalinhado mantém a marcha limitada
            // pela curvatura por vários segundos.
            self.turning_exit = turn_alignment(
                config,
                if self.reentering {
                    config.turn_resume_angle.min(CORNER_ALIGNMENT)
                } else {
                    config.turn_resume_angle
                },
            );
        }

        if let Some(target_heading) = self.turning_target {
            let error = wrap_pi(target_heading - body.heading);
            if error.abs() >= self.turning_exit || body.vel.abs() >= turn_speed_threshold(config) {
                self.state = NavState::Turning;
                let output = ControlOutput {
                    v_des: 0.0,
                    omega_des: turning_omega(error, body.vel, config, dt),
                    state: self.state,
                    cross_track_error: projection.distance,
                    curvature: 0.0,
                    target: Some(turn_target),
                    nav_ld: 0.0,
                    path_s: projection.s,
                    remaining,
                };
                return Ok(self.record_output(tick, output));
            }
            self.turning_target = None;
            if let Some(vertex_s) = self.turning_vertex_s.take() {
                self.released_hard_vertex_s = Some(vertex_s);
            }
        }

        // Próximo vértice duro. Depois do giro, o vértice já liberado deixa
        // de limitar o alvo; assim o Pure Pursuit mira no segmento de saída,
        // sem tentar alcançar novamente o próprio canto.
        let hard_vertex = path.next_hard_vertex_with_release(
            corner_from_s,
            config.vertex_turn_angle,
            &mut self.released_hard_vertex_s,
        );
        let mut speed_limit = config.v_cruise;
        let mut vertex_s = None;
        if let Some((s_vertex, index, _turn)) = hard_vertex {
            let distance = (s_vertex - projection.s).max(0.0);
            let waypoint = path.points[index];
            let precise = precise_corner(waypoint);
            let physical_distance = body.pos.dist(waypoint);
            let boundary_capture =
                if config.v_cruise > 45.0 && !inside_steering_inset(world, waypoint) {
                    config.vertex_tol.min(SCREEN_STEERING_INSET)
                } else {
                    config.vertex_tol
                };
            let brake_distance = if precise {
                // Reserve one current-speed tick before applying the existing
                // braking law. The final command cannot request more than the
                // remaining waypoint distance in a single tick.
                speed_limit = speed_limit.min(physical_distance / dt);
                (physical_distance - body.vel.abs() * dt).max(0.0)
            } else {
                (distance - boundary_capture).max(0.0)
            };
            let a_brake = BRAKE_FRACTION * config.deceleration();
            speed_limit = speed_limit.min((2.0 * a_brake * brake_distance).sqrt());
            vertex_s = Some(s_vertex);
            let captured = if precise {
                physical_distance <= capture
            } else {
                distance <= boundary_capture
            };
            if captured {
                let outgoing = path.points[index + 1] - path.points[index];
                let desired_heading = outgoing.angle();
                let error = wrap_pi(desired_heading - body.heading);
                let alignment = turn_alignment(config, CORNER_ALIGNMENT);
                if error.abs() >= alignment || body.vel.abs() >= turn_speed_threshold(config) {
                    if error.abs() >= alignment {
                        self.turning_target = Some(desired_heading);
                        self.turning_exit = alignment;
                        self.turning_vertex_s = Some(s_vertex);
                    }
                    self.state = NavState::Turning;
                    let output = ControlOutput {
                        v_des: 0.0,
                        omega_des: turning_omega(error, body.vel, config, dt),
                        state: self.state,
                        cross_track_error: projection.distance,
                        curvature: 0.0,
                        target: Some(path.points[index]),
                        nav_ld: 0.0,
                        path_s: projection.s,
                        remaining,
                    };
                    return Ok(self.record_output(tick, output));
                }
                self.released_hard_vertex_s = Some(s_vertex);
                vertex_s = None;
            }
        }

        if matches!(self.command, NavCommand::Goal { .. }) {
            let a_brake = BRAKE_FRACTION * config.deceleration();
            speed_limit = speed_limit
                .min((2.0 * a_brake * (remaining - config.goal_tolerance).max(0.0)).sqrt());
        }

        let measured_speed = body.vel.abs();
        let nominal_ld =
            (config.nav_k_ld * measured_speed).clamp(config.nav_ld_min, config.nav_ld_max);
        let target_s_unclamped = (projection.s + nominal_ld).min(path.total);
        let target_s = vertex_s.map_or(target_s_unclamped, |v| target_s_unclamped.min(v));
        let mut target = path.point_at(target_s);
        // O trilho da tela coincide com o limite da zona segura. Mire
        // ligeiramente para dentro durante o seguimento para absorver o
        // overshoot do Pure Pursuit ao retomar a marcha após um canto.
        if let Ok(inset) = world.safe_zone.inset(SCREEN_STEERING_INSET) {
            target.x = target.x.clamp(inset.min.x, inset.max.x);
            target.y = target.y.clamp(inset.min.y, inset.max.y);
        }
        // Quando um vértice duro ou o fim do caminho limita o alvo, Ld efetivo
        // é o arco realmente percorrido até esse alvo, não a distância nominal.
        let nav_ld = (target_s - projection.s).max(EPS);
        let alpha = signed_heading_error(body, target);
        let curvature = pure_pursuit_curvature(alpha, nav_ld);
        let yaw_limit = config
            .yaw_table
            .as_ref()
            .map_or(config.gait_yaw_rate, |table| {
                table.moving_limit(body.vel.abs(), curvature)
            });
        // At rest, prefer a certified stationary alignment over creeping
        // for many seconds under the unchanged low-speed moving envelope.
        // Use exactly the existing Pure Pursuit target, including its inset.
        if let Some(motor) = config.motor.as_ref().filter(|_| {
            (measured_speed < config.v_giro_max
                || (config.v_cruise > 45.0 && measured_speed < 15.0))
                && alpha.abs() >= CORNER_ALIGNMENT
                && curvature.abs() > EPS
                && yaw_limit / curvature.abs() < speed_limit
        }) {
            self.turning_target = Some((target - body.pos).angle());
            self.turning_exit = motor.alignment_tolerance_rad;
            self.state = NavState::Turning;
            let output = ControlOutput {
                v_des: 0.0,
                omega_des: turning_omega(alpha, body.vel, config, dt),
                state: self.state,
                cross_track_error: projection.distance,
                curvature: 0.0,
                target: Some(target),
                nav_ld: 0.0,
                path_s: projection.s,
                remaining,
            };
            return Ok(self.record_output(tick, output));
        }
        if curvature.abs() > EPS {
            speed_limit = speed_limit.min(yaw_limit / curvature.abs());
        }
        let omega = (speed_limit * curvature).clamp(-yaw_limit, yaw_limit);
        self.state = if self.reentering {
            NavState::Reentering
        } else {
            NavState::Following
        };
        let output = ControlOutput {
            v_des: speed_limit,
            omega_des: omega,
            state: self.state,
            cross_track_error: projection.distance,
            curvature,
            target: Some(target),
            nav_ld,
            path_s: projection.s,
            remaining,
        };
        Ok(self.record_output(tick, output))
    }

    #[must_use]
    pub fn samples(&self) -> &[NavSample] {
        &self.last_samples
    }

    /// Comprimento do conector inicial corpo→trilho quando há reentrada, inclusive abaixo de attach_dist.
    #[must_use]
    pub fn transfer_count(&self) -> u64 {
        self.transfer_count
    }

    pub fn reentry_connector_len(&self) -> f64 {
        self.reentry_connector_len
    }

    /// Trata a alteração geométrica de uma janela antes do tick de Simulation::step.
    pub fn reconcile_window_change(
        &mut self,
        world: &World,
        change: &WindowChange,
        simulation: &mut Simulation,
        dt: f64,
        config: &NavConfig,
    ) -> Result<bool, String> {
        let SupportFrame::Surface(surface_id) = &self.support else {
            return Ok(false);
        };
        let current_rail_id = format!("window:{surface_id}");
        let (changed_id, movement) = match change {
            WindowChange::RigidMove { id, delta } => (id.as_str(), Some(*delta)),
            WindowChange::Resize { id } | WindowChange::Closed { id } => (id.as_str(), None),
        };

        if changed_id == surface_id {
            match movement {
                Some(delta) => {
                    let speed = if dt > 0.0 {
                        delta.len() / dt
                    } else {
                        f64::INFINITY
                    };
                    if self.state != NavState::Following
                        || !speed.is_finite()
                        || speed > config.max_frame_speed
                    {
                        self.release_to_world();
                        return Ok(false);
                    }
                    let expected_body = simulation.body.pos + delta;
                    let projection = world.project_full(&current_rail_id, expected_body);
                    let still_visible = projection.as_ref().is_some_and(|p| {
                        p.distance <= config.attach_dist
                            && world
                                .rail(&current_rail_id)
                                .is_some_and(|rail| rail.is_visible(p.s))
                    });
                    if !still_visible {
                        self.release_to_world();
                        self.occluded_support = Some(current_rail_id);
                        return Ok(false);
                    }
                    simulation.apply_frame_delta(delta)?;
                    // A rota é reconstruída no novo mundo; caches antigos de
                    // pontos mundiais não sobrevivem a uma translação rígida.
                    Ok(true)
                }
                None => {
                    self.release_to_world();
                    Ok(false)
                }
            }
        } else {
            // Outra janela pode ter passado a cobrir a superfície que carrega
            // a aranha. Não há frame_delta neste caso; apenas desprendimento.
            let projection = world.project_full(&current_rail_id, simulation.body.pos);
            let still_visible = projection.as_ref().is_some_and(|p| {
                p.distance <= config.attach_dist
                    && world
                        .rail(&current_rail_id)
                        .is_some_and(|rail| rail.is_visible(p.s))
            });
            if !still_visible {
                self.release_to_world();
                self.occluded_support = Some(current_rail_id);
            }
            Ok(false)
        }
    }

    /// Replaneja o comando atual. Se o trilho foi fechado ou ficou oculto,
    /// escolhe o trecho visível mais próximo e constrói uma reentrada em World.
    pub fn replan_or_reenter(
        &mut self,
        world: &World,
        body_pos: Vec2,
        config: &NavConfig,
    ) -> Result<(), String> {
        let graph = NavigationGraph::build(world);
        self.replan_or_reenter_with_graph(world, &graph, body_pos, config)
    }

    pub fn replan_or_reenter_with_graph(
        &mut self,
        world: &World,
        graph: &NavigationGraph,
        body_pos: Vec2,
        config: &NavConfig,
    ) -> Result<(), String> {
        let previous_support = self.support.clone();
        let was_reentering = self.reentering || self.state == NavState::Reentering;
        let command = self.command.clone();
        match command {
            NavCommand::Stop => {
                self.state = NavState::Idle;
                self.path.clear();
                self.support = SupportFrame::World;
            }
            NavCommand::Goal { rail, s } => {
                if world.rail(&rail).is_some_and(|item| item.is_visible(s)) {
                    self.issue_with_graph(
                        world,
                        graph,
                        body_pos,
                        NavCommand::Goal { rail, s },
                        config,
                    )?;
                } else if let Some(projection) = world.nearest_visible_projection(body_pos) {
                    self.issue_with_graph(
                        world,
                        graph,
                        body_pos,
                        NavCommand::Follow {
                            rail: projection.rail_id,
                            dir: 1,
                        },
                        config,
                    )?;
                } else {
                    self.release_to_world();
                    self.state = NavState::Blocked;
                    return Err("não há superfície visível para reentrada".into());
                }
            }
            NavCommand::Follow { rail, dir } => {
                // A projeção visível mais próxima pode ser apenas a ponta de
                // um intervalo exposto, mesmo quando o ponto correspondente
                // do corpo está sob uma janela oclusora. Verifica o ponto real
                // na polilinha completa e exige que esse parâmetro esteja visível.
                let still_reachable =
                    world
                        .project_full(&rail, body_pos)
                        .is_some_and(|projection| {
                            projection.distance <= config.attach_dist
                                && world
                                    .rail(&rail)
                                    .is_some_and(|item| item.is_visible(projection.s))
                        });
                if still_reachable && self.occluded_support.as_deref() != Some(&rail) {
                    self.issue_with_graph(
                        world,
                        graph,
                        body_pos,
                        NavCommand::Follow { rail, dir },
                        config,
                    )?;
                } else if let Some(projection) =
                    nearest_visible_projection_excluding(world, body_pos, &rail)
                {
                    self.issue_with_graph(
                        world,
                        graph,
                        body_pos,
                        NavCommand::Follow {
                            rail: projection.rail_id,
                            dir: 1,
                        },
                        config,
                    )?;
                } else {
                    self.release_to_world();
                    self.state = NavState::Blocked;
                    return Err("não há superfície visível para reentrada".into());
                }
            }
        };
        // Preserva a superfície atual somente enquanto ela continua visível e
        // dentro de attach_dist. Se foi perdida, mantém o plano de reentrada
        // calculado acima: World durante o conector e o novo referencial ao
        // alcançar a projeção. Nunca apaga reenter_rail/reenter_segment_s.
        match previous_support {
            SupportFrame::World => {
                // Se issue() encontrou um trilho próximo durante uma nova
                // ordem inicial, ele já atribuiu o suporte correspondente.
            }
            SupportFrame::Surface(id) => {
                let rail_id = format!("window:{id}");
                let remains_attached =
                    world
                        .project_full(&rail_id, body_pos)
                        .is_some_and(|projection| {
                            projection.distance <= config.attach_dist
                                && world
                                    .rail(&rail_id)
                                    .is_some_and(|rail| rail.is_visible(projection.s))
                        });
                if remains_attached && !was_reentering {
                    self.support = SupportFrame::Surface(id);
                    self.reentering = false;
                    self.reenter_rail = None;
                    self.reenter_segment_s = 0.0;
                    if self.state == NavState::Reentering {
                        self.state = NavState::Following;
                    }
                }
                // Quando perdeu o apoio, conserva o plano criado por issue():
                // ele pode ser um conector para outra janela ou para a tela.
            }
        }

        // Uma soltura explícita nunca vira anexação instantânea apenas porque
        // o próximo trilho está a <= attach_dist. A aranha continua em World e
        // percorre o conector reto até sua projeção no trecho visível.
        if was_reentering && !matches!(self.command, NavCommand::Stop) {
            let projection = match self.occluded_support.as_deref() {
                Some(rail) => nearest_visible_projection_excluding(world, body_pos, rail),
                None => world.nearest_visible_projection(body_pos),
            }
            .ok_or_else(|| "não há trilho visível para concluir a reentrada".to_string())?;
            self.reentering = true;
            self.reenter_rail = Some(projection.rail_id);
            self.reenter_segment_s = body_pos.dist(projection.point);
            self.reentry_connector_len = self.reenter_segment_s;
            self.support = SupportFrame::World;
            self.state = NavState::Reentering;
        }
        Ok(())
    }

    /// Troca o referencial apenas num nó de interseção compartilhado e sem
    /// modificar coordenadas mundiais (delta exatamente zero). `graph` deve
    /// corresponder ao snapshot atual de `world` e ser reutilizado até uma
    /// alteração de janela.
    pub fn try_switch_surface(
        &mut self,
        world: &World,
        graph: &NavigationGraph,
        simulation: &Simulation,
        destination_rail: &str,
        config: &NavConfig,
    ) -> bool {
        if self
            .pending_transfers
            .front()
            .is_none_or(|p| p.to != destination_rail)
        {
            return false;
        }
        self.advance_planned_support(
            world,
            graph,
            simulation.body.pos,
            simulation.tick + 1,
            config,
        )
    }

    fn advance_planned_support(
        &mut self,
        world: &World,
        graph: &NavigationGraph,
        pos: Vec2,
        tick: u64,
        config: &NavConfig,
    ) -> bool {
        if let Some(previous) = &mut self.previous_transfer {
            previous.exited |= pos.dist(previous.node)
                > config.attach_dist * config.support_switch.exit_radius_factor;
        }
        let Some(next) = self.pending_transfers.front() else {
            return false;
        };
        if self.reentering
            || !matches!(self.state, NavState::Following | NavState::Turning)
            || self.support != support_for_rail(world, &next.from)
            || pos.dist(next.node) > config.attach_dist
        {
            return false;
        }
        if self.previous_transfer.as_ref().is_some_and(|previous| {
            tick.saturating_sub(previous.tick) < config.support_switch.min_dwell_ticks
                && (!previous.exited || previous.left == next.to)
        }) {
            return false;
        }
        // Ao aproximar a extremidade de um trilho, a simples proximidade ao
        // nó não permite abandonar a janela que ainda transporta o corpo.
        let (Some(current), Some(destination)) = (
            world.project_visible(&next.from, pos),
            world.project_visible(&next.to, pos),
        ) else {
            return false;
        };
        if destination.distance > current.distance + EPS
            || destination.distance > config.attach_dist
        {
            return false;
        }
        let shared = graph.nodes.iter().any(|node| {
            node.point.dist(next.node) <= PATH_POINT_EPS
                && node.rail_positions.iter().any(|p| p.rail_id == next.from)
                && node.rail_positions.iter().any(|p| p.rail_id == next.to)
        });
        if !shared {
            return false;
        }
        self.support = support_for_rail(world, &next.to);
        self.previous_transfer = Some(PreviousTransfer {
            left: next.from.clone(),
            node: next.node,
            tick,
            exited: false,
        });
        self.pending_transfers.pop_front();
        self.transfer_count += 1;
        true
    }

    pub fn release_to_world(&mut self) {
        self.occluded_support = None;
        self.pending_transfers.clear();
        self.previous_transfer = None;
        self.support = SupportFrame::World;
        self.state = NavState::Reentering;
        self.reentering = true;
        self.turning_target = None;
        self.turning_vertex_s = None;
        self.released_hard_vertex_s = None;
    }

    /// Executa o controlador e entrega os comandos ao núcleo da marcha.
    pub fn step_simulation(
        &mut self,
        world: &World,
        simulation: &mut Simulation,
        config: &NavConfig,
    ) -> Result<(ControlOutput, spider_core::FrameReport), String> {
        let graph = NavigationGraph::build(world);
        let output = self.update_with_graph(
            world,
            &graph,
            simulation.body,
            config,
            simulation.dt,
            simulation.tick + 1,
        )?;
        let frame = simulation.step(output.v_des, output.omega_des)?;
        // `world` permanece no contrato desta função para evidenciar que o
        // controlador opera sobre a versão atual do mundo, sem mover o corpo.
        let _ = world;
        Ok((output, frame))
    }
}

fn support_for_rail(world: &World, rail_id: &str) -> SupportFrame {
    match world.rail(rail_id).map(|rail| &rail.surface) {
        Some(SurfaceRef::Window(id)) => SupportFrame::Surface(id.clone()),
        Some(SurfaceRef::Screen) | None => SupportFrame::World,
    }
}

#[must_use]
pub fn pure_pursuit_curvature(alpha: f64, ld: f64) -> f64 {
    if !ld.is_finite() || ld <= EPS || !alpha.is_finite() {
        return 0.0;
    }
    2.0 * alpha.sin() / ld
}

fn plan_goal(
    world: &World,
    base_graph: &NavigationGraph,
    body_pos: Vec2,
    rail_id: &str,
    s: f64,
    attached: Option<&RailProjection>,
) -> Result<RoutePlan, String> {
    let goal_rail = world
        .rail(rail_id)
        .ok_or_else(|| format!("trilho {rail_id} inexistente"))?;
    if !goal_rail.is_visible(s) {
        return Err(format!("objetivo em trecho oculto de {rail_id}"));
    }
    let start_projection = attached
        .cloned()
        .or_else(|| world.nearest_visible_projection(body_pos))
        .ok_or_else(|| "não existe trecho visível para reentrada".to_string())?;
    let goal_projection = RailProjection {
        rail_id: rail_id.to_string(),
        s,
        point: goal_rail.point_at(s),
        distance: 0.0,
    };
    let mut graph = base_graph.clone();
    let start_id = graph.nodes.len();
    graph.nodes.push(crate::graph::GraphNode {
        id: start_id,
        point: start_projection.point,
        rail_positions: vec![RailPosition {
            rail_id: start_projection.rail_id.clone(),
            s: start_projection.s,
        }],
    });
    graph.adjacency.push(Vec::new());
    for (node, cost) in attachment_nodes(base_graph, world, &start_projection)? {
        graph.add_undirected_edge(start_id, node, cost, &start_projection.rail_id);
    }
    let goal_id = graph.nodes.len();
    graph.nodes.push(crate::graph::GraphNode {
        id: goal_id,
        point: goal_projection.point,
        rail_positions: vec![RailPosition {
            rail_id: goal_projection.rail_id.clone(),
            s: goal_projection.s,
        }],
    });
    graph.adjacency.push(Vec::new());
    for (node, cost) in attachment_nodes(base_graph, world, &goal_projection)? {
        graph.add_undirected_edge(goal_id, node, cost, &goal_projection.rail_id);
    }
    // Mesmo trilho/mesma aresta: a ligação direta é válida e não corta vértice.
    if start_projection.rail_id == goal_projection.rail_id {
        let rail = world.rail(rail_id).ok_or("trilho desapareceu")?;
        let same_segment = point_segment_index(rail, start_projection.s)
            == point_segment_index(rail, goal_projection.s);
        let same_visible_interval = match (
            rail.visible_at(start_projection.s),
            rail.visible_at(goal_projection.s),
        ) {
            (Some(a), Some(b)) => (a.start - b.start).abs() <= EPS && (a.end - b.end).abs() <= EPS,
            _ => false,
        };
        if same_segment && same_visible_interval {
            graph.add_undirected_edge(
                start_id,
                goal_id,
                start_projection.point.dist(goal_projection.point),
                rail_id,
            );
        }
    }
    let graph_path = graph
        .shortest_path(start_id, goal_id)
        .ok_or_else(|| "A*: não há caminho entre os trechos visíveis".to_string())?;
    let mut points = Vec::new();
    // If the connector is below the path deduplication threshold, begin at
    // the exact rail projection, not the off-rail body position. Otherwise
    // deduplication discards the projection and leaves an invalid rail edge.
    // This changes the path only; the body itself is never snapped.
    if start_projection.distance > PATH_POINT_EPS {
        push_unique(&mut points, body_pos);
    }
    for point in &graph_path.points {
        push_unique(&mut points, *point);
    }
    Ok(RoutePlan {
        points,
        graph_path: Some(graph_path),
        start_projection: start_projection.clone(),
        goal_projection,
        reenter_distance: start_projection.distance,
    })
}

fn attachment_nodes(
    graph: &NavigationGraph,
    world: &World,
    location: &RailProjection,
) -> Result<Vec<(usize, f64)>, String> {
    let rail = world
        .rail(&location.rail_id)
        .ok_or_else(|| "trilho da projeção não existe".to_string())?;
    let interval = rail
        .visible_at(location.s)
        .ok_or_else(|| "projeção fora de trecho visível".to_string())?;
    let mut positions = graph
        .nodes
        .iter()
        .flat_map(|node| {
            node.rail_positions
                .iter()
                .filter(|position| {
                    let scale = position
                        .s
                        .abs()
                        .max(interval.start.abs())
                        .max(interval.end.abs())
                        .max(1.0);
                    let tolerance = 16.0 * f64::EPSILON * scale;
                    position.rail_id == location.rail_id
                        && position.s >= interval.start - tolerance
                        && position.s <= interval.end + tolerance
                })
                .map(move |position| (position.s, node.id))
        })
        .collect::<Vec<_>>();
    positions.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    positions.dedup_by(|a, b| {
        (a.0 - b.0).abs() <= 32.0 * f64::EPSILON * a.0.abs().max(b.0.abs()).max(1.0) && a.1 == b.1
    });
    let before = positions
        .iter()
        .filter(|(s, _)| *s <= location.s + EPS)
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let after = positions
        .iter()
        .filter(|(s, _)| *s >= location.s - EPS)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let mut result: Vec<(usize, f64)> = Vec::new();
    for candidate in [before, after].into_iter().flatten() {
        if !result.iter().any(|(id, _)| *id == candidate.1) {
            result.push((candidate.1, (candidate.0 - location.s).abs()));
        }
    }
    if result.is_empty() {
        Err(format!("não há nó conectado no trecho de {}", rail.id))
    } else {
        Ok(result)
    }
}

fn point_segment_index(rail: &crate::world::Rail, s: f64) -> usize {
    let value = if rail.closed && rail.total_length > 0.0 {
        s.rem_euclid(rail.total_length)
    } else {
        s.clamp(0.0, rail.total_length)
    };
    rail.segment_lengths
        .iter()
        .enumerate()
        .find(|(index, _)| value <= rail.cumulative[*index + 1])
        .map(|(index, _)| index)
        .unwrap_or(rail.segment_lengths.len().saturating_sub(1))
}

fn plan_follow(
    world: &World,
    graph: &NavigationGraph,
    body_pos: Vec2,
    rail_id: &str,
    dir: i8,
    attached: Option<&RailProjection>,
) -> Result<RoutePlan, String> {
    let target_rail = world
        .rail(rail_id)
        .ok_or_else(|| format!("trilho {rail_id} inexistente"))?;
    let target_projection = world
        .project_visible(rail_id, body_pos)
        .ok_or_else(|| format!("sem trecho visível para seguir em {rail_id}"))?;
    let mut plan = plan_goal(
        world,
        graph,
        body_pos,
        rail_id,
        target_projection.s,
        attached,
    )?;
    let continuation = follow_path(world, &target_projection, dir)?;
    for point in continuation.into_iter().skip(1) {
        push_unique(&mut plan.points, point);
    }
    plan.goal_projection = target_projection;
    if plan.points.len() < 2 {
        return Err(format!("Follow em {rail_id} não possui caminho adiante"));
    }
    let _ = target_rail;
    Ok(plan)
}

fn follow_path(world: &World, projection: &RailProjection, dir: i8) -> Result<Vec<Vec2>, String> {
    let rail = world
        .rail(&projection.rail_id)
        .ok_or_else(|| "trilho não encontrado".to_string())?;
    let interval = rail
        .visible_at(projection.s)
        .ok_or_else(|| "posição não está visível".to_string())?;
    let full_loop = rail.closed && interval.start <= EPS && interval.end >= rail.total_length - EPS;
    let mut path = vec![projection.point];
    let mut vertices = rail.vertex_s();
    if dir > 0 {
        vertices.retain(|s| *s > projection.s + EPS && (full_loop || *s < interval.end - EPS));
        vertices.sort_by(f64::total_cmp);
        for s in vertices {
            push_unique(&mut path, rail.point_at(s));
        }
        if full_loop {
            let mut wrapped = rail.vertex_s();
            // O vértice s=0 é a costura da polilinha fechada. Excluí-lo
            // deixava uma diagonal entre o último vértice e a projeção inicial,
            // cortando o interior do mundo em vez de seguir a última aresta.
            wrapped.retain(|s| *s <= projection.s + EPS);
            wrapped.sort_by(f64::total_cmp);
            for s in wrapped {
                push_unique(&mut path, rail.point_at(s));
            }
            push_unique(&mut path, projection.point);
        } else {
            push_unique(&mut path, rail.point_at(interval.end));
        }
    } else {
        vertices.retain(|s| *s < projection.s - EPS && (full_loop || *s > interval.start + EPS));
        vertices.sort_by(|a, b| b.total_cmp(a));
        for s in vertices {
            push_unique(&mut path, rail.point_at(s));
        }
        if full_loop {
            let mut wrapped = rail.vertex_s();
            wrapped.retain(|s| *s >= projection.s - EPS && *s < rail.total_length - EPS);
            wrapped.sort_by(|a, b| b.total_cmp(a));
            for s in wrapped {
                push_unique(&mut path, rail.point_at(s));
            }
            push_unique(&mut path, projection.point);
        } else {
            push_unique(&mut path, rail.point_at(interval.start));
        }
    }
    if path.len() < 2 {
        return Err("follow não possui trecho adiante".into());
    }
    Ok(path)
}

fn push_unique(points: &mut Vec<Vec2>, point: Vec2) {
    if points.last().is_none_or(|last| last.dist(point) > 1e-8) {
        points.push(point);
    }
}

/// Escolhe a superfície visível mais próxima sem voltar a selecionar o trilho
/// cujo ponto atual foi comprovadamente ocluído. Isso evita reentrar na ponta
/// visível do mesmo trilho e ficar preso no fim de um intervalo interrompido.
fn nearest_visible_projection_excluding(
    world: &World,
    point: Vec2,
    excluded_rail_id: &str,
) -> Option<RailProjection> {
    world
        .rails
        .iter()
        .filter(|rail| rail.id != excluded_rail_id)
        .filter_map(|rail| world.project_visible(&rail.id, point))
        .min_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then_with(|| a.rail_id.cmp(&b.rail_id))
        })
}

#[derive(Debug, Clone, Copy)]
struct PathProjection {
    s: f64,
    distance: f64,
}

struct PathMetric<'a> {
    points: &'a [Vec2],
    cumulative: Vec<f64>,
    total: f64,
}

impl<'a> PathMetric<'a> {
    fn new(points: &'a [Vec2]) -> Self {
        let mut cumulative = vec![0.0];
        for pair in points.windows(2) {
            let next = cumulative.last().copied().unwrap_or(0.0) + pair[0].dist(pair[1]);
            cumulative.push(next);
        }
        let total = cumulative.last().copied().unwrap_or(0.0);
        Self {
            points,
            cumulative,
            total,
        }
    }

    fn point_at(&self, s: f64) -> Vec2 {
        if self.points.is_empty() {
            return Vec2::ZERO;
        }
        let value = s.clamp(0.0, self.total);
        for index in 0..self.points.len().saturating_sub(1) {
            let lo = self.cumulative[index];
            let hi = self.cumulative[index + 1];
            if value <= hi + EPS {
                let length = hi - lo;
                let t = if length > EPS {
                    (value - lo) / length
                } else {
                    0.0
                };
                return self.points[index].lerp(self.points[index + 1], t.clamp(0.0, 1.0));
            }
        }
        *self.points.last().unwrap_or(&Vec2::ZERO)
    }

    fn project(&self, point: Vec2) -> PathProjection {
        let mut best = PathProjection {
            s: 0.0,
            distance: f64::INFINITY,
        };
        for (index, pair) in self.points.windows(2).enumerate() {
            let delta = pair[1] - pair[0];
            let length = delta.len();
            if length <= EPS {
                continue;
            }
            let t = ((point - pair[0]).dot(delta) / (length * length)).clamp(0.0, 1.0);
            let projected = pair[0].lerp(pair[1], t);
            let distance = point.dist(projected);
            let s = self.cumulative[index] + t * length;
            if distance < best.distance - EPS
                || ((distance - best.distance).abs() <= EPS && s < best.s)
            {
                best = PathProjection { s, distance };
            }
        }
        best
    }

    fn next_hard_vertex(&self, from_s: f64, threshold: f64) -> Option<(f64, usize, f64)> {
        for index in 1..self.points.len().saturating_sub(1) {
            let s = self.cumulative[index];
            if s <= from_s + EPS {
                continue;
            }
            let incoming = (self.points[index] - self.points[index - 1]).normalized_or_zero();
            let outgoing = (self.points[index + 1] - self.points[index]).normalized_or_zero();
            let angle = incoming.dot(outgoing).clamp(-1.0, 1.0).acos();
            if angle > threshold {
                return Some((s, index, angle));
            }
        }
        None
    }

    /// Ignora temporariamente o vértice que acabou de ser girado até que a
    /// projeção do corpo realmente o ultrapasse. O filtro vale também para o
    /// alvo de giro geral; sem isso, o controlador voltava a mirar no vértice
    /// de entrada enquanto ainda estava alguns pixels antes dele, desfazendo o
    /// giro recém-concluído e oscilando entre as duas orientações.
    fn next_hard_vertex_with_release(
        &self,
        from_s: f64,
        threshold: f64,
        released_s: &mut Option<f64>,
    ) -> Option<(f64, usize, f64)> {
        if released_s.is_some_and(|vertex_s| from_s >= vertex_s - EPS) {
            *released_s = None;
        }
        let candidate = self.next_hard_vertex(from_s, threshold)?;
        if let Some(vertex_s) = *released_s {
            if (candidate.0 - vertex_s).abs() <= EPS {
                return self.next_hard_vertex(vertex_s + EPS, threshold);
            }
        }
        Some(candidate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;
    use proptest::prelude::*;

    fn config() -> NavConfig {
        NavConfig {
            v_cruise: 45.0,
            nav_ld_min: 40.0,
            nav_ld_max: 120.0,
            nav_k_ld: 1.5,
            vertex_turn_angle: 20.0_f64.to_radians(),
            vertex_tol: 8.0,
            turn_stop_angle: 60.0_f64.to_radians(),
            turn_resume_angle: 20.0_f64.to_radians(),
            goal_tolerance: 6.0,
            attach_dist: 25.0,
            support_switch: SupportSwitchConfig::default(),
            max_frame_speed: 1500.0,
            max_accel: 180.0,
            max_decel: None,
            max_omega: 1.2,
            gait_yaw_rate: 0.12,
            yaw_table: None,
            motor: None,
            v_giro_max: 1.0,
        }
    }

    fn open_world() -> World {
        World::build(
            crate::world::WorldConfig {
                screen: crate::geometry::Rect::new(
                    Vec2::new(-500.0, -500.0),
                    Vec2::new(1500.0, 1500.0),
                )
                .expect("screen"),
                windows: Vec::new(),
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world")
    }

    #[test]
    fn turning_in_place_limits_omega_to_gait_yaw_rate() {
        let world = open_world();
        let cfg = config();
        let dt = 1.0 / 60.0;

        let mut general = Navigator {
            command: NavCommand::Goal {
                rail: "test".into(),
                s: 400.0,
            },
            path: vec![Vec2::new(0.0, 0.0), Vec2::new(400.0, 0.0)],
            turning_target: Some(std::f64::consts::FRAC_PI_2),
            turning_exit: cfg.turn_resume_angle,
            ..Navigator::default()
        };
        let positive = general
            .update(&world, Body::new(Vec2::new(20.0, 0.0), 0.0), &cfg, dt, 1)
            .expect("giro geral");
        assert_eq!(positive.state, NavState::Turning);
        assert_eq!(positive.v_des, 0.0);
        assert!(
            (positive.omega_des - cfg.gait_yaw_rate).abs() < 1e-12,
            "erro de 90° no giro geral comandou {:.6}, esperado {:.6}",
            positive.omega_des,
            cfg.gait_yaw_rate
        );
        assert!(positive.omega_des.abs() < cfg.max_omega);

        let mut negative_turn = Navigator {
            command: NavCommand::Goal {
                rail: "test".into(),
                s: 400.0,
            },
            path: vec![Vec2::new(0.0, 0.0), Vec2::new(400.0, 0.0)],
            turning_target: Some(-std::f64::consts::FRAC_PI_2),
            turning_exit: cfg.turn_resume_angle,
            ..Navigator::default()
        };
        let negative = negative_turn
            .update(&world, Body::new(Vec2::new(20.0, 0.0), 0.0), &cfg, dt, 1)
            .expect("giro geral negativo");
        assert_eq!(negative.state, NavState::Turning);
        assert!(
            (negative.omega_des + cfg.gait_yaw_rate).abs() < 1e-12,
            "erro de -90° comandou {:.6}",
            negative.omega_des
        );

        let mut braking = Navigator {
            command: NavCommand::Goal {
                rail: "test".into(),
                s: 400.0,
            },
            path: vec![Vec2::new(0.0, 0.0), Vec2::new(400.0, 0.0)],
            turning_target: Some(std::f64::consts::FRAC_PI_2),
            turning_exit: cfg.turn_resume_angle,
            ..Navigator::default()
        };
        let mut moving = Body::new(Vec2::new(20.0, 0.0), 0.0);
        moving.vel = cfg.v_giro_max;
        let held = braking
            .update(&world, moving, &cfg, dt, 1)
            .expect("giro com velocidade ainda alta");
        assert_eq!(held.state, NavState::Turning);
        assert_eq!(held.v_des, 0.0);
        assert_eq!(held.omega_des, 0.0);

        // turn_stop em π impede o giro geral de capturar o vértice quando o
        // rumo já está perto da aresta de saída.
        let mut vertex_cfg = cfg.clone();
        vertex_cfg.turn_stop_angle = PI;
        let corner = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, -100.0),
        ];
        let mut hard = Navigator {
            command: NavCommand::Goal {
                rail: "test".into(),
                s: 200.0,
            },
            path: corner.clone(),
            ..Navigator::default()
        };
        let saturated = hard
            .update(
                &world,
                Body::new(Vec2::new(93.0, 0.0), 0.0),
                &vertex_cfg,
                dt,
                1,
            )
            .expect("vértice duro");
        assert_eq!(saturated.state, NavState::Turning);
        assert_eq!(saturated.v_des, 0.0);
        assert!(
            (saturated.omega_des + cfg.gait_yaw_rate).abs() < 1e-12,
            "vértice de 90° comandou {:.6}, esperado {:.6}",
            saturated.omega_des,
            -cfg.gait_yaw_rate
        );

        let mut proportional = Navigator {
            command: NavCommand::Goal {
                rail: "test".into(),
                s: 200.0,
            },
            path: corner,
            ..Navigator::default()
        };
        let error = 0.10;
        let partial = proportional
            .update(
                &world,
                Body::new(Vec2::new(93.0, 0.0), -std::f64::consts::FRAC_PI_2 + error),
                &vertex_cfg,
                dt,
                1,
            )
            .expect("vértice com erro pequeno");
        assert_eq!(partial.state, NavState::Turning);
        assert!(
            (partial.omega_des + error).abs() < 1e-12,
            "erro {:.3} rad abaixo da taxa da marcha deve passar inteiro, veio {:.6}",
            error,
            partial.omega_des
        );
        assert!(error < cfg.gait_yaw_rate);
        assert!(error > 5.0_f64.to_radians());
    }

    #[test]
    fn gait_yaw_rate_must_be_positive_and_within_the_body_ceiling() {
        let mut nav = config();
        nav.gait_yaw_rate = 0.0;
        assert!(nav.validate().is_err());
        nav.gait_yaw_rate = -0.12;
        assert!(nav.validate().is_err());
        nav.gait_yaw_rate = f64::NAN;
        assert!(nav.validate().is_err());
        nav.gait_yaw_rate = nav.max_omega;
        assert!(nav.validate().is_ok());
        nav.gait_yaw_rate = nav.max_omega + 1e-9;
        assert!(nav.validate().is_err());
    }

    #[test]
    fn forward_follow_on_closed_rail_visits_the_zero_vertex_before_closing() {
        let world = World::build(
            crate::world::WorldConfig {
                screen: crate::geometry::Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0))
                    .expect("screen"),
                windows: Vec::new(),
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let projection = world
            .project_visible("screen", Vec2::new(1200.0, 280.0))
            .expect("projection on top edge");
        let path = follow_path(&world, &projection, 1).expect("closed follow path");
        assert!(
            path.iter()
                .any(|point| point.dist(Vec2::new(280.0, 280.0)) < 1e-9),
            "the path must include the s=0 seam vertex"
        );
        assert!(
            path.windows(2)
                .all(|edge| world.segment_is_visible(edge[0], edge[1])),
            "every path edge must lie on a visible rail: {path:?}"
        );
    }

    #[test]
    fn replan_leaves_a_follow_rail_when_the_body_point_is_occluded() {
        let rect = |x, y, w, h| {
            crate::geometry::Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
        };
        let world = World::build(
            crate::world::WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: vec![
                    crate::world::Window {
                        id: "mobile".into(),
                        rect: rect(1000.0, 700.0, 600.0, 400.0),
                        z: 1,
                    },
                    crate::world::Window {
                        id: "occluder".into(),
                        rect: rect(1050.0, 650.0, 400.0, 300.0),
                        z: 2,
                    },
                ],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let body = Vec2::new(1055.75, 700.0);
        let hidden_projection = world
            .project_full("window:mobile", body)
            .expect("projection on the complete mobile rail");
        assert!(!world
            .rail("window:mobile")
            .expect("mobile rail")
            .is_visible(hidden_projection.s));
        let nearest_mobile_visible = world
            .project_visible("window:mobile", body)
            .expect("visible edge of mobile rail");
        assert!(nearest_mobile_visible.distance <= config().attach_dist);
        let replacement = nearest_visible_projection_excluding(&world, body, "window:mobile")
            .expect("another visible rail must be available");
        assert_eq!(replacement.rail_id, "window:occluder");
        let mut navigator = Navigator {
            command: NavCommand::Follow {
                rail: "window:mobile".into(),
                dir: 1,
            },
            state: NavState::Following,
            support: SupportFrame::Surface("mobile".into()),
            ..Navigator::default()
        };
        let graph = NavigationGraph::build(&world);
        navigator
            .replan_or_reenter_with_graph(&world, &graph, body, &config())
            .expect("replan after the body's actual support point is occluded");
        assert_eq!(
            navigator.command,
            NavCommand::Follow {
                rail: "window:occluder".into(),
                dir: 1
            }
        );
        assert!(navigator.reentering);
        assert_eq!(navigator.reenter_rail.as_deref(), Some("window:occluder"));
        assert_eq!(navigator.support, SupportFrame::World);
    }

    #[test]
    fn released_hard_vertex_is_skipped_until_the_body_passes_it() {
        let points = [
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 100.0),
            Vec2::new(200.0, 100.0),
        ];
        let path = PathMetric::new(&points);
        let mut released = Some(100.0);
        let next = path
            .next_hard_vertex_with_release(99.0, 20.0_f64.to_radians(), &mut released)
            .expect("next corner after released vertex");
        assert!((next.0 - 200.0).abs() < 1e-9);
        assert_eq!(released, Some(100.0));

        let _ = path.next_hard_vertex_with_release(101.0, 20.0_f64.to_radians(), &mut released);
        assert_eq!(
            released, None,
            "release expires once the projection passes the vertex"
        );
    }

    #[test]
    fn point_after_vertex_is_not_treated_as_the_incoming_segment() {
        let rail = crate::world::Rail {
            id: "L".into(),
            surface: SurfaceRef::Screen,
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 10.0),
            ],
            closed: false,
            segment_lengths: vec![10.0, 10.0],
            cumulative: vec![0.0, 10.0, 20.0],
            total_length: 20.0,
            visible: vec![crate::world::VisibleInterval {
                start: 0.0,
                end: 20.0,
            }],
        };
        assert_eq!(point_segment_index(&rail, 10.0), 0);
        assert_eq!(point_segment_index(&rail, 10.0 + 5e-10), 1);
    }

    #[test]
    fn lookahead_uses_measured_speed_but_omega_uses_commanded_speed() {
        let world = World::build(
            crate::world::WorldConfig {
                screen: crate::geometry::Rect::new(Vec2::new(0.0, 0.0), Vec2::new(2400.0, 1800.0))
                    .expect("screen"),
                windows: Vec::new(),
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let start = Vec2::new(500.0, 500.0);
        let end = start + Vec2::new(100.0, 100.0 * 30.0_f64.to_radians().tan());
        let mut navigator = Navigator {
            command: NavCommand::Follow {
                rail: "screen".into(),
                dir: 1,
            },
            state: NavState::Following,
            path: vec![start, end],
            ..Navigator::default()
        };
        let mut body = Body::new(start, 0.0);

        let from_rest = navigator
            .update(&world, body, &config(), 1.0 / 60.0, 1)
            .expect("nav from rest");
        assert!((from_rest.v_des - 4.8).abs() < 1e-12);
        assert!((from_rest.nav_ld - 40.0).abs() < 1e-9);
        assert!((from_rest.omega_des - 0.12).abs() < 1e-9);

        body.vel = 40.0;
        let while_moving = navigator
            .update(&world, body, &config(), 1.0 / 60.0, 2)
            .expect("nav while moving");
        assert!((while_moving.nav_ld - 60.0).abs() < 1e-9);
        assert!((while_moving.v_des - 7.2).abs() < 1e-12);
        assert!((while_moving.omega_des - 0.12).abs() < 1e-9);
    }

    #[test]
    fn pure_pursuit_reference_case_is_001_and_045() {
        let curvature = pure_pursuit_curvature(30.0_f64.to_radians(), 100.0);
        assert!((curvature - 0.01).abs() < 1e-12);
        assert!((45.0 * curvature - 0.45).abs() < 1e-12);
        assert!(pure_pursuit_curvature(-30.0_f64.to_radians(), 100.0) < 0.0);
    }

    #[test]
    fn wrap_heading_preserves_direction_of_turn() {
        assert!((wrap_pi(PI + 0.1) + PI - 0.1).abs() < 1e-12);
    }

    #[test]
    fn hard_vertex_is_classified_and_braking_distance_matches_spec() {
        let path = [
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 100.0),
        ];
        let metric = PathMetric::new(&path);
        assert!(metric
            .next_hard_vertex(0.0, config().vertex_turn_angle)
            .is_some());
        let stop = 45.0_f64.powi(2) / (2.0 * 144.0);
        assert!((stop - 7.03125).abs() < 1e-12);
    }

    #[test]
    fn fifteen_degree_corner_is_smooth() {
        let angle = 15.0_f64.to_radians();
        let path = [
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0 + 100.0 * angle.cos(), 100.0 * angle.sin()),
        ];
        let metric = PathMetric::new(&path);
        assert!(metric
            .next_hard_vertex(0.0, config().vertex_turn_angle)
            .is_none());
    }

    #[test]
    fn initial_goal_uses_reentry_connector_even_inside_attach_distance() {
        let rect = |x, y, w, h| {
            crate::geometry::Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
        };
        let world = World::build(
            crate::world::WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: vec![crate::world::Window {
                    id: "w".into(),
                    rect: rect(600.0, 600.0, 800.0, 500.0),
                    z: 1,
                }],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let body_pos = Vec2::new(700.0, 610.0);
        let mut navigator = Navigator::default();
        navigator
            .issue(
                &world,
                body_pos,
                NavCommand::Goal {
                    rail: "window:w".into(),
                    s: 100.0,
                },
                &config(),
            )
            .expect("goal");

        let nearest = world
            .nearest_visible_projection(body_pos)
            .expect("projection");
        assert!(nearest.distance > 0.0 && nearest.distance < config().attach_dist);
        assert_eq!(navigator.state, NavState::Reentering);
        assert!(navigator.reentering);
        assert_eq!(navigator.support, SupportFrame::World);
        assert!((navigator.reentry_connector_len() - nearest.distance).abs() < 1e-9);
        assert_eq!(navigator.path.first().copied(), Some(body_pos));
        assert!(navigator.path[1].dist(body_pos) > 0.0);
    }

    #[test]
    fn connector_shorter_than_path_dedup_tolerance_is_not_marked_as_reentry() {
        let rect = |x, y, w, h| {
            crate::geometry::Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
        };
        let world = World::build(
            crate::world::WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: Vec::new(),
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let body_pos = Vec2::new(380.0, 280.0 + 5e-9);
        let mut navigator = Navigator::default();
        navigator
            .issue(
                &world,
                body_pos,
                NavCommand::Goal {
                    rail: "screen".into(),
                    s: 200.0,
                },
                &config(),
            )
            .expect("goal");
        assert_eq!(navigator.state, NavState::Following);
        assert!(!navigator.reentering);
        assert_eq!(navigator.reentry_connector_len(), 0.0);
    }

    #[test]
    fn sample_recording_includes_turning_and_blocked_states() {
        let mut nav = Navigator::default();
        let world = World::build(
            crate::world::WorldConfig {
                screen: crate::geometry::Rect::new(Vec2::new(0.0, 0.0), Vec2::new(1800.0, 1400.0))
                    .expect("screen"),
                windows: vec![crate::world::Window {
                    id: "w".into(),
                    rect: crate::geometry::Rect::new(
                        Vec2::new(600.0, 500.0),
                        Vec2::new(1000.0, 900.0),
                    )
                    .expect("window"),
                    z: 1,
                }],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        nav.issue(
            &world,
            Vec2::new(1000.0, 700.0),
            NavCommand::Goal {
                rail: "window:w".into(),
                s: 1000.0,
            },
            &config(),
        )
        .expect("goal");
        let body = Body::new(Vec2::new(1000.0, 700.0), -std::f64::consts::PI / 2.0);
        let turn = nav
            .update(&world, body, &config(), 1.0 / 60.0, 1)
            .expect("turn output");
        assert_eq!(turn.state, NavState::Turning);
        assert_eq!(nav.samples().len(), 1);
    }

    #[test]
    fn rigid_window_move_translates_body_and_all_foot_anchors_before_step() {
        let species_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron");
        let species = crate::scenario::load_species(&species_path).expect("species");
        let screen =
            crate::geometry::Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).expect("screen");
        let window_rect =
            crate::geometry::Rect::new(Vec2::new(600.0, 600.0), Vec2::new(1400.0, 1100.0))
                .expect("window");
        let mut world = World::build(
            crate::world::WorldConfig {
                screen,
                windows: vec![crate::world::Window {
                    id: "mobile".into(),
                    rect: window_rect,
                    z: 1,
                }],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            crate::world::calculate_r_max(&species.gait.legs),
        )
        .expect("world");
        let start = Vec2::new(900.0, 600.0);
        let mut simulation = Simulation::new(
            Body::new(start, 0.0),
            spider_core::body::BodyLimits {
                max_accel: species.nav.max_accel,
                max_decel: species.nav.max_decel,
                max_omega: species.nav.max_omega,
            },
            species.gait.clone(),
            1.0 / 60.0,
        )
        .expect("simulation");
        let before_body = simulation.body.pos;
        let before_feet = simulation
            .legs
            .iter()
            .map(|leg| leg.foot_world())
            .collect::<Vec<_>>();
        let mut navigator = Navigator {
            command: NavCommand::Follow {
                rail: "window:mobile".into(),
                dir: 1,
            },
            state: NavState::Following,
            support: SupportFrame::Surface("mobile".into()),
            ..Navigator::default()
        };

        let delta = Vec2::new(10.0, 0.0);
        let change = world
            .replace_window(crate::world::Window {
                id: "mobile".into(),
                rect: crate::geometry::Rect::new(window_rect.min + delta, window_rect.max + delta)
                    .expect("moved window"),
                z: 1,
            })
            .expect("rigid move");
        let carried = navigator
            .reconcile_window_change(&world, &change, &mut simulation, 1.0 / 60.0, &species.nav)
            .expect("reconcile");
        assert!(carried, "a janela deveria transportar a aranha");
        assert!(simulation.body.pos.dist(before_body + delta) < 1e-9);
        for (leg, before) in simulation.legs.iter().zip(before_feet) {
            assert!(leg.foot_world().dist(before + delta) < 1e-9);
        }
        assert_eq!(navigator.support, SupportFrame::Surface("mobile".into()));
    }

    #[test]
    fn explicit_release_reenters_even_when_nearest_rail_is_within_attach_distance() {
        let species_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron");
        let species = crate::scenario::load_species(&species_path).expect("species");
        let rect = |x, y, w, h| {
            crate::geometry::Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
        };
        let window_rect = rect(500.0, 300.0, 500.0, 400.0);
        let mut world = World::build(
            crate::world::WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: vec![crate::world::Window {
                    id: "mobile".into(),
                    rect: window_rect,
                    z: 1,
                }],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            crate::world::calculate_r_max(&species.gait.legs),
        )
        .expect("world");
        let body_pos = Vec2::new(700.0, 300.0);
        let mut simulation = Simulation::new(
            Body::new(body_pos, 0.0),
            spider_core::body::BodyLimits {
                max_accel: species.nav.max_accel,
                max_decel: species.nav.max_decel,
                max_omega: species.nav.max_omega,
            },
            species.gait.clone(),
            1.0 / 60.0,
        )
        .expect("simulation");
        let mut navigator = Navigator {
            command: NavCommand::Follow {
                rail: "window:mobile".into(),
                dir: 1,
            },
            state: NavState::Following,
            support: SupportFrame::Surface("mobile".into()),
            ..Navigator::default()
        };
        let before_body = simulation.body.pos;
        let before_feet = simulation
            .legs
            .iter()
            .map(|leg| leg.foot_world())
            .collect::<Vec<_>>();

        let change = world.close_window("mobile").expect("close");
        let carried = navigator
            .reconcile_window_change(&world, &change, &mut simulation, 1.0 / 60.0, &species.nav)
            .expect("reconcile close");
        assert!(!carried, "fechar uma janela não pode transportar a aranha");
        assert_eq!(
            simulation.body.pos, before_body,
            "soltar deve manter a posição do corpo"
        );
        for (leg, before) in simulation.legs.iter().zip(before_feet) {
            assert_eq!(
                leg.foot_world(),
                before,
                "soltar deve manter as âncoras mundiais"
            );
        }
        navigator
            .replan_or_reenter(&world, simulation.body.pos, &species.nav)
            .expect("replan");

        let nearest = world
            .nearest_visible_projection(body_pos)
            .expect("screen rail");
        assert!(
            nearest.distance <= species.nav.attach_dist,
            "pré-condição: trilho está perto"
        );
        assert_eq!(navigator.state, NavState::Reentering);
        assert!(navigator.reentering);
        assert_eq!(navigator.support, SupportFrame::World);
        assert!((navigator.reentry_connector_len() - nearest.distance).abs() < 1e-9);
        assert_eq!(
            simulation.body.pos, body_pos,
            "replanejar não pode teletransportar o corpo"
        );
    }

    fn shared_t_world() -> World {
        let rect = |x, y, w, h| {
            crate::geometry::Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
        };
        World::build(
            crate::world::WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: vec![
                    crate::world::Window {
                        id: "left".into(),
                        rect: rect(600.0, 600.0, 600.0, 400.0),
                        z: 1,
                    },
                    crate::world::Window {
                        id: "right".into(),
                        rect: rect(1200.0, 800.0, 400.0, 400.0),
                        z: 2,
                    },
                ],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.317672,
        )
        .expect("world")
    }

    fn planned_t_transfer(
        world: &World,
        graph: &NavigationGraph,
        cfg: &NavConfig,
        start: Vec2,
    ) -> Navigator {
        let mut navigator = Navigator {
            support: SupportFrame::Surface("left".into()),
            ..Navigator::default()
        };
        navigator
            .issue_with_graph(
                world,
                graph,
                start,
                NavCommand::Goal {
                    rail: "window:right".into(),
                    s: 200.0,
                },
                cfg,
            )
            .expect("rota do trilho esquerdo para o direito");
        navigator
    }

    #[test]
    fn surface_switch_preserves_exact_world_positions() {
        let species_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron");
        let species = crate::scenario::load_species(&species_path).expect("species");
        let world = shared_t_world();
        let start = Vec2::new(1200.0, 800.0);
        let simulation = Simulation::new(
            Body::new(start, 0.0),
            spider_core::body::BodyLimits {
                max_accel: species.nav.max_accel,
                max_decel: species.nav.max_decel,
                max_omega: species.nav.max_omega,
            },
            species.gait,
            1.0 / 60.0,
        )
        .expect("simulation");
        let before_body = simulation.body.pos;
        let before_feet = simulation
            .legs
            .iter()
            .map(|leg| leg.foot_world())
            .collect::<Vec<_>>();
        let graph = NavigationGraph::build(&world);
        let mut navigator = planned_t_transfer(&world, &graph, &species.nav, start);
        assert!(navigator.try_switch_surface(
            &world,
            &graph,
            &simulation,
            "window:right",
            &species.nav
        ));
        assert_eq!(navigator.support, SupportFrame::Surface("right".into()));
        assert_eq!(simulation.body.pos, before_body);
        for (leg, before) in simulation.legs.iter().zip(before_feet) {
            assert_eq!(leg.foot_world(), before);
        }
    }

    #[test]
    fn reversal_requested_by_a_new_route_still_respects_dwell() {
        let world = shared_t_world();
        let graph = NavigationGraph::build(&world);
        let cfg = config();
        let node = Vec2::new(1200.0, 800.0);
        let mut navigator = planned_t_transfer(&world, &graph, &cfg, node);
        assert!(navigator.advance_planned_support(&world, &graph, node, 1, &cfg));
        navigator
            .issue_with_graph(
                &world,
                &graph,
                node,
                NavCommand::Goal {
                    rail: "window:left".into(),
                    s: 700.0,
                },
                &cfg,
            )
            .expect("rota de volta");
        assert!(!navigator.advance_planned_support(&world, &graph, node, 60, &cfg));
        assert!(navigator.advance_planned_support(&world, &graph, node, 61, &cfg));
        assert_eq!(navigator.support, SupportFrame::Surface("left".into()));
    }

    fn jitter_at_shared_node(offsets: impl Iterator<Item = f64>) -> Result<u64, String> {
        let world = shared_t_world();
        let graph = NavigationGraph::build(&world);
        let cfg = config();
        let start = Vec2::new(1200.0, 799.0);
        let mut navigator = planned_t_transfer(&world, &graph, &cfg, start);
        let mut history = crate::invariants::SupportHistory::default();
        for (i, dy) in offsets.enumerate() {
            let tick = i as u64 + 1;
            let before = navigator.support.clone();
            navigator.update_with_graph(
                &world,
                &graph,
                Body::new(start + Vec2::new(0.0, dy), 0.0),
                &cfg,
                1.0 / 60.0,
                tick,
            )?;
            crate::invariants::check_no_support_flapping(
                &mut history,
                &before,
                &navigator.support,
                tick,
                cfg.support_switch.min_dwell_ticks,
                false,
            )?;
        }
        Ok(navigator.transfer_count)
    }

    #[test]
    fn jitter_at_shared_node_transfers_once_in_five_hundred_ticks() {
        assert_eq!(
            jitter_at_shared_node([-1.0, 1.0].into_iter().cycle().take(500)),
            Ok(1)
        );
    }

    proptest! {
        #[test]
        fn random_jitter_at_shared_node_never_flaps(
            offsets in prop::collection::vec(-1.0_f64..=1.0, 1..24)
        ) {
            prop_assert!(jitter_at_shared_node(offsets.into_iter()).is_ok_and(|count| count <= 1));
        }
    }

    #[test]
    fn invalid_angular_limits_outside_pi_are_rejected() {
        let mut nav = config();
        nav.turn_stop_angle = std::f64::consts::TAU;
        assert!(nav.validate().is_err());
    }

    #[test]
    fn projection_tie_prefers_smallest_path_s_at_corner() {
        let path = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
        ];
        let projection = PathMetric::new(&path).project(Vec2::new(10.0, 0.0));
        assert!((projection.s - 10.0).abs() < 1e-12);
    }

    fn motor_candidate_config() -> NavConfig {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        crate::scenario::load_species(&root.join("species/generic.ron"))
            .expect("species")
            .nav
    }

    fn interior_corner(sign: f64) -> Navigator {
        Navigator {
            command: NavCommand::Goal {
                rail: "test".into(),
                s: 200.0,
            },
            state: NavState::Following,
            path: vec![
                Vec2::new(500.0, 600.0),
                Vec2::new(600.0, 600.0),
                Vec2::new(600.0, 600.0 + sign * 100.0),
            ],
            ..Navigator::default()
        }
    }

    #[test]
    fn candidate_reaches_interior_vertex_before_turning_in_either_direction() {
        let world = open_world();
        let graph = NavigationGraph::build(&world);
        let cfg = motor_candidate_config();
        let dt = 1.0 / 60.0;
        let limits = spider_core::body::BodyLimits {
            max_accel: cfg.max_accel,
            max_decel: cfg.max_decel,
            max_omega: cfg.max_omega,
        };
        for sign in [-1.0, 1.0] {
            let mut nav = interior_corner(sign);
            let corner = nav.path[1];
            let mut body = Body::new(nav.path[0], 0.0);
            let mut translation_ticks = 0_u64;
            let mut travelled = 0.0;
            let mut yaw = 0.0;
            let mut turn_events = 0;
            let mut turning = false;
            for tick in 1..=3000 {
                let output = nav
                    .update_with_graph(&world, &graph, body, &cfg, dt, tick)
                    .expect("navigation");
                if output.state == NavState::Arrived {
                    break;
                }
                let before = body.pos;
                body.update(output.v_des, output.omega_des, dt, limits)
                    .expect("body step");
                let is_yaw = output.state == NavState::Turning && body.omega.abs() > 1e-8;
                if is_yaw {
                    assert!(body.vel.abs() < 1e-8);
                    if !turning {
                        turn_events += 1;
                        assert!(body.pos.dist(corner) <= 0.05 + 1e-8);
                    }
                    yaw += body.omega * dt;
                } else {
                    translation_ticks += 1;
                }
                turning = is_yaw;
                travelled += before.dist(body.pos);
                assert!(output.cross_track_error <= 0.1);
            }
            assert_eq!(nav.state, NavState::Arrived);
            assert_eq!(turn_events, 1);
            assert!((yaw - sign * std::f64::consts::FRAC_PI_2).abs() < 1e-6);
            assert!(travelled / (cfg.v_cruise * translation_ticks as f64 * dt) >= 0.8);
        }
    }

    #[test]
    fn candidate_at_interior_vertex_does_not_skip_the_hard_turn() {
        let world = open_world();
        let cfg = motor_candidate_config();
        let mut nav = interior_corner(1.0);
        let body = Body::new(nav.path[1], 0.0);
        let output = nav.update(&world, body, &cfg, 1.0 / 60.0, 1).expect("turn");
        assert_eq!(output.state, NavState::Turning);
        assert!(nav
            .turning_vertex_s
            .is_some_and(|s| (s - 100.0).abs() < 1e-8));
    }

    #[test]
    fn attached_closed_loop_refresh_keeps_small_cross_track_as_following() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let fixture =
            crate::scenario::load_scenario(&root.join("scenarios/world/rail_loop_window.ron"))
                .expect("loop fixture");
        let cfg = motor_candidate_config();
        let world = World::build(fixture.world.try_into().expect("world config"), 269.317672)
            .expect("world");
        let graph = NavigationGraph::build(&world);
        let mut nav = Navigator::default();
        nav.issue_with_graph(
            &world,
            &graph,
            Vec2::new(1200.0, 700.0),
            NavCommand::Follow {
                rail: "window:main".into(),
                dir: 1,
            },
            &cfg,
        )
        .expect("loop route");
        // On the final straight, 15 px before the old seam; no support was lost.
        let mut body = Body::new(Vec2::new(1185.0, 700.02), 0.0);
        body.vel = cfg.v_cruise;
        let output = nav
            .update_with_graph(&world, &graph, body, &cfg, 1.0 / 60.0, 1)
            .expect("loop refresh");
        assert_eq!(output.state, NavState::Following);
        assert!(!nav.reentering);
        assert!(nav.reentry_connector_len() <= 1e-8);
        assert!(output.v_des >= cfg.v_cruise * 0.8);
        assert!(nav.turning_target.is_none());
    }

    #[test]
    fn hard_vertex_turn_releases_vertex_and_targets_outgoing_segment() {
        let mut nav = Navigator {
            command: NavCommand::Goal {
                rail: "test".into(),
                s: 200.0,
            },
            state: NavState::Turning,
            path: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(100.0, 0.0),
                Vec2::new(100.0, 100.0),
            ],
            turning_target: Some(std::f64::consts::FRAC_PI_2),
            turning_exit: 5.0_f64.to_radians(),
            turning_vertex_s: Some(100.0),
            ..Navigator::default()
        };
        let output = nav
            .update(
                &World::build(
                    crate::world::WorldConfig {
                        screen: crate::geometry::Rect::new(
                            Vec2::new(-500.0, -500.0),
                            Vec2::new(1500.0, 1500.0),
                        )
                        .expect("screen"),
                        windows: Vec::new(),
                        rail_offset: 0.0,
                        margin_extra: 10.0,
                    },
                    269.3,
                )
                .expect("world"),
                Body::new(Vec2::new(92.0, 0.0), std::f64::consts::FRAC_PI_2),
                &config(),
                1.0 / 60.0,
                1,
            )
            .expect("nav update");
        assert_eq!(output.state, NavState::Following);
        assert!(
            output.target.expect("target do PP").y > 0.0,
            "o alvo deve estar no segmento de saída"
        );
    }

    proptest! {
        #[test]
        fn pure_pursuit_converges_from_within_100px_and_under_90deg(
            start_x in 700.0f64..1000.0,
            offset in 0.0f64..100.0,
            heading in -1.55f64..1.55,
        ) {
            let species_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../species/generic.ron");
            let species = crate::scenario::load_species(&species_path).expect("species");
            let rect = |x, y, width, height| crate::geometry::Rect::new(
                Vec2::new(x, y), Vec2::new(x + width, y + height),
            ).expect("rect");
            let world = World::build(crate::world::WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: vec![crate::world::Window {
                    id: "w".into(), rect: rect(600.0, 500.0, 600.0, 400.0), z: 1,
                }],
                rail_offset: 0.0,
                margin_extra: 10.0,
            }, crate::world::calculate_r_max(&species.gait.legs)).expect("world");
            let start = Vec2::new(start_x, 500.0 + offset);
            let goal_s = 500.0;
            let limits = spider_core::body::BodyLimits {
                max_accel: species.nav.max_accel,
                max_decel: species.nav.max_decel,
                max_omega: species.nav.max_omega,
            };
            let dt = 1.0 / 60.0;
            let mut body = Body::new(start, heading);
            let mut navigator = Navigator::default();
            navigator.issue(
                &world, start,
                NavCommand::Goal { rail: "window:w".into(), s: goal_s },
                &species.nav,
            ).expect("goal");
            let mut final_cross_track = f64::INFINITY;
            let graph = NavigationGraph::build(&world);
            // O conector pode exigir dois giros estacionários antes da reta.
            for tick in 0..48_000 {
                let output = navigator.update_with_graph(&world, &graph, body, &species.nav, dt, tick + 1)
                    .expect("nav update");
                final_cross_track = output.cross_track_error;
                if output.state == NavState::Arrived { break; }
                body.update(output.v_des, output.omega_des, dt, limits).expect("body update");
            }
            prop_assert_eq!(
                navigator.state,
                NavState::Arrived,
                "navegação não chegou: start=({:.3},{:.3}), heading={:.6}, pos={:?}, heading_final={:.6}, vel={:.6}, cross_track={:.6}, path={:?}, reentering={}",
                start_x, 500.0 + offset, heading, body.pos, body.heading, body.vel, final_cross_track, navigator.path, navigator.reentering,
            );
            prop_assert!(final_cross_track < 5.0, "erro transversal final {:.4}px", final_cross_track);
        }
    }
}
