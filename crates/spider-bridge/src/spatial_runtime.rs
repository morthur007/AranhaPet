//! B5 opt-in adapter: selected compact anatomy protects canonical Runtime ticks.
use crate::{
    compact::{load_candidate, CANDIDATES},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{check_body_clearance, BodyClearance, Frame3D, Shadow3D},
    Vec2,
};
use spider_runtime::{
    transaction::{TickContext, TickDisposition, TransactionPolicy},
    Runtime, RuntimeFrame,
};
use spider_world::{
    invariants::{body_is_in_safe_zone, foot_is_on_screen, foot_is_within_r_max},
    World,
};
use std::path::Path;

#[derive(Clone)]
struct State {
    shadow: Shadow3D,
    audit: Audit,
    last: Option<Frame3D>,
    transport_ticks: u64,
    max_body_speed: f64,
    body_clearance: Option<BodyClearance>,
}

#[derive(Clone)]
pub struct SpatialRuntime {
    policy: TransactionPolicy,
    limits: AuditLimits,
    state: State,
}

impl SpatialRuntime {
    /// Selected B4 profile. The original species, gait and R_canon are untouched.
    pub fn new(
        species: &CanonicalSpecies,
        anatomy: &Path,
        limits: AuditLimits,
    ) -> Result<Self, String> {
        Ok(Self {
            policy: TransactionPolicy::default(),
            limits,
            state: State {
                shadow: load_candidate(species, anatomy, limits, Some(CANDIDATES[0]))?,
                audit: Audit::default(),
                last: None,
                transport_ticks: 0,
                max_body_speed: 0.0,
                body_clearance: None,
            },
        })
    }

    pub fn policy(&self) -> &TransactionPolicy {
        &self.policy
    }
    pub(crate) fn limits(&self) -> AuditLimits {
        self.limits
    }
    pub fn audit(&self) -> &Audit {
        &self.state.audit
    }
    pub fn last_pose(&self) -> Option<&Frame3D> {
        self.state.last.as_ref()
    }
    pub fn transport_ticks(&self) -> u64 {
        self.state.transport_ticks
    }
    pub fn max_body_speed(&self) -> f64 {
        self.state.max_body_speed
    }

    /// Minimum conservative gaps across committed frames, including the initial pose.
    pub fn body_clearance(&self) -> Option<BodyClearance> {
        self.state.body_clearance
    }

    /// Read the actual takeoff pose without advancing the observer. A fresh
    /// runtime has not observed tick zero yet, so use a disposable clone.
    pub(crate) fn jump_start_pose(&self, sim: &spider_core::Simulation) -> Result<Frame3D, String> {
        if self.policy.latched() || !sim.turn_entry().settled {
            return Err("jump requires an unlatched settled spatial runtime".into());
        }
        if let Some(pose) = &self.state.last {
            if pose.tick != sim.tick {
                return Err("jump start observer clock mismatch".into());
            }
            return Ok(pose.clone());
        }
        let frame = sim.clone().initial_frame()?;
        self.state
            .shadow
            .clone()
            .observe(&frame, sim.dt, Vec2::ZERO)
    }

    /// Preflight a neutral observer at the future landing. Preserve all
    /// walking evidence and policy counters; jump evidence is separate.
    pub(crate) fn landing_observer(
        &self,
        frame: &spider_core::FrameReport,
        endpoint: &Frame3D,
        dt: f64,
    ) -> Result<Self, String> {
        const TOL: f64 = 1e-7;
        let mut state = self.state.clone();
        state.shadow = state.shadow.neutral_after_jump();
        let pose = state.shadow.observe(frame, dt, Vec2::ZERO)?;
        if pose.body.origin.dist(endpoint.body.origin) > TOL
            || (pose.body.yaw - endpoint.body.yaw).abs() > TOL
            || (pose.body.pitch - endpoint.body.pitch).abs() > TOL
            || (pose.body.roll - endpoint.body.roll).abs() > TOL
            || (pose.body.abdomen_pitch - endpoint.body.abdomen_pitch).abs() > TOL
            || (pose.body.abdomen_yaw - endpoint.body.abdomen_yaw).abs() > TOL
            || pose.legs.len() != endpoint.legs.len()
            || pose.legs.iter().any(|leg| {
                !endpoint.legs.iter().any(|other| {
                    leg.name == other.name
                        && leg.anatomy == other.anatomy
                        && leg.stance
                        && other.stance
                        && leg.target.dist(other.target) <= TOL
                        && match (leg.geometry, other.geometry) {
                            (Ok(a), Ok(b)) => {
                                a.joints.iter().zip(b.joints).all(|(x, y)| x.dist(y) <= TOL)
                            }
                            _ => false,
                        }
                })
            })
        {
            return Err("jump landing spatial continuity mismatch".into());
        }
        let mut current = Audit::default();
        current.observe(&pose, self.limits, dt, &mut std::io::sink())?;
        if !current.passed() || !frame.violations.is_empty() {
            return Err("jump landing observer rejected".into());
        }
        let gap = check_body_clearance(&pose)?;
        state.body_clearance = Some(state.body_clearance.map_or(gap, |previous| BodyClearance {
            min_leg_gap: previous.min_leg_gap.min(gap.min_leg_gap),
            min_floor_gap: previous.min_floor_gap.min(gap.min_floor_gap),
        }));
        state.last = Some(pose);
        Ok(Self {
            policy: self.policy.clone(),
            limits: self.limits,
            state,
        })
    }

