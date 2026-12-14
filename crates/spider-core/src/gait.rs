//! Marcha tetrápode data-driven, com apoio imutável e transições por grupo.
use crate::body::{Body, BodyError, BodyLimits};
use crate::brake_reach::{BrakeChoice, BrakeReach, ReachModel};
use crate::geometry::convex_hull;
use crate::ik::two_bone::TwoBoneSolution;
use crate::invariants::{
    check_hip_inside_body_contour, check_home_reach_ratio, check_ik_foot_matches_anchor,
    check_leg_reach, check_min_segment_clearance, check_segments_do_not_cross,
    check_stance_foot_immobile, check_step_length, check_step_speed, check_support_polygon,
    check_transition_cooldown, check_two_bone, Violation,
};
use crate::leg::{Leg, LegConfig, LegMode};
use crate::walk_phase::{WalkPhase, WalkPhaseConfig};
use crate::Vec2;
use std::collections::BTreeSet;

const INVARIANT_TOL: f64 = 1e-9;
const MINIMUM_STANCE: usize = 4;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

// Carry the original straight foot target to the same relative pose on an
// arc. Translation uses heading at the beginning of each tick, as Body::update.
// This is a placement hypothesis only; the full spatial auditor is authoritative.
fn curved_contact_target(body: Body, target: Vec2, speed: f64, horizon: f64, dt: f64) -> Vec2 {
    if body.omega.abs() <= 1e-8 || horizon <= 0.0 {
        return target;
    }
    let ticks = (horizon / dt).ceil();
    let half_step = 0.5 * body.omega * dt;
    let half_turn = ticks * half_step;
    let sum = if half_step.abs() < 1e-8 {
        // Stable limit, including near-zero angular velocity.
        ticks
    } else {
        half_turn.sin() / half_step.sin()
    };
    let arc = Vec2::from_angle(body.heading + (ticks - 1.0) * half_step).scale(speed * dt * sum);
    let straight = Vec2::from_angle(body.heading).scale(speed * dt * ticks);
    body.pos + arc + (target - body.pos - straight).rotate(2.0 * half_turn)
}