    /// One tick or no commit. Initial observer state is also transactional.
    pub fn tick(
        &mut self,
        runtime: &mut Runtime,
        ctx: TickContext<'_>,
    ) -> Result<(RuntimeFrame, TickDisposition), String> {
        let mut state = self.state.clone();
        let limits = self.limits;
        if state.last.is_none() {
            // Snapshot a clone: do not let initial_frame mutate legacy IK caches.
            let initial = ctx.sim.clone().initial_frame()?;
            let pose = state.shadow.observe(&initial, ctx.sim.dt, Vec2::ZERO)?;
            let mut initial_audit = Audit::default();
            initial_audit.observe(&pose, limits, ctx.sim.dt, &mut std::io::sink())?;
            if !initial_audit.passed() || !initial.violations.is_empty() {
                return Err("initial compact posture rejected".into());
            }
            state.body_clearance = Some(check_body_clearance(&pose)?);
            state.last = Some(pose);
        }
        let result = self
            .policy
            .tick(runtime, ctx, &mut state, |state, frame, world, dt| {
                check_planar(frame, world)?;
                let pose = state
                    .shadow
                    .observe(&frame.frame, dt, frame.world_update.delta)?;
                let mut evidence = Vec::new();
                // Fresh audit is the hard gate; cumulative audit is evidence only.
                let mut current = Audit::default();
                current.observe(&pose, limits, dt, &mut evidence)?;
                if !current.passed() {
                    return Err(format!(
                        "spatial tick {}: {}",
                        pose.tick,
                        String::from_utf8_lossy(&evidence)
                    ));
                }
                let gap = check_body_clearance(&pose)?;
                state.body_clearance =
                    Some(state.body_clearance.map_or(gap, |previous| BodyClearance {
                        min_leg_gap: previous.min_leg_gap.min(gap.min_leg_gap),
                        min_floor_gap: previous.min_floor_gap.min(gap.min_floor_gap),
                    }));
                state
                    .audit
                    .observe(&pose, limits, dt, &mut std::io::sink())?;
                state.transport_ticks += u64::from(frame.world_update.delta.len() > 1e-9);
                state.max_body_speed = state.max_body_speed.max(frame.frame.body.vel.abs());
                state.last = Some(pose);
                Ok(())
            })?;
        self.state = state;
        Ok(result)
    }

    /// Explicit recovery only. No automatic retry loop on an infeasible route.
    pub fn resume(&mut self, runtime: &mut Runtime, ctx: TickContext<'_>) -> Result<(), String> {
        if !ctx.changes.is_empty() {
            return Err("apply world inputs in a tick before resume".into());
        }
        self.policy.resume(runtime, ctx)
    }
}

fn check_planar(frame: &RuntimeFrame, world: &World) -> Result<(), String> {
    let f = &frame.frame;
    if !f.violations.is_empty()
        || frame.invalid_path_edge.is_some()
        || frame.unsafe_path_point.is_some()
        || !body_is_in_safe_zone(world, f.body.pos)
        || f.legs.iter().filter(|l| l.stance).count() < 4
        || f.legs.iter().any(|l| {
            !foot_is_on_screen(world, l.foot_world)
                || !foot_is_within_r_max(f.body.pos, l.foot_world, world.r_max)
        })
    {
        return Err(format!("planar/world gate rejected tick {}", f.tick));
    }
    Ok(())
}