#[derive(Debug, Clone, PartialEq)]
pub struct GaitGroup {
    pub name: String,
    /// Nomes das patas participantes. A associação não depende da posição no Vec.
    pub leg_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GaitConfig {
    pub groups: Vec<GaitGroup>,
    pub foot_lookahead: f64,
    pub k: f64,
    pub swing_dur_min: f64,
    pub swing_dur_max: f64,
    pub h_max: f64,
    pub max_foot_speed: f64,
    pub emergency_margin: f64,
    pub settle_threshold: f64,
    pub cooldown_ticks: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyContour {
    /// Semi-comprimento do envelope retangular do corpo, em px.
    pub half_length: f64,
    /// Semi-largura do envelope retangular do corpo, em px.
    pub half_width: f64,
}

impl BodyContour {
    fn validate(self) -> bool {
        self.half_length.is_finite()
            && self.half_width.is_finite()
            && self.half_length > 0.0
            && self.half_width > 0.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeciesConfig {
    pub legs: Vec<LegConfig>,
    pub body_contour: BodyContour,
    pub gait: GaitConfig,
    /// Pares vizinhos do mesmo lado que não podem se cruzar.
    pub neighbor_pairs: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegPose {
    pub name: String,
    pub group: String,
    pub hip_world: Vec2,
    pub joint_world: Vec2,
    /// Posição cinemática da ponta do IK.
    pub ik_foot_world: Vec2,
    /// Âncora real do pé; em stance ela fica imóvel no mundo.
    pub foot_world: Vec2,
    pub stance: bool,
    pub swing_height: f64,
    pub bend: crate::ik::two_bone::Bend,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameReport {
    pub tick: u64,
    pub body: Body,
    pub body_contour: BodyContour,
    pub legs: Vec<LegPose>,
    pub support_hull: Vec<Vec2>,
    pub active_group: Option<String>,
    pub violations: Vec<Violation>,
}

/// Observed phase and posture; does not change scheduler state or the hash.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnEntry {
    pub active_group: Option<String>,
    pub last_group: Option<String>,
    pub stance_count: usize,
    pub max_home_error: f64,
    pub settled: bool,
}

/// One-shot residuals, indexed by anatomical name. End offsets are world u,
/// duration offsets seconds, and height offsets u. Existing paths are untouched.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanOverride {
    pub per_leg: Vec<(String, Vec2, f64, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Simulation {
    pub body: Body,
    pub body_limits: BodyLimits,
    pub legs: Vec<Leg>,
    pub gait: GaitConfig,
    pub neighbor_pairs: Vec<(String, String)>,
    pub dt: f64,
    pub tick: u64,
    last_group_started: Option<String>,
    group_order: Vec<String>,
    body_contour: BodyContour,
    trajectory_hash: u64,
    sequential_recenter: bool,
    hold_on_stop: bool,
    brake_reach: Option<BrakeReach>,
    brake_choice: Option<BrakeChoice>,
    resume_choice: Option<BrakeChoice>,
    resume_contact: bool,
    plan_override: Option<PlanOverride>,
    early_start: Option<String>,
    pub(crate) walk_phase: Option<WalkPhase>,
    // Opt-in A7: retain the distance scheduler through translating arcs.
    curve_walk_lead: Option<f64>,
}

impl GaitConfig {
    fn validate(&self) -> Result<(), String> {
        let positive = [
            self.k,
            self.swing_dur_min,
            self.swing_dur_max,
            self.h_max,
            self.max_foot_speed,
        ];
        if positive.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return Err(
                "GaitConfig: k, durações, h_max e max_foot_speed precisam ser positivos".into(),
            );
        }
        if self.swing_dur_min > self.swing_dur_max {
            return Err("GaitConfig: swing_dur_min > swing_dur_max".into());
        }
        if !(self.foot_lookahead.is_finite()
            && self.foot_lookahead >= 0.0
            && self.emergency_margin.is_finite()
            && self.emergency_margin >= 0.0
            && self.settle_threshold.is_finite()
            && self.settle_threshold >= 0.0)
        {
            return Err("GaitConfig: foot_lookahead/margens inválidos".into());
        }
        if self.cooldown_ticks == 0 {
            return Err("GaitConfig: cooldown_ticks precisa ser >= 1".into());
        }
        if self.groups.len() < 2 {
            return Err("GaitConfig: marcha exige ao menos dois grupos".into());
        }
        Ok(())
    }
}

impl Simulation {
    /// Constrói uma simulação e valida as referências de grupo e vizinhança.
    pub fn new(
        body: Body,
        body_limits: BodyLimits,
        species: SpeciesConfig,
        dt: f64,
    ) -> Result<Self, String> {
        if !(dt.is_finite() && dt > 0.0) {
            return Err("dt precisa ser finito e > 0".into());
        }
        if !(body_limits.max_accel.is_finite()
            && body_limits.max_accel > 0.0
            && body_limits.deceleration().is_finite()
            && body_limits.deceleration() > 0.0
            && body_limits.max_omega.is_finite()
            && body_limits.max_omega > 0.0)
        {
            return Err("limites do corpo inválidos".into());
        }
        if !(body.pos.is_finite()
            && body.heading.is_finite()
            && body.vel.is_finite()
            && body.omega.is_finite())
        {
            return Err("estado inicial do corpo não finito".into());
        }
        species.gait.validate()?;
        if !species.body_contour.validate() {
            return Err("contorno do corpo inválido".into());
        }
        if species.legs.len() < MINIMUM_STANCE + 1 {
            return Err("espécie precisa de pelo menos cinco patas".into());
        }

        let mut leg_names = BTreeSet::new();
        for leg in &species.legs {
            if leg.name.is_empty() || !leg_names.insert(leg.name.clone()) {
                return Err(format!("nome de pata vazio ou duplicado: {}", leg.name));
            }
            if !(leg.hip_local.is_finite()
                && leg.home_local.is_finite()
                && leg.l1.is_finite()
                && leg.l2.is_finite()
                && leg.l1 > 0.0
                && leg.l2 > 0.0
                && leg.step_threshold.is_finite()
                && leg.step_threshold > 0.0
                && !leg.group.is_empty())
            {
                return Err(format!("configuração inválida para a pata {}", leg.name));
            }
            check_hip_inside_body_contour(
                &leg.name,
                leg.hip_local,
                species.body_contour.half_length,
                species.body_contour.half_width,
                INVARIANT_TOL,
            )
            .map_err(|v| v.to_string())?;
            check_home_reach_ratio(
                &leg.name,
                leg.hip_local,
                leg.home_local,
                leg.l1 + leg.l2,
                0.70,
                0.85,
                INVARIANT_TOL,
            )
            .map_err(|v| v.to_string())?;
            let d = leg.home_local.dist(leg.hip_local);
            let min_reach = (leg.l1 - leg.l2).abs() + 1e-6;
            let max_reach = leg.l1 + leg.l2 - 1e-6;
            if d < min_reach || d > max_reach {
                return Err(format!(
                    "home da pata {} fora do alcance inicial: d={d:.3}, faixa=[{min_reach:.3}, {max_reach:.3}]",
                    leg.name
                ));
            }
        }

        let mut group_names = BTreeSet::new();
        let mut membership = BTreeSet::new();
        for group in &species.gait.groups {
            if group.name.is_empty() || !group_names.insert(group.name.clone()) {
                return Err(format!("nome de grupo vazio ou duplicado: {}", group.name));
            }
            if group.leg_names.is_empty() {
                return Err(format!("grupo {} sem patas", group.name));
            }
            if species.legs.len().saturating_sub(group.leg_names.len()) < MINIMUM_STANCE {
                return Err(format!(
                    "grupo {} deixaria menos de {MINIMUM_STANCE} patas em stance",
                    group.name
                ));
            }
            let mut local = BTreeSet::new();
            for name in &group.leg_names {
                if !leg_names.contains(name) {
                    return Err(format!(
                        "grupo {} referencia pata inexistente {name}",
                        group.name
                    ));
                }
                if !local.insert(name.clone()) || !membership.insert(name.clone()) {
                    return Err(format!(
                        "pata {name} aparece em mais de um grupo ou repetida"
                    ));
                }
                let cfg = species
                    .legs
                    .iter()
                    .find(|leg| leg.name == *name)
                    .ok_or_else(|| format!("pata {name} não encontrada"))?;
                if cfg.group != group.name {
                    return Err(format!(
                        "pata {name} declara grupo {}, mas foi listada em {}",
                        cfg.group, group.name
                    ));
                }
            }
        }
        if membership.len() != species.legs.len() {
            return Err("todas as patas precisam pertencer exatamente a um grupo".into());
        }

        for (a, b) in &species.neighbor_pairs {
            if a == b || !leg_names.contains(a) || !leg_names.contains(b) {
                return Err(format!("par vizinho inválido: {a}/{b}"));
            }
        }

        // A ordem inicial vem da lista explícita de grupos; não há phase_offset
        // oculto nem aplicação de fase ao agendamento. A fase real é medida nos relatórios.
        let group_order: Vec<String> = species
            .gait
            .groups
            .iter()
            .map(|group| group.name.clone())
            .collect();

        let legs: Vec<Leg> = species
            .legs
            .into_iter()
            .map(|cfg| Leg::new(cfg, body.pos, body.heading))
            .collect();
        let mut sim = Self {
            body,
            body_limits,
            legs,
            gait: species.gait,
            neighbor_pairs: species.neighbor_pairs,
            dt,
            tick: 0,
            last_group_started: None,
            group_order,
            body_contour: species.body_contour,
            trajectory_hash: FNV_OFFSET,
            sequential_recenter: false,
            hold_on_stop: false,
            brake_reach: None,
            brake_choice: None,
            resume_choice: None,
            resume_contact: false,
            plan_override: None,
            early_start: None,
            walk_phase: None,
            curve_walk_lead: None,
        };
        let initial = sim.make_frame(Vec::new())?;
        if !initial.violations.is_empty() {
            return Err(format!(
                "estado inicial viola invariantes: {:?}",
                initial.violations
            ));
        }
        sim.hash_frame(&initial);
        Ok(sim)
    }

    /// Translada todo estado mantido em coordenadas de mundo.
    ///
    /// Esta é a única extensão do contrato mecânico do Estágio 2 permitida
    /// para superfícies móveis. Não altera relógios, modos, heading,
    /// velocidades, duração de swing, cooldowns nem contadores. A operação
    /// é atômica: se qualquer soma produzir coordenada não finita, nada muda.
    pub fn apply_frame_delta(&mut self, delta: Vec2) -> Result<(), String> {
        if !delta.is_finite() {
            return Err("frame_delta precisa ser finito".into());
        }

        let next_body_pos = self.body.pos.add(delta);
        if !next_body_pos.is_finite() {
            return Err("frame_delta produz posição do corpo não finita".into());
        }

        // Pré-validar todos os pontos antes de alterar qualquer estado.
        for leg in &self.legs {
            let translated_is_finite = match leg.mode {
                LegMode::Stance { foot_world } => foot_world.add(delta).is_finite(),
                LegMode::Swing { start, end, .. } => {
                    start.add(delta).is_finite() && end.add(delta).is_finite()
                }
            };
            if !translated_is_finite {
                return Err(format!(
                    "frame_delta produz coordenada não finita na pata {}",
                    leg.config.name
                ));
            }
            if let Some(solution) = leg.last_ik {
                if !solution.joint.add(delta).is_finite() || !solution.foot.add(delta).is_finite() {
                    return Err(format!(
                        "frame_delta produz cache IK não finito na pata {}",
                        leg.config.name
                    ));
                }
            }
        }

        self.body.pos = next_body_pos;
        for leg in &mut self.legs {
            leg.mode = match leg.mode {
                LegMode::Stance { foot_world } => LegMode::Stance {
                    foot_world: foot_world.add(delta),
                },
                LegMode::Swing {
                    start,
                    end,
                    elapsed,
                    duration,
                    h_max,
                } => LegMode::Swing {
                    start: start.add(delta),
                    end: end.add(delta),
                    elapsed,
                    duration,
                    h_max,
                },
            };
            if let Some(solution) = &mut leg.last_ik {
                solution.joint = solution.joint.add(delta);
                solution.foot = solution.foot.add(delta);
            }
        }
        Ok(())
    }

    /// Commit the settled endpoint of an independently preflighted jump.
    /// During flight the owner must not expose this frozen planar state or
    /// call the gait scheduler. This is locomotion, not surface transport.
    /// The caller owns the 960 Hz physical/world proof; this boundary checks
    /// clock, settled endpoint compatibility and the final planar invariants.
    pub fn commit_preflighted_jump(
        &mut self,
        plan: &crate::biomechanics::jump::JumpPlan,
    ) -> Result<FrameReport, String> {
        use crate::biomechanics::jump::SUBSTEPS_PER_TICK;
        const TOL: f64 = 1e-7;
        let first = plan.samples.first().ok_or("empty jump")?;
        let last = plan.samples.last().ok_or("empty jump")?;
        let substeps =
            u64::try_from(plan.samples.len() - 1).map_err(|_| "jump duration overflow")?;
        let stride = u64::from(SUBSTEPS_PER_TICK);
        if self.dt.to_bits() != (1.0_f64 / 60.0).to_bits()
            || !self.turn_entry().settled
            || self.legs.iter().any(|l| {
                l.last_transition_tick
                    .is_some_and(|t| self.tick.saturating_sub(t) < self.gait.cooldown_ticks)
            })
            || substeps == 0
            || !substeps.is_multiple_of(stride)
            || first.velocity.len() > TOL
            || last.velocity.len() > TOL
            || plan.samples.iter().enumerate().any(|(i, s)| {
                s.pose.tick != i as u64
                    || !s.velocity.is_finite()
                    || !s.pose.body.origin.is_finite()
                    || !s.pose.body.yaw.is_finite()
                    || !s.pose.issues.is_empty()
                    || s.pose.legs.len() != self.legs.len()
                    || s.pose
                        .legs
                        .iter()
                        .any(|l| !l.target.is_finite() || l.geometry.is_err())
            })
        {
            return Err("invalid jump clock, samples or entry".into());
        }
        let matches = |sim: &Self, pose: &crate::biomechanics::Frame3D| {
            sim.body.pos.dist(pose.body.origin.xy()) <= TOL
                && (sim.body.heading - pose.body.yaw).abs() <= TOL
                && sim.legs.iter().all(|leg| {
                    pose.legs.iter().any(|p| {
                        p.name == leg.config.name
                            && p.stance
                            && leg.mode.is_stance()
                            && p.target.z.abs() <= TOL
                            && p.target.xy().dist(leg.foot_world()) <= TOL
                    })
                })
        };
        if !matches(self, &first.pose) {
            return Err("jump start anchors do not match simulation".into());
        }
        let mut candidate = self.clone();
        // Reuse the coordinate/cache translation primitive, but record the
        // displacement as a jump with its own clock and hash domain below.
        candidate.apply_frame_delta(last.pose.body.origin.xy() - self.body.pos)?;
        candidate.tick = self
            .tick
            .checked_add(substeps / stride)
            .ok_or("jump tick overflow")?;
        if !matches(&candidate, &last.pose) || !candidate.turn_entry().settled {
            return Err("jump endpoint does not match settled gait".into());
        }
        // Preserve gait bookkeeping: every leg must release and land once.
        // Round the local contact time up to its enclosing canonical tick.
        for leg in &mut candidate.legs {
            let mut previous = true;
            let mut transitions = 0_u64;
            let mut contact = None;
            for sample in &plan.samples {
                let mut matching = sample
                    .pose
                    .legs
                    .iter()
                    .filter(|p| p.name == leg.config.name);
                let p = matching.next().ok_or("missing jump leg")?;
                if matching.next().is_some() {
                    return Err("duplicate jump leg".into());
                }
                if p.stance != previous {
                    transitions += 1;
                    if p.stance {
                        contact = self.tick.checked_add(sample.pose.tick.div_ceil(stride));
                    }
                    previous = p.stance;
                }
            }
            if transitions != 2 || !previous || contact.is_none() {
                return Err("jump leg must release and land exactly once".into());
            }
            leg.transition_count = leg
                .transition_count
                .checked_add(transitions)
                .ok_or("jump transition counter overflow")?;
            leg.last_transition_tick = contact;
        }
        let frame = candidate.initial_frame()?;
        if !frame.violations.is_empty() {
            return Err(format!("jump endpoint violations: {:?}", frame.violations));
        }
        // A distinct event domain: include actual sampled body/foot motion,
        // not a fake sequence of stationary or transported planar frames.
        hash_byte(&mut candidate.trajectory_hash, 0xfe);
        hash_u64(&mut candidate.trajectory_hash, self.tick);
        hash_u64(&mut candidate.trajectory_hash, substeps);
        for s in &plan.samples {
            hash_u64(&mut candidate.trajectory_hash, s.pose.tick);
            for v in [s.pose.body.origin, s.velocity] {
                for n in [v.x, v.y, v.z] {
                    hash_f64(&mut candidate.trajectory_hash, n);
                }
            }
            hash_f64(&mut candidate.trajectory_hash, s.pose.body.yaw);
            for leg in &s.pose.legs {
                for byte in leg.name.bytes() {
                    hash_byte(&mut candidate.trajectory_hash, byte);
                }
                for n in [leg.target.x, leg.target.y, leg.target.z] {
                    hash_f64(&mut candidate.trajectory_hash, n);
                }
                hash_byte(&mut candidate.trajectory_hash, u8::from(leg.stance));
            }
        }
        candidate.hash_frame(&frame);
        *self = candidate;
        Ok(frame)
    }

    /// Read-only next distance-phase group, including while its opposite is airborne.
    #[must_use]
    pub fn residual_phase_group(&self) -> Option<&str> {
        self.walk_phase
            .and_then(|phase| self.group_order.get(phase.group).map(String::as_str))
    }

    /// Candidate group for the next policy tick, without changing the state.
    /// A current reserved/airborne group blocks all new tetrads.
    #[must_use]
    pub fn residual_candidate_group(&self) -> Option<&str> {
        if self.active_group().is_some() {
            return None;
        }
        let tick = self.tick + 1;
        if let Some(phase) = self.walk_phase {
            let name = self.group_order.get(phase.group)?;
            return self.group_can_start(name, tick).then_some(name.as_str());
        }
        let first = self
            .last_group_started
            .as_ref()
            .and_then(|last| self.group_order.iter().position(|name| name == last))
            .map_or(0, |i| (i + 1) % self.group_order.len());
        let mut eligible = (0..self.group_order.len())
            .map(|i| self.group_order[(first + i) % self.group_order.len()].as_str())
            .filter(|name| self.group_can_start(name, tick));
        eligible
            .clone()
            .find(|name| self.group_needs_step(name))
            .or_else(|| eligible.next())
    }

    /// Install only a finite named residual for a single eligible tetrad.
    /// Unused requests expire at the end of the ordinary step, even on error.
    pub fn set_plan_override(&mut self, plan: PlanOverride) -> Result<(), String> {
        let group = self
            .residual_candidate_group()
            .ok_or("no eligible residual tetrad")?;
        let mut names = BTreeSet::new();
        if plan.per_leg.iter().any(|(name, end, dur, h)| {
            !names.insert(name.clone())
                || !end.is_finite()
                || !end.len().is_finite()
                || !dur.is_finite()
                || !h.is_finite()
                || !self
                    .legs
                    .iter()
                    .any(|leg| leg.config.name == *name && leg.config.group == group)
        }) {
            return Err("invalid residual plan".into());
        }
        self.plan_override = Some(plan);
        Ok(())
    }

    /// Request an early launch on the NEXT ordinary motion tick. The group
    /// is checked again after body integration and contact updates. This does
    /// not bypass cooldown, support, stance, reach or the ordinary planner.
    pub fn request_early_start(&mut self, group: &str) -> Result<(), String> {
        if self.active_group().is_some()
            || !self.group_can_start(group, self.tick + 1)
            || self
                .walk_phase
                .is_some_and(|p| self.group_order[p.group] != group)
        {
            return Err("early start requires eligible tetrad".into());
        }
        self.early_start = Some(group.to_owned());
        Ok(())
    }

    /// Experimental one-tick policy input for ALL named legs, including those
    /// of the next tetrad while another tetrad is landing. Only start_group
    /// consumes offsets; its existing contact/cooldown and clamps still apply.
    /// Neither existing requests nor the legacy step are changed.
    pub fn step_with_residuals(
        &mut self,
        desired_v: f64,
        desired_omega: f64,
        plan: PlanOverride,
        early: Option<&str>,
    ) -> Result<FrameReport, String> {
        let mut names = BTreeSet::new();
        if self.plan_override.is_some()
            || self.early_start.is_some()
            || plan.per_leg.iter().any(|(name, end, dur, h)| {
                !names.insert(name.clone())
                    || !end.is_finite()
                    || !end.len().is_finite()
                    || !dur.is_finite()
                    || !h.is_finite()
                    || !self.legs.iter().any(|leg| leg.config.name == *name)
            })
            || early.is_some_and(|group| {
                !self.group_order.iter().any(|name| name == group)
                    || self
                        .walk_phase
                        .is_some_and(|p| self.group_order[p.group] != group)
            })
        {
            return Err("invalid next-tick residual plan".into());
        }
        // A zero residual must not enter the altered duration/height branch.
        let per_leg = plan
            .per_leg
            .into_iter()
            .filter(|(_, end, dur, h)| end.len() > 0.0 || dur.abs() > 0.0 || h.abs() > 0.0)
            .collect::<Vec<_>>();
        if !per_leg.is_empty() {
            self.plan_override = Some(PlanOverride { per_leg });
        }
        self.early_start = early.map(str::to_owned);
        self.step(desired_v, desired_omega)
    }

    /// Um tick de corpo + marcha + IK + invariantes.
    pub fn step(&mut self, desired_v: f64, desired_omega: f64) -> Result<FrameReport, String> {
        let result = self.step_internal(desired_v, desired_omega, None, false);
        self.plan_override = None;
        self.early_start = None;
        result
    }

    /// Experimental: advance one stationary recentering tick with a tighter
    /// home tolerance. The ordinary swing planner and all checks are reused.
    /// Neither the configured walking threshold nor the legacy API is changed.
    pub fn step_precise_turn_prepare(&mut self, tolerance: f64) -> Result<FrameReport, String> {
        if !tolerance.is_finite()
            || tolerance <= 0.0
            || tolerance > self.gait.settle_threshold
            || self.body.vel.abs() > 1e-8
        {
            return Err("invalid precise turn preparation".into());
        }
        let mut candidate = self.clone();
        candidate.gait.settle_threshold = tolerance;
        // Explicit turn preparation still requires the neutral posture.
        candidate.hold_on_stop = false;
        let frame = candidate.step(0.0, 0.0)?;
        candidate.gait.settle_threshold = self.gait.settle_threshold;
        candidate.hold_on_stop = self.hold_on_stop;
        *self = candidate;
        Ok(frame)
    }

    /// Experimental: prefer one group during a stationary turn tick.
    /// No active swing is interrupted and no step eligibility is bypassed.
    /// The caller must stop passing the preference after the first swing starts.
    pub fn step_with_turn_group(
        &mut self,
        desired_omega: f64,
        preferred_group: &str,
    ) -> Result<FrameReport, String> {
        if self.body.vel.abs() > 1e-8
            || !desired_omega.is_finite()
            || desired_omega.abs() <= 1e-8
            || !self.group_order.iter().any(|name| name == preferred_group)
        {
            return Err("invalid stationary turn preference".into());
        }
        self.step_internal(0.0, desired_omega, Some(preferred_group), false)
    }

    /// Inspect the triggers on the next stationary yaw tick without changing
    /// the simulation. Each tuple is (group, needs_step, can_start, emergency).
    pub fn turn_group_triggers(
        &self,
        desired_omega: f64,
    ) -> Result<Vec<(String, bool, bool, bool)>, String> {
        if self.body.vel.abs() > 1e-8 || self.active_group().is_some() {
            return Err("turn trigger inspection requires stationary stance".into());
        }
        let mut candidate = self.clone();
        candidate
            .body
            .update(0.0, desired_omega, self.dt, self.body_limits)
            .map_err(|e| format!("erro no corpo: {}", body_error_text(e)))?;
        Ok(candidate
            .group_order
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    candidate.group_needs_step(name),
                    candidate.group_can_start(name, self.tick + 1),
                    candidate.group_reach_emergency(name),
                )
            })
            .collect())
    }

    /// Experimental first-swing priority. Once any normal trigger fires, the
    /// requested group takes the step if eligible. No fallback is allowed.
    /// The caller must return to `step` once the first swing starts.
    /// An inadmissible tick is rejected atomically; no hidden yaw is applied.
    pub fn step_with_strict_turn_group(
        &mut self,
        desired_omega: f64,
        preferred_group: &str,
    ) -> Result<FrameReport, String> {
        if self.body.vel.abs() > 1e-8
            || self.active_group().is_some()
            || !desired_omega.is_finite()
            || desired_omega.abs() <= 1e-8
            || desired_omega.abs() > self.body_limits.max_omega
            || !self.group_order.iter().any(|name| name == preferred_group)
        {
            return Err("invalid strict stationary turn entry".into());
        }
        let mut candidate = self.clone();
        let frame = candidate.step_internal(0.0, desired_omega, Some(preferred_group), true)?;
        if !frame.violations.is_empty() {
            return Err(format!(
                "strict turn tick {} rejected: {:?}",
                frame.tick, frame.violations
            ));
        }
        *self = candidate;
        Ok(frame)
    }

    fn step_internal(
        &mut self,
        desired_v: f64,
        desired_omega: f64,
        preferred_group: Option<&str>,
        strict_first: bool,
    ) -> Result<FrameReport, String> {
        let next_tick = self.tick + 1;
        let previous: Vec<(Vec2, bool)> = self
            .legs
            .iter()
            .map(|leg| (leg.foot_world(), leg.has_contact()))
            .collect();

        let previous_position = self.body.pos;
        self.body
            .update(desired_v, desired_omega, self.dt, self.body_limits)
            .map_err(|e| format!("erro no corpo: {}", body_error_text(e)))?;

        let mut violations = Vec::new();
        let holding_stop =
            self.hold_on_stop && desired_v.abs() <= 1e-8 && desired_omega.abs() <= 1e-8;
        if let Some(phase) = &mut self.walk_phase {
            phase.travel += self.body.pos.dist(previous_position);
        }
        for (index, leg) in self.legs.iter_mut().enumerate() {
            if let LegMode::Swing {
                start,
                end,
                elapsed,
                duration,
                h_max,
            } = leg.mode
            {
                // A delayed leg has not left the ground. Cancel the reserved
                // swing on Stop without moving its anchor or recording a lift.
                // Already airborne legs finish their original trajectory.
                if holding_stop && elapsed < 0.0 {
                    leg.mode = LegMode::Stance { foot_world: start };
                    if let Some(phase) = &mut self.walk_phase {
                        phase.pending[index] = None;
                    }
                    continue;
                }
                if let Some(phase) = &mut self.walk_phase {
                    if let Some(lift_at) = phase.pending[index] {
                        if phase.travel + 1e-9 < lift_at {
                            continue;
                        }
                        phase.pending[index] = None;
                    }
                }
                let mut new_elapsed = elapsed + self.dt;
                // Pending contacts remain anchored until the exact lift-off
                // sample. Do not skip from stance directly into moving swing.
                if elapsed < 0.0 && new_elapsed >= -self.dt * 1e-9 {
                    new_elapsed = 0.0;
                    push_check(
                        &mut violations,
                        check_transition_cooldown(
                            &leg.config.name,
                            leg.last_transition_tick,
                            next_tick,
                            self.gait.cooldown_ticks,
                        ),
                    );
                    leg.last_transition_tick = Some(next_tick);
                    leg.transition_count += 1;
                }
                if new_elapsed + 1e-12 >= duration {
                    push_check(
                        &mut violations,
                        check_transition_cooldown(
                            &leg.config.name,
                            leg.last_transition_tick,
                            next_tick,
                            self.gait.cooldown_ticks,
                        ),
                    );
                    leg.mode = LegMode::Stance { foot_world: end };
                    leg.last_transition_tick = Some(next_tick);
                    leg.transition_count += 1;
                } else {
                    leg.mode = LegMode::Swing {
                        start,
                        end,
                        elapsed: new_elapsed,
                        duration,
                        h_max,
                    };
                }
            }
        }

        // A Stop is not a request to move every foot back to home.
        // While the body is braking, release only contacts whose radial
        // deadline would otherwise be violated. At rest keep the anchors.
        let choice = self.brake_choice.take();
        let resume = self.resume_choice.take();
        let resume_active = self.resume_contact;
        if resume.is_some()
            && (holding_stop || choice.is_some() || desired_v <= 1e-8 || desired_omega.abs() > 1e-8)
        {
            return Err("resume contact requires a positive straight command".into());
        }
        if choice.is_some() && !holding_stop {
            return Err("spatial brake choice requires Stop".into());
        }
        if holding_stop || resume.is_some() {
            let step = match (&self.brake_reach, choice.or(resume)) {
                (Some(planner), Some(choice)) => {
                    Some(planner.choose_explicit(self, next_tick, choice)?)
                }
                (Some(planner), None) => planner.choose(self, next_tick)?,
                (None, Some(_)) => return Err("brake reach not enabled".into()),
                (None, None) => None,
            };
            if let Some(step) = step {
                let leg = &mut self.legs[step.index];
                leg.set_swing_offset(step.curve);
                leg.mode = LegMode::Swing {
                    start: step.start,
                    end: step.end,
                    elapsed: 0.0,
                    duration: step.duration,
                    h_max: step.height,
                };
                leg.last_transition_tick = Some(next_tick);
                leg.transition_count += 1;
                self.last_group_started = Some(leg.config.group.clone());
                if resume.is_some() {
                    self.resume_contact = true;
                }
            }
        }
        // On touchdown of a single recovery contact, do not automatically
        // launch a tetrad in the same tick. The next proposal is audited
        // from the new anchor configuration. Stop never retains this latch.
        if holding_stop || self.active_group().is_none() {
            self.resume_contact = false;
        }
        // Preserve historical moving and turning scheduler.
        let early = self.early_start.take();
        if !holding_stop && resume.is_none() && !resume_active && self.active_group().is_none() {
            if let Some(group) = preferred_group.filter(|_| strict_first) {
                if self
                    .group_order
                    .iter()
                    .any(|name| self.group_needs_step(name))
                {
                    if !self.group_can_start(group, next_tick) {
                        return Err(format!(
                            "strict first swing blocked at tick {next_tick}: {group}"
                        ));
                    }
                    if self
                        .group_order
                        .iter()
                        .any(|name| name != group && self.group_reach_emergency(name))
                    {
                        return Err(format!("strict first swing would defer another reach emergency at tick {next_tick}"));
                    }
                    self.start_group(group, next_tick, false, None)?;
                }
            } else if let Some(group) = preferred_group.filter(|group| {
                self.group_needs_step(group) && self.group_can_start(group, next_tick)
            }) {
                self.start_group(group, next_tick, false, None)?;
            } else if let Some(group) = early.as_deref().filter(|group| {
                (desired_v.abs() > 1e-8 || desired_omega.abs() > 1e-8)
                    && self.group_can_start(group, next_tick)
            }) {
                let phased = self.walk_phase.is_some()
                    && desired_v > 1e-8
                    && (desired_omega.abs() <= 1e-8 || self.curve_walk_lead.is_some());
                self.start_group(
                    group,
                    next_tick,
                    phased || (desired_v > 1e-8 && desired_omega.abs() <= 1e-8),
                    phased.then_some(desired_v),
                )?;
                if phased {
                    if let Some(phase) = &mut self.walk_phase {
                        phase.next_at = phase.travel;
                        phase.launched();
                    }
                }
            } else if let Some(phase) = self.walk_phase.filter(|_| {
                desired_v > 1e-8 && (desired_omega.abs() <= 1e-8 || self.curve_walk_lead.is_some())
            }) {
                let group = self.group_order[phase.group].clone();
                if phase.travel + 1e-9 >= phase.next_at && self.group_can_start(&group, next_tick) {
                    self.start_group(&group, next_tick, true, Some(desired_v))?;
                    if let Some(phase) = &mut self.walk_phase {
                        phase.launched();
                    }
                }
            } else {
                self.try_start_next_group(
                    next_tick,
                    desired_v > 1e-8 && desired_omega.abs() <= 1e-8,
                )?;
            }
        }
        self.tick = next_tick;

        for (i, leg) in self.legs.iter().enumerate() {
            let current = leg.foot_world();
            if previous[i].1 {
                push_check(
                    &mut violations,
                    check_stance_foot_immobile(
                        &leg.config.name,
                        previous[i].0,
                        current,
                        INVARIANT_TOL,
                    ),
                );
            }
            push_check(
                &mut violations,
                check_step_speed(
                    &leg.config.name,
                    previous[i].0,
                    current,
                    self.gait.max_foot_speed,
                    self.dt,
                    INVARIANT_TOL,
                ),
            );
        }

        let frame = self.make_frame(violations)?;
        self.hash_frame(&frame);
        Ok(frame)
    }

    /// Research-only: at rest, recenter one foot at a time instead of
    /// lifting the entire tetrad. The normal frame gates remain active.
    pub fn enable_sequential_recenter(&mut self) {
        self.sequential_recenter = true;
    }

    /// Opt in to a natural Stop, retaining valid contact anchors.
    /// Explicit turn preparation remains a separate neutralization action.
    pub fn enable_rest_hold(&mut self) {
        self.hold_on_stop = true;
    }

    /// Research-only, configured before the first tick. Clones retain the
    /// same reach models; the ordinary spatial gates remain authoritative.
    pub fn enable_brake_reach(
        &mut self,
        models: Vec<(String, ReachModel)>,
        com: Vec2,
        reserve: f64,
    ) -> Result<(), String> {
        if self.tick != 0 || !self.hold_on_stop || !self.sequential_recenter {
            return Err("brake reach requires fresh rest-hold simulation".into());
        }
        self.brake_reach = Some(BrakeReach::new(self, models, com, reserve)?);
        Ok(())
    }

    /// One-shot alternative for the next Stop tick. Research callers apply
    /// it only to a clone, then require a complete spatial certificate.
    pub fn propose_brake_choice(&mut self, choice: BrakeChoice) -> Result<(), String> {
        if self.brake_reach.is_none()
            || self.brake_choice.is_some()
            || choice.index >= self.legs.len()
        {
            return Err("invalid spatial brake choice".into());
        }
        self.brake_choice = Some(choice);
        Ok(())
    }

    /// Enable the forward distance scheduler on a fresh simulation.
    /// Spatial certification is the caller's responsibility.
    pub fn enable_walk_phase(&mut self, config: WalkPhaseConfig) -> Result<(), String> {
        config.validate()?;
        if self.tick != 0
            || self.legs.len() != 8
            || self.gait.groups.len() != 2
            || self
                .gait
                .groups
                .iter()
                .any(|group| group.leg_names.len() != 4)
            || !self.hold_on_stop
            || self.brake_reach.is_none()
        {
            return Err("distance phase requires fresh tetrapods and brake reach".into());
        }
        self.walk_phase = Some(WalkPhase::new(config));
        Ok(())
    }

    /// A7 research-only: preserve distance-phase timing on forward arcs.
    /// Zero lead is a phase-only control; one predicts the pose at nominal
    /// mid-stance. Does not alter anchors, existing paths or hard limits.
    pub fn enable_curved_walk_phase(&mut self, lead: f64) -> Result<(), String> {
        if self.tick != 0 || self.walk_phase.is_none() || !(0.0..=1.0).contains(&lead) {
            return Err("curved walk requires a fresh distance phase and lead in [0, 1]".into());
        }
        self.curve_walk_lead = Some(lead);
        Ok(())
    }

    /// A6: interpolate a fresh, validated preset into future walk events.
    /// The caller must audit the speculative next tick, its full swing and
    /// Stop before committing this configuration to a moving simulation.
    /// Existing contacts, pending/airborne paths and the distance clock's
    /// traveled distance are untouched. A new cycle length rescales only
    /// the remaining distance to the next (not yet reserved) group slot.
    pub fn blend_walk_from(&mut self, target: &Self, alpha: f64) -> Result<(), String> {
        if !(0.0..=1.0).contains(&alpha)
            || target.tick != 0
            || self.legs.len() != target.legs.len()
            || self.body_limits != target.body_limits
            || self.body_contour != target.body_contour
            || self.dt.to_bits() != target.dt.to_bits()
            || self.gait.groups != target.gait.groups
            || self.group_order != target.group_order
            || self.neighbor_pairs != target.neighbor_pairs
            || self.brake_reach.is_none()
            || self.brake_reach != target.brake_reach
            || !self.hold_on_stop
            || !target.hold_on_stop
            || self.sequential_recenter != target.sequential_recenter
            || self.gait.swing_dur_min.to_bits() != target.gait.swing_dur_min.to_bits()
            || self.gait.h_max.to_bits() != target.gait.h_max.to_bits()
            || self.gait.max_foot_speed.to_bits() != target.gait.max_foot_speed.to_bits()
            || self.gait.emergency_margin.to_bits() != target.gait.emergency_margin.to_bits()
            || self.gait.settle_threshold.to_bits() != target.gait.settle_threshold.to_bits()
            || self.gait.cooldown_ticks != target.gait.cooldown_ticks
            || self.brake_choice.is_some()
            || self.resume_choice.is_some()
            || self.resume_contact
            || self.body.omega.abs() > 1e-8
            || self.body.vel < -1e-8
        {
            return Err("incompatible A6 walk presets/state".into());
        }
        if alpha <= 0.0 {
            return Ok(());
        }
        let mut candidate = self.clone();
        let phase = candidate
            .walk_phase
            .as_mut()
            .ok_or("missing live distance phase")?;
        let end = target
            .walk_phase
            .ok_or("missing preset distance phase")?
            .config;
        let old = phase.config;
        let mix = |a: f64, b: f64| if alpha >= 1.0 { b } else { a + (b - a) * alpha };
        let config = WalkPhaseConfig {
            cycle_u: mix(old.cycle_u, end.cycle_u),
            duty_factor: mix(old.duty_factor, end.duty_factor),
            lift_offsets: std::array::from_fn(|i| mix(old.lift_offsets[i], end.lift_offsets[i])),
        };
        config.validate()?;
        phase.next_at =
            phase.travel + (phase.next_at - phase.travel) * config.cycle_u / old.cycle_u;
        phase.config = config;
        for (leg, preset) in candidate.legs.iter_mut().zip(&target.legs) {
            leg.blend_walk_tuning(preset, alpha)?;
        }
        candidate.gait.k = mix(candidate.gait.k, target.gait.k);
        candidate.gait.foot_lookahead =
            mix(candidate.gait.foot_lookahead, target.gait.foot_lookahead);
        candidate.gait.swing_dur_max = mix(candidate.gait.swing_dur_max, target.gait.swing_dur_max);
        candidate.gait.validate()?;
        *self = candidate;
        Ok(())
    }

    /// A6 research transaction: bring forward ONLY the next unreserved
    /// group slot, preserving anchors, active/pending paths, phase order,
    /// and traveled distance. A fraction of one leaves the slot unchanged;
    /// zero makes it due, but cannot bypass group_can_start or spatial proof.
    /// The caller must certify the cloned state before it can be committed.
    pub fn shorten_next_walk_slot(&mut self, fraction: f64) -> Result<(), String> {
        if !(0.0..=1.0).contains(&fraction) {
            return Err("invalid walk slot fraction".into());
        }
        let phase = self
            .walk_phase
            .as_mut()
            .ok_or("missing live distance phase")?;
        if phase.next_at > phase.travel && fraction < 1.0 {
            phase.next_at = phase.travel + (phase.next_at - phase.travel) * fraction;
        }
        Ok(())
    }

    /// Continuous body distance in cycles, including braking travel.
    #[must_use]
    pub fn walk_phase_cycles(&self) -> Option<f64> {
        self.walk_phase
            .map(|phase| phase.travel / phase.config.cycle_u)
    }

    /// Low-speed straight re-entry is an explicit research transaction.
    /// Do not change any existing anchor or bypass a contact gate.
    #[must_use]
    pub fn resume_eligible(&self) -> bool {
        self.brake_reach.is_some()
            && self.hold_on_stop
            && self.body.vel >= 0.0
            && self.body.vel <= 2.0 * self.body_limits.max_accel * self.dt + 1e-8
            && self.body.omega.abs() <= 1e-8
            && !self.resume_contact
            && self.resume_choice.is_none()
            && self.brake_choice.is_none()
            && self.legs.iter().all(|leg| leg.mode.is_stance())
    }

    /// Prefer a different tetrad on the next ordinary scheduling tick.
    /// Only the order changes; eligibility and all support gates remain.
    pub fn prefer_resume_group(&mut self, group: &str) -> Result<(), String> {
        if !self.resume_eligible() {
            return Err("resume group requires low-speed stance".into());
        }
        let position = self
            .group_order
            .iter()
            .position(|name| name == group)
            .ok_or("unknown resume group")?;
        if let Some(phase) = &mut self.walk_phase {
            phase.group = position;
            phase.next_at = phase.travel;
        }
        let previous = (position + self.group_order.len() - 1) % self.group_order.len();
        self.last_group_started = Some(self.group_order[previous].clone());
        Ok(())
    }

    /// One-shot single-contact re-entry. The ordinary brake reach planner
    /// filters the candidate; the research caller must additionally prove
    /// the moving swing and its Stop reserve before committing the clone.
    pub fn propose_resume_choice(&mut self, choice: BrakeChoice) -> Result<(), String> {
        if !self.resume_eligible() || choice.index >= self.legs.len() {
            return Err("invalid resume contact choice".into());
        }
        self.resume_choice = Some(choice);
        Ok(())
    }

    /// Adjust an already airborne swing on a speculative Stop branch.
    pub fn retarget_brake_swing(
        &mut self,
        index: usize,
        delta: Vec2,
        arc: Vec2,
    ) -> Result<(), String> {
        if self.brake_reach.is_none() || !self.hold_on_stop {
            return Err("spatial brake retarget not enabled".into());
        }
        let leg = self.legs.get_mut(index).ok_or("unknown brake leg")?;
        leg.retarget_brake_swing(delta, arc, self.dt)
    }

    /// Kinematic completion only. Callers must still validate the spatial
    /// frame and body-pose relaxation before admitting a stopped state.
    #[must_use]
    pub fn rest_ready(&self) -> bool {
        if !self.hold_on_stop {
            return self.turn_entry().settled;
        }
        self.body.vel.abs() <= 1e-8
            && self.body.omega.abs() <= 1e-8
            && self.legs.iter().all(|leg| leg.mode.is_stance())
    }

    /// Snapshot inicial (tick 0), para o renderizador incluir a postura parada.
    pub fn initial_frame(&mut self) -> Result<FrameReport, String> {
        self.make_frame(Vec::new())
    }

    #[must_use]
    pub const fn trajectory_hash(&self) -> u64 {
        self.trajectory_hash
    }

    /// Read-only diagnostic for the experimental stationary turn protocol.
    #[must_use]
    pub fn turn_entry(&self) -> TurnEntry {
        let max_home_error = self
            .legs
            .iter()
            .map(|leg| {
                leg.foot_world()
                    .dist(leg.home_world(self.body.pos, self.body.heading))
            })
            .fold(0.0, f64::max);
        TurnEntry {
            active_group: self.active_group(),
            last_group: self.last_group_started.clone(),
            stance_count: self.legs.iter().filter(|leg| leg.has_contact()).count(),
            max_home_error,
            settled: self.body.vel.abs() <= 1e-8
                && self.body.omega.abs() <= 1e-8
                && self.legs.iter().all(|leg| leg.mode.is_stance())
                && max_home_error <= self.gait.settle_threshold,
        }
    }

    fn active_group(&self) -> Option<String> {
        self.gait.groups.iter().find_map(|group| {
            group
                .leg_names
                .iter()
                .any(|name| {
                    self.legs
                        .iter()
                        .any(|leg| leg.config.name == *name && leg.mode.is_swing())
                })
                .then(|| group.name.clone())
        })
    }

    fn try_start_next_group(&mut self, tick: u64, forward_command: bool) -> Result<(), String> {
        let Some(last) = self.last_group_started.as_ref() else {
            for group_name in self.group_order.clone() {
                if self.group_needs_step(&group_name) && self.group_can_start(&group_name, tick) {
                    self.start_group(&group_name, tick, forward_command, None)?;
                    return Ok(());
                }
            }
            return Ok(());
        };
        let start_at = self
            .group_order
            .iter()
            .position(|name| name == last)
            .map_or(0, |i| (i + 1) % self.group_order.len());
        for offset in 0..self.group_order.len() {
            let name = self.group_order[(start_at + offset) % self.group_order.len()].clone();
            if self.group_needs_step(&name) && self.group_can_start(&name, tick) {
                self.start_group(&name, tick, forward_command, None)?;
                return Ok(());
            }
        }
        Ok(())
    }

    fn group_can_start(&self, group_name: &str, tick: u64) -> bool {
        let Some(group) = self.gait.groups.iter().find(|g| g.name == group_name) else {
            return false;
        };
        if group.leg_names.iter().any(|name| {
            self.legs.iter().any(|leg| {
                leg.config.name == *name
                    && (!leg.mode.is_stance()
                        || check_transition_cooldown(
                            &leg.config.name,
                            leg.last_transition_tick,
                            tick,
                            self.gait.cooldown_ticks,
                        )
                        .is_err())
            })
        }) {
            return false;
        }
        // O grupo oposto inteiro deve estar em stance: nunca há balanço simultâneo.
        self.legs.iter().all(|leg| {
            group.leg_names.iter().any(|name| name == &leg.config.name) || leg.mode.is_stance()
        })
    }

    fn group_reach_emergency(&self, group_name: &str) -> bool {
        self.legs.iter().any(|leg| {
            if leg.config.group != group_name {
                return false;
            }
            let hip = leg.hip_world(self.body.pos, self.body.heading);
            let d_hip = leg.foot_world().dist(hip);
            let min_reach = (leg.config.l1 - leg.config.l2).abs() + 1e-9;
            d_hip >= leg.max_reach() - self.gait.emergency_margin
                || d_hip <= min_reach + self.gait.emergency_margin
        })
    }

    fn group_needs_step(&self, group_name: &str) -> bool {
        let moving = self.body.vel.abs() > 1e-8 || self.body.omega.abs() > 1e-8;
        self.gait
            .groups
            .iter()
            .find(|g| g.name == group_name)
            .is_some_and(|group| {
                group.leg_names.iter().any(|name| {
                    self.legs
                        .iter()
                        .find(|leg| leg.config.name == *name)
                        .is_some_and(|leg| {
                            let home = leg.home_world(self.body.pos, self.body.heading);
                            let hip = leg.hip_world(self.body.pos, self.body.heading);
                            let foot = leg.foot_world();
                            let d_home = foot.dist(home);
                            let d_hip = foot.dist(hip);
                            let min_reach = (leg.config.l1 - leg.config.l2).abs() + 1e-9;
                            let reach_emergency = d_hip
                                >= leg.max_reach() - self.gait.emergency_margin
                                || d_hip <= min_reach + self.gait.emergency_margin;
                            let needs_recenter = !moving && d_home > self.gait.settle_threshold;
                            let needs_step =
                                if self.body.vel > 1e-8 && self.body.omega.abs() <= 1e-8 {
                                    leg.walk_needs_step(foot - home, self.body.heading)
                                        .unwrap_or(d_home > leg.config.step_threshold)
                                } else {
                                    d_home > leg.config.step_threshold
                                };
                            needs_step || reach_emergency || needs_recenter
                        })
                })
            })
    }

    fn start_group(
        &mut self,
        group_name: &str,
        tick: u64,
        forward_command: bool,
        phase_speed: Option<f64>,
    ) -> Result<(), String> {
        let mut names = self
            .gait
            .groups
            .iter()
            .find(|g| g.name == group_name)
            .ok_or_else(|| format!("grupo {group_name} não encontrado"))?
            .leg_names
            .clone();
        // At rest the most displaced foot is returned while the other
        // seven contacts remain fixed. No change to the moving gait.
        if self.sequential_recenter
            && !forward_command
            && self.body.vel.abs() <= 1e-8
            && self.body.omega.abs() <= 1e-8
        {
            let error = |leg: &Leg| {
                leg.foot_world()
                    .dist(leg.home_world(self.body.pos, self.body.heading))
            };
            let chosen = self
                .legs
                .iter()
                .filter(|leg| names.contains(&leg.config.name))
                .max_by(|a, b| error(a).total_cmp(&error(b)))
                .ok_or("empty recenter group")?;
            names.retain(|name| name == &chosen.config.name);
        }
        let speed = self.body.vel.abs().max(
            self.body.omega.abs()
                * self
                    .legs
                    .iter()
                    .map(|leg| leg.config.home_local.len())
                    .fold(0.0, f64::max),
        );
        let phased = self.walk_phase.zip(phase_speed);
        let base_duration = if let Some((phase, speed)) = phased {
            phase
                .config
                .swing_duration(speed)
                .clamp(self.gait.swing_dur_min, self.gait.swing_dur_max)
        } else if speed > 1e-8 {
            (self.gait.k / speed).clamp(self.gait.swing_dur_min, self.gait.swing_dur_max)
        } else {
            self.gait.swing_dur_max
        };
        let vel_world = self.body.vel_world();
        let body_pos = self.body.pos;
        let heading = self.body.heading;
        let moving = speed > 1e-8;
        let recenter = self.sequential_recenter && !forward_command && !moving;
        let foot_lookahead = self.gait.foot_lookahead;
        let max_foot_speed = self.gait.max_foot_speed;
        let dt = self.dt;
        let dur_max = self.gait.swing_dur_max;
        let h_max = self.gait.h_max;

        for name in &names {
            let leg = self
                .legs
                .iter()
                .find(|leg| leg.config.name == *name)
                .ok_or_else(|| format!("pata {name} não encontrada"))?;
            check_transition_cooldown(
                &leg.config.name,
                leg.last_transition_tick,
                tick,
                self.gait.cooldown_ticks,
            )
            .map_err(|v| v.to_string())?;
            if !leg.mode.is_stance() {
                return Err(format!("grupo {group_name}: {name} não está em stance"));
            }
        }

        let plan_override = self.plan_override.take();
        let mut plans = Vec::with_capacity(names.len());
        for name in &names {
            let (index, leg) = self
                .legs
                .iter()
                .enumerate()
                .find(|(_, leg)| leg.config.name == *name)
                .ok_or_else(|| format!("pata {name} não encontrada"))?;
            let start = leg.foot_world();
            let hip = leg.hip_world(body_pos, heading);
            let home = leg.home_world(body_pos, heading);
            let curved_phase =
                phased.is_some() && self.curve_walk_lead.is_some() && self.body.omega.abs() > 1e-8;
            let forward = self.body.vel > 1e-8 && (self.body.omega.abs() <= 1e-8 || curved_phase);
            let mut end = if forward && leg.has_walk_window() {
                let target = leg
                    .walk_target(home, heading, forward_command)
                    .ok_or("missing longitudinal window")?;
                if let (Some((phase, command)), Some(lead)) = (phased, self.curve_walk_lead) {
                    if curved_phase && lead > 0.0 {
                        // Map the straight target through the predicted body
                        // pose at nominal mid-stance. Use the same distance
                        // phase and the same AEP, not the legacy lookahead.
                        let horizon =
                            lead * (1.0 - 0.5 * phase.config.duty_factor) * phase.config.cycle_u
                                / command;
                        curved_contact_target(self.body, target, command, horizon, dt)
                    } else {
                        target
                    }
                } else {
                    target
                }
            } else if moving {
                home.add(vel_world.scale(foot_lookahead))
            } else {
                home
            };
            let residual = plan_override.as_ref().and_then(|plan| {
                plan.per_leg
                    .iter()
                    .find(|(name, _, _, _)| *name == leg.config.name)
            });
            if let Some((_, offset, _, _)) = residual {
                if offset.len() > 0.0 {
                    end = end + *offset;
                }
            }
            let delta = end.sub(hip);
            let distance = delta.len();
            let min_reach = (leg.config.l1 - leg.config.l2).abs() + 1e-9;
            let max_reach = leg.max_reach();
            if distance > max_reach {
                end = hip.add(delta.normalized_or_zero().scale(max_reach));
            } else if distance < min_reach {
                let dir = if distance > 0.0 {
                    delta.normalized_or_zero()
                } else {
                    Vec2::from_angle(heading)
                };
                end = hip.add(dir.scale(min_reach));
            }
            let mut step_len = start.dist(end);
            // Limit the *planned contact displacement*, not the anatomy or
            // a solved joint. The polynomial arc and its speed have separate
            // upper bounds. Recenter with a straight path when braking.
            let chord_limit = if leg.has_walk_window() {
                let ratio = if forward && forward_command && step_len > 1e-12 {
                    leg.planned_curve(start, end, heading).len() / step_len
                } else {
                    0.0
                };
                (max_reach / (1.0 + 2.0 * ratio))
                    .min(max_foot_speed * dur_max / 1.5_f64.hypot(3.1 * ratio))
            } else {
                max_reach
            };
            if step_len > chord_limit {
                end = start.add(end.sub(start).normalized_or_zero().scale(chord_limit));
                step_len = start.dist(end);
            }
            check_step_length(name, start, end, max_reach, INVARIANT_TOL)
                .map_err(|v| v.to_string())?;
            let end_reach = hip.dist(end);
            if end_reach < min_reach - INVARIANT_TOL || end_reach > max_reach + INVARIANT_TOL {
                return Err(format!(
                    "{name}: limitar o passo a {step_len:.3}px deixou o alvo fora do alcance ({end_reach:.3}px)"
                ));
            }
            // A curve is planned only for translation, never recentering or
            // pure yaw. Its normal is fixed in world coordinates at lift-off.
            let curve = if vel_world.len() > 1e-8
                && (!leg.has_walk_window() || (forward && forward_command))
            {
                leg.planned_curve(start, end, heading)
            } else {
                Vec2::ZERO
            };
            // Arc length <= chord + 2*offset; max derivative of the bump
            // 16*t²*(1-t)² is <3.1. Preserve the original speed bound at zero.
            if curve.len() > 0.0 && step_len + 2.0 * curve.len() > max_reach + INVARIANT_TOL {
                return Err(format!("{name}: curved step exceeds length reserve"));
            }
            // The two derivative components are perpendicular. Their
            // Euclidean norm gives a tighter conservative speed bound.
            let speed_numerator = if curve.len() > 0.0 {
                (1.5 * step_len).hypot(3.1 * curve.len())
            } else {
                1.5 * step_len
            };
            // A tiny stationary correction is not a full walking stride.
            // Scale its lift and duration with the actual contact displacement.
            // Keep the legacy moving gait, maximum height and hard speed gate.
            let scales = phased.and(leg.walk_swing_scales());
            let mut lift_height = if recenter {
                h_max.min(0.5 * step_len)
            } else {
                scales.map_or(h_max, |(height, _)| h_max * height)
            };
            let mut requested_duration = if recenter {
                let fraction = (step_len / (2.0 * h_max)).clamp(0.0, 1.0);
                self.gait.swing_dur_min + (base_duration - self.gait.swing_dur_min) * fraction
            } else {
                scales.map_or(base_duration, |(_, duration)| {
                    (base_duration * duration).clamp(self.gait.swing_dur_min, dur_max)
                })
            };
            // Add only nonzero residuals; preserve the exact legacy arithmetic
            // for the absent/zero case. Clamp BEFORE the speed-limited duration.
            let mut adjusted = false;
            if let Some((_, end_delta, duration_delta, height_delta)) = residual {
                if duration_delta.abs() > 0.0 {
                    requested_duration = (requested_duration + duration_delta)
                        .clamp(self.gait.swing_dur_min, dur_max);
                    adjusted = true;
                }
                if height_delta.abs() > 0.0 {
                    lift_height = (lift_height + height_delta).clamp(0.0, h_max);
                    adjusted = true;
                }
                adjusted |= end_delta.len() > 0.0;
            }
            // The squared parabolic bump has derivative bounded by 3.1.
            // Include its vertical component for A5 and stationary correction.
            let speed_bound = if recenter || scales.is_some() || adjusted {
                speed_numerator.hypot(3.1 * lift_height)
            } else {
                speed_numerator
            };
            let speed_limited_duration = speed_bound / max_foot_speed;
            let duration = requested_duration.max(speed_limited_duration);
            if duration > dur_max + 1e-12 {
                return Err(format!(
                    "{name}: limite de velocidade do pé exige swing de {duration:.4}s, acima de dur_max={dur_max:.4}s"
                ));
            }
            // Verificação conservadora da deslocação por tick no ponto de maior derivada.
            if speed_numerator / duration * dt > max_foot_speed * dt + INVARIANT_TOL {
                return Err(format!(
                    "{name}: configuração não consegue respeitar max_foot_speed"
                ));
            }
            // Preserve synchronous recentering. Delay only moving groups.
            let distance_delay = phased.and_then(|(phase, _)| {
                let offset = phase.config.lift_offsets[index] * phase.config.cycle_u;
                (offset > 0.0).then_some(phase.travel + offset)
            });
            let delay = if phased.is_some() {
                if distance_delay.is_some() {
                    dt
                } else {
                    0.0
                }
            } else if moving {
                leg.swing_delay(dt)
            } else {
                0.0
            };
            plans.push((
                index,
                start,
                end,
                duration,
                curve,
                delay,
                distance_delay,
                lift_height,
            ));
        }

        for (index, start, end, duration, curve, delay, distance_delay, lift_height) in plans {
            let leg = &mut self.legs[index];
            if let Some(phase) = &mut self.walk_phase {
                phase.pending[index] = distance_delay;
            }
            leg.set_swing_offset(curve);
            leg.mode = LegMode::Swing {
                start,
                end,
                elapsed: if delay > 0.0 { -delay } else { 0.0 },
                duration,
                h_max: lift_height,
            };
            if delay <= 0.0 {
                leg.last_transition_tick = Some(tick);
                leg.transition_count += 1;
            }
        }
        self.last_group_started = Some(group_name.to_string());
        Ok(())
    }

    fn make_frame(&mut self, mut violations: Vec<Violation>) -> Result<FrameReport, String> {
        let mut poses = Vec::with_capacity(self.legs.len());
        for leg in &mut self.legs {
            let hip = leg.hip_world(self.body.pos, self.body.heading);
            let solution: TwoBoneSolution = leg.solve_ik(self.body.pos, self.body.heading)?;
            let foot = leg.foot_world();
            if let LegMode::Swing { start, end, .. } = leg.mode {
                push_check(
                    &mut violations,
                    check_step_length(&leg.config.name, start, end, leg.max_reach(), INVARIANT_TOL),
                );
            }
            push_check(
                &mut violations,
                check_leg_reach(&leg.config.name, hip, foot, leg.max_reach(), INVARIANT_TOL),
            );
            push_check(
                &mut violations,
                check_two_bone(
                    hip,
                    leg.config.l1,
                    leg.config.l2,
                    foot,
                    leg.config.bend,
                    &solution,
                    INVARIANT_TOL,
                ),
            );
            // Uma IK que devolve `reached=false` não pode deixar o desenho
            // desconectado da âncora física do pé.
            push_check(
                &mut violations,
                check_ik_foot_matches_anchor(&leg.config.name, solution.foot, foot, INVARIANT_TOL),
            );
            poses.push(LegPose {
                name: leg.config.name.clone(),
                group: leg.config.group.clone(),
                hip_world: hip,
                joint_world: solution.joint,
                ik_foot_world: solution.foot,
                foot_world: foot,
                stance: leg.has_contact(),
                swing_height: match leg.mode {
                    LegMode::Swing { h_max, .. } if self.sequential_recenter && h_max > 0.0 => {
                        // Normalize by the peak of this swing, not the
                        // global maximum, so short corrections keep their height.
                        let h = leg.mode.swing_height();
                        h * h / h_max
                    }
                    _ => leg.mode.swing_height(),
                },
                bend: leg.config.bend,
            });
        }

        let stance_feet: Vec<Vec2> = poses
            .iter()
            .filter(|pose| pose.stance)
            .map(|pose| pose.foot_world)
            .collect();
        push_check(
            &mut violations,
            check_support_polygon(self.body.pos, &stance_feet, MINIMUM_STANCE, INVARIANT_TOL),
        );

        for (a_name, b_name) in &self.neighbor_pairs {
            let Some(a) = poses.iter().find(|p| p.name == *a_name) else {
                continue;
            };
            let Some(b) = poses.iter().find(|p| p.name == *b_name) else {
                continue;
            };
            let a_segments = [
                (a.hip_world, a.joint_world),
                (a.joint_world, a.ik_foot_world),
            ];
            let b_segments = [
                (b.hip_world, b.joint_world),
                (b.joint_world, b.ik_foot_world),
            ];
            for (aa, ab) in a_segments {
                for (ba, bb) in b_segments {
                    push_check(
                        &mut violations,
                        check_min_segment_clearance(
                            &a.name,
                            (aa, ab),
                            &b.name,
                            (ba, bb),
                            6.0,
                            1e-8,
                        ),
                    );
                }
            }
            for (aa, ab) in a_segments {
                for (ba, bb) in b_segments {
                    push_check(
                        &mut violations,
                        check_segments_do_not_cross(&a.name, aa, ab, &b.name, ba, bb, 1e-8),
                    );
                }
            }
        }

        let support_hull = convex_hull(&stance_feet);
        Ok(FrameReport {
            tick: self.tick,
            body: self.body,
            body_contour: self.body_contour,
            legs: poses,
            support_hull,
            active_group: self.active_group(),
            violations,
        })
    }

    fn hash_frame(&mut self, frame: &FrameReport) {
        hash_u64(&mut self.trajectory_hash, frame.tick);
        hash_f64(&mut self.trajectory_hash, frame.body.pos.x);
        hash_f64(&mut self.trajectory_hash, frame.body.pos.y);
        hash_f64(&mut self.trajectory_hash, frame.body.heading);
        hash_f64(&mut self.trajectory_hash, frame.body.vel);
        hash_f64(&mut self.trajectory_hash, frame.body.omega);
        for leg in &frame.legs {
            for byte in leg.name.bytes() {
                hash_byte(&mut self.trajectory_hash, byte);
            }
            hash_f64(&mut self.trajectory_hash, leg.foot_world.x);
            hash_f64(&mut self.trajectory_hash, leg.foot_world.y);
            hash_byte(&mut self.trajectory_hash, u8::from(leg.stance));
        }
        hash_byte(&mut self.trajectory_hash, 0xff);
    }
}

fn body_error_text(error: BodyError) -> &'static str {
    match error {
        BodyError::InvalidDt => "dt inválido",
        BodyError::InvalidLimits => "limites inválidos",
        BodyError::NonFiniteInput => "entrada não finita",
        BodyError::NonFiniteResult => "resultado não finito; estado preservado",
    }
}

fn push_check(target: &mut Vec<Violation>, result: Result<(), Violation>) {
    if let Err(v) = result {
        target.push(v);
    }
}

fn hash_byte(hash: &mut u64, byte: u8) {
    *hash ^= u64::from(byte);
    *hash = hash.wrapping_mul(FNV_PRIME);
}

fn hash_u64(hash: &mut u64, value: u64) {
    for byte in value.to_le_bytes() {
        hash_byte(hash, byte);
    }
}

fn hash_f64(hash: &mut u64, value: f64) {
    hash_u64(hash, value.to_bits());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::Body;
    use crate::ik::two_bone::Bend;
    use crate::rng::Pcg32;
    use proptest::prelude::*;

    fn species() -> SpeciesConfig {
        let specs = [
            ("L1", 90.0, -42.0, 190.0, -145.0, Bend::Left, "A"),
            ("L2", 30.0, -42.0, 95.0, -145.0, Bend::Left, "B"),
            ("L3", -30.0, -42.0, -95.0, -145.0, Bend::Left, "A"),
            ("L4", -90.0, -42.0, -190.0, -145.0, Bend::Left, "B"),
            ("R1", 90.0, 42.0, 190.0, 145.0, Bend::Right, "B"),
            ("R2", 30.0, 42.0, 95.0, 145.0, Bend::Right, "A"),
            ("R3", -30.0, 42.0, -95.0, 145.0, Bend::Right, "B"),
            ("R4", -90.0, 42.0, -190.0, 145.0, Bend::Right, "A"),
        ];
        let legs = specs
            .iter()
            .map(|(name, hx, hy, fx, fy, bend, group)| LegConfig {
                name: (*name).to_string(),
                hip_local: Vec2::new(*hx, *hy),
                home_local: Vec2::new(*fx, *fy),
                l1: 90.0,
                l2: 80.0,
                bend: *bend,
                group: (*group).to_string(),
                step_threshold: 18.0,
            })
            .collect();
        SpeciesConfig {
            legs,
            body_contour: BodyContour {
                half_length: 110.0,
                half_width: 50.0,
            },
            gait: GaitConfig {
                groups: vec![
                    GaitGroup {
                        name: "A".into(),
                        leg_names: vec!["L1", "R2", "L3", "R4"]
                            .into_iter()
                            .map(str::to_string)
                            .collect(),
                    },
                    GaitGroup {
                        name: "B".into(),
                        leg_names: vec!["R1", "L2", "R3", "L4"]
                            .into_iter()
                            .map(str::to_string)
                            .collect(),
                    },
                ],
                foot_lookahead: 0.18,
                k: 10.0,
                swing_dur_min: 0.14,
                swing_dur_max: 0.38,
                h_max: 18.0,
                max_foot_speed: 900.0,
                emergency_margin: 8.0,
                settle_threshold: 0.35,
                cooldown_ticks: 2,
            },
            neighbor_pairs: vec![
                ("L1".into(), "L2".into()),
                ("L2".into(), "L3".into()),
                ("L3".into(), "L4".into()),
                ("R1".into(), "R2".into()),
                ("R2".into(), "R3".into()),
                ("R3".into(), "R4".into()),
            ],
        }
    }

    fn simulation() -> Simulation {
        Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: 180.0,
                max_decel: None,
                max_omega: 1.2,
            },
            species(),
            1.0 / 60.0,
        )
        .expect("configuração de espécie válida")
    }

    #[test]
    fn a7_curved_target_matches_discrete_body_path() {
        let mut sim = simulation();
        assert!(sim.enable_curved_walk_phase(1.0).is_err());
        let dt = 1.0 / 120.0;
        let speed = 80.0;
        let horizon = 7.5 * dt;
        let target = Vec2::new(33.0, -22.0);
        let mut body = Body::new(Vec2::new(5.0, 8.0), 0.3);
        body.vel = speed;
        let limits = BodyLimits {
            max_accel: 100.0,
            max_decel: Some(500.0),
            max_omega: 2.0,
        };
        assert_eq!(
            curved_contact_target(body, target, speed, horizon, dt),
            target
        );
        for omega in [-1.2, 1.2] {
            body.omega = omega;
            let mut arc = body;
            let mut straight = body;
            for _ in 0..8 {
                arc.update(speed, omega, dt, limits).expect("arc");
                straight.update(speed, 0.0, dt, limits).expect("straight");
            }
            let expected = arc.pos + (target - straight.pos).rotate(8.0 * omega * dt);
            assert!(curved_contact_target(body, target, speed, horizon, dt).dist(expected) < 1e-9);
        }
    }

    #[test]
    fn next_tick_zero_residual_preserves_every_frame_and_hash() {
        let mut plain = simulation();
        let mut policy = plain.clone();
        for _ in 0..180 {
            let per_leg = policy
                .legs
                .iter()
                .map(|leg| (leg.config.name.clone(), Vec2::ZERO, 0.0, 0.0))
                .collect();
            assert_eq!(
                plain.step(20.0, 0.0),
                policy.step_with_residuals(20.0, 0.0, PlanOverride { per_leg }, None)
            );
            assert_eq!(plain.trajectory_hash(), policy.trajectory_hash());
            assert_eq!(plain, policy);
        }
    }

    #[test]
    fn next_tick_residual_reaches_the_landing_handoff() {
        let mut sim = simulation();
        let first = sim.residual_candidate_group().expect("eligible").to_owned();
        let second = sim
            .gait
            .groups
            .iter()
            .find(|g| g.name != first)
            .expect("other tetrad")
            .name
            .clone();
        sim.request_early_start(&first).expect("first launch");
        sim.step(10.0, 0.0).expect("first step");
        for _ in 0..120 {
            let had_active = sim.active_group().is_some();
            let mut control = sim.clone();
            let plain = control
                .step_with_residuals(
                    10.0,
                    0.0,
                    PlanOverride {
                        per_leg: Vec::new(),
                    },
                    Some(&second),
                )
                .expect("control handoff");
            let per_leg = sim
                .legs
                .iter()
                .filter(|leg| leg.config.group == second)
                .map(|leg| (leg.config.name.clone(), Vec2::new(1.0, 0.0), 0.0, 0.0))
                .collect();
            let frame = sim
                .step_with_residuals(10.0, 0.0, PlanOverride { per_leg }, Some(&second))
                .expect("residual handoff");
            if frame.active_group.as_deref() == Some(second.as_str()) {
                assert_eq!(plain.active_group, frame.active_group);
                assert!(had_active, "expected same-tick landing handoff");
                assert!(sim.legs.iter().zip(&control.legs).any(|(a, b)| {
                    match (a.mode, b.mode) {
                        (LegMode::Swing { end: x, .. }, LegMode::Swing { end: y, .. }) => {
                            x.dist(y) > 1e-9
                        }
                        _ => false,
                    }
                }));
                return;
            }
        }
        panic!("next tetrad did not launch");
    }

    #[test]
    fn zero_residual_preserves_every_frame_and_hash() {
        let mut plain = simulation();
        let mut residual = plain.clone();
        for _ in 0..180 {
            if let Some(group) = residual.residual_candidate_group().map(str::to_owned) {
                let per_leg = residual
                    .legs
                    .iter()
                    .filter(|l| l.config.group == group)
                    .map(|l| (l.config.name.clone(), Vec2::ZERO, 0.0, 0.0))
                    .collect();
                residual
                    .set_plan_override(PlanOverride { per_leg })
                    .expect("zero residual");
            }
            assert_eq!(plain.step(20.0, 0.0), residual.step(20.0, 0.0));
            assert_eq!(plain.trajectory_hash(), residual.trajectory_hash());
            assert_eq!(plain, residual);
        }
    }

    #[test]
    fn early_start_is_one_shot_and_cannot_overlap() {
        let mut sim = simulation();
        let group = sim.residual_candidate_group().expect("eligible").to_owned();
        let anchors: Vec<_> = sim.legs.iter().map(Leg::foot_world).collect();
        sim.request_early_start(&group)
            .expect("eligible early request");
        let frame = sim.step(10.0, 0.0).expect("early step");
        assert_eq!(frame.active_group.as_deref(), Some(group.as_str()));
        assert!(sim.early_start.is_none() && sim.plan_override.is_none());
        for (leg, before) in sim.legs.iter().zip(anchors) {
            assert!(leg.foot_world().dist(before) < 1e-9);
        }
        assert!(sim.request_early_start(&group).is_err());
        assert!(sim.residual_candidate_group().is_none());
    }

    #[test]
    fn residual_is_clamped_and_only_changes_future_swing() {
        let mut sim = simulation();
        let group = sim.residual_candidate_group().expect("eligible").to_owned();
        let per_leg = sim
            .legs
            .iter()
            .filter(|l| l.config.group == group)
            .map(|l| (l.config.name.clone(), Vec2::new(1.0, 0.0), -10.0, -10.0))
            .collect();
        sim.set_plan_override(PlanOverride { per_leg })
            .expect("valid residual");
        sim.request_early_start(&group).expect("early");
        let anchors: Vec<_> = sim.legs.iter().map(Leg::foot_world).collect();
        sim.step(10.0, 0.0).expect("launch");
        for (leg, before) in sim.legs.iter().zip(anchors) {
            assert!(leg.foot_world().dist(before) < 1e-9);
            if let LegMode::Swing {
                duration,
                h_max,
                end,
                ..
            } = leg.mode
            {
                assert!(duration >= sim.gait.swing_dur_min && duration <= sim.gait.swing_dur_max);
                assert!((0.0..=sim.gait.h_max).contains(&h_max));
                assert!(
                    end.dist(leg.hip_world(sim.body.pos, sim.body.heading))
                        <= leg.max_reach() + 1e-8
                );
            }
        }
        assert!(sim.plan_override.is_none());
    }

    #[test]
    fn distance_phase_delays_liftoff_and_cancels_it_on_async_stop() {
        use crate::{biomechanics::Anatomy, vec3::Vec3};

        let mut sim = simulation();
        sim.neighbor_pairs.clear();
        sim.enable_sequential_recenter();
        sim.enable_rest_hold();
        let anatomy = Anatomy {
            lengths: [8.0, 6.0, 65.0, 20.0, 45.0, 30.0, 10.0],
            radii: [2.0; 7],
            proximal_bend: 0.2,
            distal_bend: -0.2,
        };
        let models = sim
            .legs
            .iter()
            .map(|leg| {
                let root = Vec3::from_xy(leg.config.hip_local, 0.0);
                let model = ReachModel::new(root, 32.0, anatomy, 0.0, 0.0).expect("reach");
                (leg.config.name.clone(), model)
            })
            .collect();
        sim.enable_brake_reach(models, Vec2::ZERO, 8.0)
            .expect("brake reach");
        let mut offsets = [0.0; 8];
        let delayed = sim
            .legs
            .iter()
            .position(|leg| leg.config.group == sim.group_order[0])
            .expect("first tetrad");
        offsets[delayed] = 0.06;
        sim.enable_walk_phase(WalkPhaseConfig {
            cycle_u: 40.0,
            duty_factor: 0.65,
            lift_offsets: offsets,
        })
        .expect("phase");
        let anchor = sim.legs[delayed].foot_world();
        let initial = sim.clone();
        let mut curved = initial.clone();
        assert!(curved.enable_curved_walk_phase(f64::NAN).is_err());
        curved.enable_curved_walk_phase(1.0).expect("A7 opt-in");
        let curved_straight = curved.step(30.0, 0.0).expect("straight with A7 enabled");
        let straight = sim.step(30.0, 0.0).expect("launch");
        assert_eq!(curved_straight, straight);
        assert_eq!(curved.trajectory_hash(), sim.trajectory_hash());
        assert_eq!(curved.walk_phase, sim.walk_phase);
        assert!(sim.legs[delayed].has_contact());
        assert_eq!(sim.legs[delayed].transition_count, 0);
        assert!(sim.walk_phase_cycles().expect("clock") > 0.0);
        let mut stopped = sim.clone();
        stopped.step(0.0, 0.0).expect("async stop");
        assert!(stopped.legs[delayed].mode.is_stance());
        assert!(stopped.legs[delayed].foot_world().dist(anchor) <= 1e-12);
        assert_eq!(stopped.legs[delayed].transition_count, 0);

        let lift_at = sim.walk_phase.expect("clock").pending[delayed].expect("pending");
        // A6 tuning must preserve even a reserved, not-yet-airborne foot.
        let mut blend = sim.clone();
        let mut target = initial.clone();
        target
            .walk_phase
            .as_mut()
            .expect("target phase")
            .config
            .cycle_u = 60.0;
        target.legs[delayed].config.home_local.x += 1.0;
        blend.blend_walk_from(&target, 0.5).expect("blend");
        assert_eq!(blend.tick, sim.tick);
        assert_eq!(blend.body, sim.body);
        for (before, after) in sim.legs.iter().zip(&blend.legs) {
            assert_eq!(before.mode, after.mode);
            assert_eq!(before.foot_world(), after.foot_world());
            assert_eq!(before.transition_count, after.transition_count);
            assert_eq!(before.last_transition_tick, after.last_transition_tick);
        }
        let phase = blend.walk_phase.expect("blended phase");
        assert_eq!(phase.pending, sim.walk_phase.expect("phase").pending);
        assert!((phase.config.cycle_u - 50.0).abs() <= 1e-12);
        assert!((phase.travel - sim.walk_phase.expect("phase").travel).abs() <= 1e-12);
        let mut earlier = blend.clone();
        earlier.shorten_next_walk_slot(0.0).expect("earlier slot");
        let advanced = earlier.walk_phase.expect("advanced phase");
        assert_eq!(advanced.travel, phase.travel);
        assert_eq!(advanced.group, phase.group);
        assert_eq!(advanced.config, phase.config);
        assert_eq!(advanced.pending, phase.pending);
        assert!(advanced.next_at <= phase.next_at);
        assert_eq!(earlier.legs, blend.legs);
        assert_eq!(earlier.body, blend.body);
        assert_eq!(earlier.tick, blend.tick);
        let prior_slot = earlier.clone();
        assert!(earlier.shorten_next_walk_slot(f64::NAN).is_err());
        assert_eq!(earlier, prior_slot);
        let unchanged = blend.clone();
        assert!(blend.blend_walk_from(&target, f64::NAN).is_err());
        assert_eq!(blend, unchanged);
        target.body_limits.max_accel *= 2.0;
        assert!(blend.blend_walk_from(&target, 0.5).is_err());
        assert_eq!(blend, unchanged);

        let mut replay = initial;
        replay.step(30.0, 0.0).expect("replay launch");
        while sim.legs[delayed].has_contact() {
            assert!(sim.legs[delayed].foot_world().dist(anchor) <= 1e-12);
            assert!(sim.tick < 30, "lift never became due");
            let frame = sim.step(30.0, 0.0).expect("distance tick");
            assert_eq!(replay.step(30.0, 0.0).expect("replay tick"), frame);
        }
        assert!(sim.walk_phase.expect("clock").travel + 1e-9 >= lift_at);
        assert!(sim.legs[delayed].foot_world().dist(anchor) <= 1e-12);
        assert_eq!(sim.legs[delayed].transition_count, 1);
    }

    #[test]
    fn brake_reach_lifts_endangered_anchor_without_recenter_at_rest() {
        use crate::{biomechanics::Anatomy, vec3::Vec3};
        let mut sim = simulation();
        sim.neighbor_pairs.clear();
        sim.enable_sequential_recenter();
        sim.enable_rest_hold();
        let anatomy = Anatomy {
            lengths: [8.0, 6.0, 65.0, 20.0, 45.0, 30.0, 10.0],
            radii: [2.0; 7],
            proximal_bend: 0.2,
            distal_bend: -0.2,
        };
        let models = sim
            .legs
            .iter()
            .map(|leg| {
                (
                    leg.config.name.clone(),
                    ReachModel::new(
                        Vec3::from_xy(leg.config.hip_local, 0.0),
                        32.0,
                        anatomy,
                        0.0,
                        0.0,
                    )
                    .expect("model"),
                )
            })
            .collect();
        sim.enable_brake_reach(models, Vec2::ZERO, 8.0)
            .expect("enable");
        // Re-entry must only change scheduling metadata on a clone.
        let mut resume = sim.clone();
        assert!(resume.resume_eligible());
        let group = resume.gait.groups[0].name.clone();
        resume.prefer_resume_group(&group).expect("resume group");
        assert_eq!(resume.body, sim.body);
        assert_eq!(resume.legs, sim.legs);
        assert!(resume
            .propose_resume_choice(BrakeChoice::new(sim.legs.len(), 0.5))
            .is_err());
        resume
            .propose_resume_choice(BrakeChoice::new(0, 0.5))
            .expect("resume choice");
        assert!(!resume.resume_eligible());
        assert!(resume
            .propose_resume_choice(BrakeChoice::new(1, 0.5))
            .is_err());
        // Start with anchors unchanged, but the body near posterior reach.
        sim.body.pos = Vec2::new(30.0, 0.0);
        sim.body.vel = 60.0;
        let before: Vec<_> = sim.legs.iter().map(Leg::foot_world).collect();
        let frame = sim.step(0.0, 0.0).expect("brake tick");
        assert!(frame.violations.is_empty(), "{:?}", frame.violations);
        assert!(sim.legs.iter().any(|leg| leg.mode.is_swing()));
        for (leg, foot) in sim.legs.iter().zip(before) {
            assert!(leg.foot_world().dist(foot) <= 1e-9);
        }
        for _ in 0..120 {
            if sim.rest_ready() {
                break;
            }
            let frame = sim.step(0.0, 0.0).expect("brake tail");
            assert!(frame.violations.is_empty(), "{:?}", frame.violations);
        }
        assert!(sim.rest_ready());
        let counts: Vec<_> = sim.legs.iter().map(|leg| leg.transition_count).collect();
        for _ in 0..60 {
            let frame = sim.step(0.0, 0.0).expect("hold");
            assert!(frame.violations.is_empty());
        }
        assert_eq!(
            counts,
            sim.legs
                .iter()
                .map(|leg| leg.transition_count)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn natural_stop_preserves_safe_non_neutral_anchors() {
        let mut sim = simulation();
        sim.enable_rest_hold();
        sim.enable_sequential_recenter();
        sim.body.pos = Vec2::new(1.0, 0.0);
        let anchors: Vec<_> = sim.legs.iter().map(Leg::foot_world).collect();
        assert!(sim.rest_ready());
        assert!(!sim.turn_entry().settled);
        for _ in 0..120 {
            let frame = sim.step(0.0, 0.0).expect("held Stop");
            assert!(frame.violations.is_empty(), "{:?}", frame.violations);
            assert!(frame.legs.iter().all(|leg| leg.stance));
            assert!(sim.rest_ready());
            for (leg, anchor) in sim.legs.iter().zip(&anchors) {
                assert!(leg.foot_world().dist(*anchor) < 1e-9);
            }
        }
        // Turning still requires precise preparation, not a false settled flag.
        let frame = sim.step_precise_turn_prepare(1e-9).expect("prepare turn");
        assert!(frame.active_group.is_some());
        assert!(frame.violations.is_empty());
    }

    #[test]
    fn sequential_micro_recenter_leaves_time_for_body_relaxation() {
        let mut sim = simulation();
        sim.enable_sequential_recenter();
        // Fedora H4.1-R1: after an early Stop, all eight anchors were
        // displaced by 0.369 u relative to the new resting body position.
        sim.body.pos = Vec2::new(0.369, 0.0);
        assert!(!sim.turn_entry().settled);
        for _ in 0..90 {
            let frame = sim.step(0.0, 0.0).expect("micro recenter");
            assert!(frame.violations.is_empty(), "{:?}", frame.violations);
            assert!(frame.legs.iter().filter(|leg| leg.stance).count() >= 7);
            assert!(frame.legs.iter().all(|leg| leg.swing_height <= 0.2));
            if sim.turn_entry().settled {
                return;
            }
        }
        panic!("eight micro corrections did not finish within 90 ticks");
    }

    // Reproduce the two post-brake states from the Fedora Stage 2.1 probe.
    fn residual_turn_entry(speed: f64, walk_ticks: usize) -> Simulation {
        let mut sim = simulation();
        for _ in 0..walk_ticks {
            let frame = sim.step(speed, 0.0).expect("walk");
            assert!(frame.violations.is_empty());
        }
        for _ in 0..300 {
            if sim.turn_entry().settled {
                return sim;
            }
            let frame = sim.step(0.0, 0.0).expect("brake and settle");
            assert!(frame.violations.is_empty());
        }
        panic!("legacy settle timeout");
    }

    #[test]
    fn legacy_turn_preference_can_lose_to_residual_posture() {
        for (speed, ticks) in [(35.0, 60), (45.0, 120)] {
            let mut sim = residual_turn_entry(speed, ticks);
            let entry = sim.turn_entry();
            assert!(entry.settled);
            assert!(entry.max_home_error > 1e-9);
            let mut first = None;
            for _ in 0..600 {
                let frame = sim.step_with_turn_group(0.3, "A").expect("turn");
                if frame.active_group.is_some() {
                    first = frame.active_group;
                    break;
                }
            }
            // Characterization of the legacy API, not the desired policy.
            assert_eq!(first.as_deref(), Some("B"), "{speed}/{ticks}");
        }
    }

    #[test]
    fn precise_turn_preparation_recenters_the_two_residual_entries() {
        for (speed, ticks) in [(35.0, 60), (45.0, 120)] {
            let mut sim = residual_turn_entry(speed, ticks);
            let before = sim.body;
            let threshold = sim.gait.settle_threshold;
            for _ in 0..300 {
                let entry = sim.turn_entry();
                if entry.settled && entry.max_home_error <= 1e-9 {
                    break;
                }
                let frame = sim.step_precise_turn_prepare(1e-9).expect("prepare");
                assert!(frame.violations.is_empty());
                assert!(frame.body.pos.dist(before.pos) < 1e-9);
                assert!((frame.body.heading - before.heading).abs() < 1e-9);
                assert!((sim.gait.settle_threshold - threshold).abs() < 1e-12);
            }
            let entry = sim.turn_entry();
            assert!(entry.settled);
            assert!(entry.max_home_error <= 1e-9, "{speed}/{ticks}: {entry:?}");
        }
    }

    #[test]
    fn invalid_precise_turn_preparation_is_atomic() {
        let mut sim = simulation();
        let before = sim.clone();
        for tolerance in [0.0, -1.0, f64::NAN, 1.0] {
            assert!(sim.step_precise_turn_prepare(tolerance).is_err());
            assert_eq!(sim, before);
        }
        sim.step(45.0, 0.0).expect("walk");
        let before = sim.clone();
        assert!(sim.step_precise_turn_prepare(1e-9).is_err());
        assert_eq!(sim, before);
    }

    #[test]
    fn strict_turn_never_falls_back_at_the_residual_entries() {
        for (speed, ticks) in [(35.0, 60), (45.0, 120)] {
            for omega in [0.01, 0.08, 0.3] {
                let mut sim = residual_turn_entry(speed, ticks);
                let mut first = None;
                for _ in 0..4000 {
                    let before = sim.clone();
                    let triggers = sim.turn_group_triggers(omega).expect("triggers");
                    assert_eq!(sim, before);
                    let frame = sim
                        .step_with_strict_turn_group(omega, "A")
                        .expect("strict entry");
                    assert!(frame.violations.is_empty());
                    assert!(frame.body.pos.dist(before.body.pos) < 1e-9);
                    if frame.active_group.is_some() {
                        assert!(triggers.iter().any(|(_, needs, _, _)| *needs));
                        first = frame.active_group;
                        break;
                    }
                }
                assert_eq!(first.as_deref(), Some("A"), "{speed}/{ticks}/{omega}");
            }
        }
    }

    #[test]
    fn strict_first_swing_respects_cooldown_atomically() {
        let mut sim = residual_turn_entry(35.0, 60);
        for _ in 0..600 {
            let triggers = sim.turn_group_triggers(0.3).expect("triggers");
            if triggers.iter().any(|(_, needs, _, _)| *needs) {
                let tick = sim.tick;
                for leg in &mut sim.legs {
                    if leg.config.group == "A" {
                        leg.last_transition_tick = Some(tick);
                    }
                }
                let before = sim.clone();
                assert!(sim.step_with_strict_turn_group(0.3, "A").is_err());
                assert_eq!(sim, before);
                return;
            }
            sim.step_with_strict_turn_group(0.3, "A")
                .expect("approach trigger");
        }
        panic!("no first swing trigger");
    }

    #[test]
    fn strict_turn_rejects_active_swing_without_mutating_state() {
        let mut sim = simulation();
        for _ in 0..600 {
            let frame = sim.step_with_strict_turn_group(0.3, "A").expect("entry");
            if frame.active_group.is_some() {
                break;
            }
        }
        assert!(sim.active_group().is_some());
        let before = sim.clone();
        assert!(sim.step_with_strict_turn_group(-0.3, "B").is_err());
        assert_eq!(sim, before);
    }

    #[test]
    fn stationary_preference_can_select_either_first_group() {
        for (omega, wanted) in [(0.12, "A"), (-0.12, "B")] {
            let mut sim = simulation();
            let start = sim.body.pos;
            let mut first = None;
            // Exercise the complete half-turn, then leave the scheduler in its normal mode.
            let ticks = (std::f64::consts::PI / 0.12 / sim.dt).ceil() as usize;
            for _ in 0..ticks {
                let frame = if first.is_none() {
                    sim.step_with_turn_group(omega, wanted).expect("turn")
                } else {
                    sim.step(0.0, omega).expect("turn")
                };
                assert!(frame.violations.is_empty());
                assert!(frame.body.pos.dist(start) < 1e-9);
                assert!(frame.legs.iter().filter(|leg| leg.stance).count() >= 4);
                if first.is_none() {
                    first = frame.active_group;
                }
            }
            assert_eq!(first.as_deref(), Some(wanted));
        }
    }

    #[test]
    fn invalid_turn_preference_does_not_mutate_state() {
        let mut sim = simulation();
        let before = sim.clone();
        assert!(sim.step_with_turn_group(0.12, "missing").is_err());
        assert_eq!(sim, before);
        sim.step(45.0, 0.0).expect("walk");
        let before = sim.clone();
        assert!(sim.step_with_turn_group(0.12, "A").is_err());
        assert_eq!(sim, before);
    }

    #[test]
    fn turn_entry_is_read_only_and_requires_home_posture() {
        let mut sim = simulation();
        let before = sim.clone();
        let entry = sim.turn_entry();
        assert!(entry.settled);
        assert_eq!(entry.stance_count, sim.legs.len());
        assert_eq!(sim, before);
        for _ in 0..120 {
            sim.step(45.0, 0.0).expect("walk");
        }
        assert!(!sim.turn_entry().settled);
        for _ in 0..300 {
            let frame = sim.step(0.0, 0.0).expect("settle");
            assert!(frame.violations.is_empty());
            if sim.turn_entry().settled {
                break;
            }
        }
        assert!(sim.turn_entry().settled);
    }

    #[test]
    fn apply_frame_delta_translates_world_state_without_changing_clock_or_controls() {
        let mut sim = simulation();
        // Avança até existir ao menos um swing real; assim o teste cobre
        // start/end e o avanço temporal, além das âncoras em stance.
        for _ in 0..180 {
            sim.step(45.0, 0.0).expect("tick inicial");
            if sim.legs.iter().any(|leg| leg.mode.is_swing()) {
                break;
            }
        }
        assert!(
            sim.legs.iter().any(|leg| leg.mode.is_swing()),
            "esperava ao menos uma pata em swing"
        );
        assert!(
            sim.legs.iter().any(|leg| leg.mode.is_stance()),
            "esperava ao menos uma pata em stance"
        );
        let before_tick = sim.tick;
        let before_heading = sim.body.heading;
        let before_vel = sim.body.vel;
        let before_omega = sim.body.omega;
        let before_modes = sim.legs.iter().map(|leg| leg.mode).collect::<Vec<_>>();
        let before_ik = sim.legs.iter().map(|leg| leg.last_ik).collect::<Vec<_>>();
        assert!(
            before_ik.iter().all(Option::is_some),
            "o cache IK precisa estar inicializado"
        );
        let before_transitions = sim
            .legs
            .iter()
            .map(|leg| leg.transition_count)
            .collect::<Vec<_>>();
        let before_transition_ticks = sim
            .legs
            .iter()
            .map(|leg| leg.last_transition_tick)
            .collect::<Vec<_>>();
        let delta = Vec2::new(37.5, -21.25);
        let before_feet = sim
            .legs
            .iter()
            .map(|leg| leg.foot_world())
            .collect::<Vec<_>>();

        sim.apply_frame_delta(delta).expect("delta finito");

        assert_eq!(sim.tick, before_tick);
        assert_eq!(sim.body.heading, before_heading);
        assert_eq!(sim.body.vel, before_vel);
        assert_eq!(sim.body.omega, before_omega);
        assert_eq!(
            sim.legs
                .iter()
                .map(|leg| leg.transition_count)
                .collect::<Vec<_>>(),
            before_transitions
        );
        assert_eq!(
            sim.legs
                .iter()
                .map(|leg| leg.last_transition_tick)
                .collect::<Vec<_>>(),
            before_transition_ticks,
        );
        for (index, leg) in sim.legs.iter().enumerate() {
            assert!(leg.foot_world().dist(before_feet[index].add(delta)) < 1e-9);
            let old_ik = before_ik[index].expect("cache IK anterior");
            let new_ik = leg.last_ik.expect("cache IK após frame_delta");
            assert!(new_ik.joint.dist(old_ik.joint.add(delta)) < 1e-9);
            assert!(new_ik.foot.dist(old_ik.foot.add(delta)) < 1e-9);
            assert_eq!(new_ik.reached, old_ik.reached);
            match (before_modes[index], leg.mode) {
                (LegMode::Stance { foot_world: old }, LegMode::Stance { foot_world: new }) => {
                    assert!(new.dist(old.add(delta)) < 1e-9);
                }
                (
                    LegMode::Swing {
                        start: old_start,
                        end: old_end,
                        elapsed: old_elapsed,
                        duration: old_duration,
                        h_max: old_h,
                    },
                    LegMode::Swing {
                        start,
                        end,
                        elapsed,
                        duration,
                        h_max,
                    },
                ) => {
                    assert!(start.dist(old_start.add(delta)) < 1e-9);
                    assert!(end.dist(old_end.add(delta)) < 1e-9);
                    assert_eq!(elapsed, old_elapsed);
                    assert_eq!(duration, old_duration);
                    assert_eq!(h_max, old_h);
                }
                _ => panic!("frame_delta não pode alterar modo"),
            }
        }
    }

    proptest! {
        #[test]
        fn apply_frame_delta_is_equivariant_for_generated_delta_sequences(
            dx in -50.0f64..50.0,
            dy in -50.0f64..50.0,
            ticks in 1usize..45,
        ) {
            let mut reference = simulation();
            let mut carried = simulation();

            // Inicia com estado dinâmico real, contendo stance, swing e caches IK.
            for _ in 0..180 {
                reference.step(45.0, 0.0).expect("tick referência inicial");
                carried.step(45.0, 0.0).expect("tick carregado inicial");
            }
            prop_assert!(carried.legs.iter().any(|leg| leg.mode.is_swing()));
            prop_assert!(carried.legs.iter().any(|leg| leg.mode.is_stance()));

            let mut accumulated = Vec2::ZERO;
            for tick in 0..ticks {
                let delta = Vec2::new(
                    dx * ((tick % 5 + 1) as f64) / 50.0,
                    dy * ((tick % 7 + 1) as f64) / 50.0,
                );
                carried.apply_frame_delta(delta).expect("frame_delta gerado finito");
                accumulated = accumulated.add(delta);

                let desired_v = if tick % 9 < 6 { 45.0 } else { 0.0 };
                let desired_omega = if (tick / 6) % 2 == 0 { 0.25 } else { -0.25 };
                let expected = reference.step(desired_v, desired_omega).expect("step referência");
                let actual = carried.step(desired_v, desired_omega).expect("step carregado");

                prop_assert_eq!(expected.tick, actual.tick);
                prop_assert!(actual.body.pos.dist(expected.body.pos.add(accumulated)) < 1e-9);
                prop_assert!((actual.body.heading - expected.body.heading).abs() < 1e-12);
                prop_assert!((actual.body.vel - expected.body.vel).abs() < 1e-12);
                prop_assert!((actual.body.omega - expected.body.omega).abs() < 1e-12);
                prop_assert_eq!(expected.active_group, actual.active_group);
                prop_assert_eq!(expected.legs.len(), actual.legs.len());
                for (left, right) in expected.legs.iter().zip(&actual.legs) {
                    prop_assert_eq!(&left.name, &right.name);
                    prop_assert_eq!(left.stance, right.stance);
                    prop_assert!(right.hip_world.dist(left.hip_world.add(accumulated)) < 1e-9);
                    prop_assert!(right.joint_world.dist(left.joint_world.add(accumulated)) < 1e-9);
                    prop_assert!(right.ik_foot_world.dist(left.ik_foot_world.add(accumulated)) < 1e-9);
                    prop_assert!(right.foot_world.dist(left.foot_world.add(accumulated)) < 1e-9);
                }
                prop_assert_eq!(expected.support_hull.len(), actual.support_hull.len());
                for (left, right) in expected.support_hull.iter().zip(&actual.support_hull) {
                    prop_assert!(right.dist(left.add(accumulated)) < 1e-9);
                }
            }
        }
    }

    #[test]
    fn apply_frame_delta_is_atomic_for_non_finite_results() {
        let mut sim = simulation();
        // A posição inicial permanece finita, mas somar MAX deve transbordar.
        sim.body.pos.x = f64::MAX * 0.75;
        let before = sim.clone();
        let result = sim.apply_frame_delta(Vec2::new(f64::MAX, f64::MAX));
        assert!(result.is_err());
        assert_eq!(sim, before);
    }

    #[test]
    fn apply_frame_delta_preserves_equivariance_over_many_ticks() {
        let mut reference = simulation();
        let mut carried = simulation();
        let mut accumulated = Vec2::ZERO;
        for tick in 0..240 {
            let delta = Vec2::new((tick % 7) as f64 * 0.013, -((tick % 5) as f64) * 0.017);
            carried.apply_frame_delta(delta).expect("delta finito");
            accumulated = accumulated.add(delta);
            let desired_v = if tick < 180 { 45.0 } else { 0.0 };
            let desired_omega = if (tick / 30) % 2 == 0 { 0.25 } else { -0.25 };
            let a = reference
                .step(desired_v, desired_omega)
                .expect("tick referência");
            let b = carried
                .step(desired_v, desired_omega)
                .expect("tick carregado");
            assert!(b.body.pos.dist(a.body.pos.add(accumulated)) < 1e-9);
            assert_eq!(a.body.heading, b.body.heading);
            assert_eq!(a.body.vel, b.body.vel);
            assert_eq!(a.body.omega, b.body.omega);
            assert_eq!(a.tick, b.tick);
            for (left, right) in a.legs.iter().zip(&b.legs) {
                assert_eq!(left.name, right.name);
                assert!(right.foot_world.dist(left.foot_world.add(accumulated)) < 1e-9);
                assert!(right.joint_world.dist(left.joint_world.add(accumulated)) < 1e-9);
                assert_eq!(left.stance, right.stance);
            }
        }
    }

    #[test]
    fn stationary_body_keeps_all_legs_in_stance() {
        let mut sim = simulation();
        let frame = sim.step(0.0, 0.0).expect("tick");
        assert_eq!(frame.legs.iter().filter(|l| l.stance).count(), 8);
        assert!(frame.violations.is_empty(), "{:?}", frame.violations);
    }

    #[test]
    fn straight_walk_alternates_the_two_tetrapod_groups() {
        let mut sim = simulation();
        let mut starts = Vec::new();
        for _ in 0..600 {
            let frame = sim.step(45.0, 0.0).expect("tick");
            if let Some(group) = frame.active_group {
                if starts.last() != Some(&group) {
                    starts.push(group);
                }
            }
            assert!(
                frame.violations.is_empty(),
                "tick {}: {:?}",
                frame.tick,
                frame.violations
            );
            assert!(frame.legs.iter().filter(|leg| leg.stance).count() >= 4);
        }
        assert!(starts.len() >= 4, "grupos insuficientes: {starts:?}");
        for pair in starts.windows(2) {
            assert_ne!(pair[0], pair[1], "grupos não alternaram: {starts:?}");
        }
    }

    #[test]
    fn bend_is_uniform_per_side_and_opposite_between_sides() {
        let s = species();
        let left_bend = s.legs.iter().find(|leg| leg.name == "L1").expect("L1").bend;
        let right_bend = s.legs.iter().find(|leg| leg.name == "R1").expect("R1").bend;
        assert_ne!(left_bend, right_bend, "os lados precisam de bends opostos");
        for leg in &s.legs {
            if leg.name.starts_with('L') {
                assert_eq!(
                    leg.bend, left_bend,
                    "bend inconsistente no lado esquerdo: {}",
                    leg.name
                );
            } else if leg.name.starts_with('R') {
                assert_eq!(
                    leg.bend, right_bend,
                    "bend inconsistente no lado direito: {}",
                    leg.name
                );
            }
        }
    }

    #[test]
    fn body_rotation_updates_world_hip_and_foot_coordinates() {
        let mut sim = simulation();
        let frame = sim.step(0.0, core::f64::consts::FRAC_PI_2).expect("tick");
        let l1 = frame.legs.iter().find(|leg| leg.name == "L1").expect("L1");
        assert!(l1.hip_world.is_finite());
        assert!(frame.violations.is_empty(), "{:?}", frame.violations);
    }

    #[test]
    fn group_cannot_start_while_the_other_group_is_swinging() {
        let mut sim = simulation();
        for _ in 0..100 {
            let frame = sim.step(55.0, 0.0).expect("tick");
            let swinging_groups: BTreeSet<String> = frame
                .legs
                .iter()
                .filter(|leg| !leg.stance)
                .map(|leg| leg.group.clone())
                .collect();
            assert!(swinging_groups.len() <= 1);
            assert!(frame.legs.iter().filter(|leg| leg.stance).count() >= 4);
        }
    }

    #[test]
    fn repeated_runs_have_the_same_trajectory_hash() {
        let mut a = simulation();
        let mut b = simulation();
        for _ in 0..300 {
            let fa = a.step(35.0, 0.15).expect("tick a");
            let fb = b.step(35.0, 0.15).expect("tick b");
            assert_eq!(fa, fb);
        }
        assert_eq!(a.trajectory_hash(), b.trajectory_hash());
    }

    #[test]
    fn deterministic_random_commands_run_ten_thousand_ticks_with_equal_hashes() {
        fn run(seed: u64) -> u64 {
            let mut sim = simulation();
            let mut rng = Pcg32::from_seed(seed);
            for _ in 0..10_000 {
                let v = rng.range(-16.0, 16.0);
                let omega = rng.range(-0.12, 0.12);
                let frame = sim.step(v, omega).expect("tick fuzz válido");
                assert!(
                    frame.violations.is_empty(),
                    "tick {}: {:?}",
                    frame.tick,
                    frame.violations
                );
            }
            sim.trajectory_hash()
        }
        let first = run(0x5eed_2026);
        let second = run(0x5eed_2026);
        assert_eq!(
            first, second,
            "mesma seed/comandos devem produzir hash idêntico"
        );
    }

    #[test]
    fn non_finite_initial_body_velocity_is_rejected() {
        let mut body = Body::new(Vec2::ZERO, 0.0);
        body.vel = f64::NAN;
        assert!(Simulation::new(
            body,
            BodyLimits {
                max_accel: 10.0,
                max_decel: None,
                max_omega: 1.0
            },
            species(),
            1.0 / 60.0,
        )
        .is_err());
    }

    #[test]
    fn hip_outside_body_contour_is_rejected() {
        let mut sp = species();
        sp.legs[0].hip_local.x = 111.0;
        assert!(Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: 10.0,
                max_decel: None,
                max_omega: 1.0
            },
            sp,
            1.0 / 60.0,
        )
        .is_err());
    }

    #[test]
    fn step_frequency_increases_with_translation_speed() {
        fn group_starts(speed: f64) -> usize {
            let mut sim = simulation();
            let mut previous: Option<String> = None;
            let mut starts = 0;
            for _ in 0..600 {
                let frame = sim.step(speed, 0.0).expect("tick");
                if let Some(group) = frame.active_group {
                    if previous.as_ref() != Some(&group) {
                        starts += 1;
                        previous = Some(group);
                    }
                } else {
                    previous = None;
                }
                assert!(
                    frame.violations.is_empty(),
                    "tick {}: {:?}",
                    frame.tick,
                    frame.violations
                );
            }
            starts
        }
        assert!(group_starts(50.0) > group_starts(20.0));
    }

    #[test]
    fn swing_foot_is_smooth_and_does_not_teleport() {
        let mut sim = simulation();
        let mut previous: Option<Vec<Vec2>> = None;
        for _ in 0..180 {
            let frame = sim.step(50.0, 0.0).expect("tick");
            if let Some(old) = &previous {
                for (leg, p) in frame.legs.iter().zip(old) {
                    assert!(leg.foot_world.dist(*p) <= sim.gait.max_foot_speed * sim.dt + 1e-8);
                }
            }
            previous = Some(frame.legs.iter().map(|leg| leg.foot_world).collect());
        }
    }
}
