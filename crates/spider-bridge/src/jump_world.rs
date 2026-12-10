//! Experimental static-world preflight for same-plane, same-rail jumps.
//! This module does NOT advance the canonical simulation, motor or clocks.
use crate::{compact::constraints, spatial_audit::AuditLimits};
use spider_core::{
    biomechanics::{
        jump::{plan_jump_timed, JumpPlan},
        Frame3D,
    },
    geometry::segment_distance,
    vec3::Vec3,
    FrameReport, Simulation, Vec2,
};
use spider_world::{continuous::ContinuousWorld, Rect, World};

const TOL: f64 = 1e-7;
// Circumscribes both B6 body ellipsoids, including the displaced abdomen.
const BODY_RADIUS: f64 = 119.0;

fn xy(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.y)
}

fn inside_with_radius(rect: Rect, p: Vec2, radius: f64) -> bool {
    p.is_finite()
        && radius.is_finite()
        && radius >= 0.0
        && rect.contains(p - Vec2::new(radius, radius))
        && rect.contains(p + Vec2::new(radius, radius))
}

/// Spatial trajectory gate, not a substitute for the core jump IK checks.
/// Requires the exact same visible straight rail span for takeoff and landing;
/// no crossing corners, gaps, windows, or unknown physical support. The world
/// models a flat desktop, not solid window geometry.
pub fn check_world(plan: &JumpPlan, world: &World, rail_id: &str) -> Result<(), String> {
    let first = &plan.samples.first().ok_or("empty jump")?.pose;
    let last = &plan.samples.last().ok_or("empty jump")?.pose;
    let from = xy(first.body.origin);
    let to = xy(last.body.origin);
    let rail = world.rail(rail_id).ok_or("jump rail absent")?;
    let a = world
        .project_visible(rail_id, from)
        .ok_or("jump takeoff not visible")?;
    let b = world
        .project_visible(rail_id, to)
        .ok_or("jump landing not visible")?;
    let lo = a.s.min(b.s);
    let hi = a.s.max(b.s);
    if a.distance > TOL
        || b.distance > TOL
        || !world.segment_is_visible(from, to)
        || !rail.visible.iter().any(|v| lo >= v.start && hi <= v.end)
        || !rail.cumulative.windows(2).any(|s| lo >= s[0] && hi <= s[1])
    {
        return Err("jump requires a single visible straight rail span".into());
    }
    check_physical(plan, world.screen, world.safe_zone, world.r_max)
}

/// H1.5 offline geometry gate for the continuous ground. Every existing
/// sampled body/capsule and settled endpoint constraint is retained; only
/// the legacy topological rail requirement is absent. No motor or clock is
/// advanced here. Core IK/dynamics must already have produced the plan.
pub fn check_continuous_world(plan: &JumpPlan, world: ContinuousWorld) -> Result<(), String> {
    check_physical(
        plan,
        world.screen(),
        world.safe_zone(),
        world.envelope().foot_reach(),
    )?;
    if plan
        .samples
        .iter()
        .any(|s| !world.contains_center(xy(s.pose.body.origin)))
    {
        return Err("jump center outside continuous domain".into());
    }
    for f in [
        &plan.samples[0].pose,
        &plan.samples[plan.samples.len() - 1].pose,
    ] {
        if f.legs
            .iter()
            .any(|leg| !world.contains_foot(xy(f.body.origin), xy(leg.target)))
        {
            return Err("jump endpoint foot outside continuous domain".into());
        }
    }
    Ok(())
}

fn check_physical(
    plan: &JumpPlan,
    screen: Rect,
    safe_zone: Rect,
    r_max: f64,
) -> Result<(), String> {
    let first = &plan.samples.first().ok_or("empty jump")?.pose;
    let last = &plan.samples.last().ok_or("empty jump")?.pose;
    for sample in &plan.samples {
        let f = &sample.pose;
        let center = xy(f.body.origin);
        if !safe_zone.contains(center) || !inside_with_radius(screen, center, BODY_RADIUS) {
            return Err(format!(
                "jump body outside screen/safe zone substep {}",
                f.tick
            ));
        }
        for leg in &f.legs {
            let g = leg
                .geometry
                .as_ref()
                .map_err(|e| format!("jump world IK {}: {e:?}", leg.name))?;
            for (i, segment) in g.joints.windows(2).enumerate() {
                if segment
                    .iter()
                    .any(|p| !inside_with_radius(screen, xy(*p), leg.anatomy.radii[i]))
                {
                    return Err(format!(
                        "jump capsule outside screen {}:{i} substep {}",
                        leg.name, f.tick
                    ));
                }
            }
        }
    }
    for f in [first, last] {
        if f.legs.len() != 8
            || f.legs.iter().any(|leg| {
                !leg.stance
                    || leg.target.z.abs() > TOL
                    || xy(leg.target).dist(xy(f.body.origin)) > r_max
            })
        {
            return Err("jump endpoint outside settled planar envelope".into());
        }
    }
    Ok(())
}

/// Generate and fully preflight one candidate. Failure returns no partial plan.
/// The caller must still require a settled motor and protect against world
/// changes before attempting active execution in a later integration.
pub fn plan_rail_jump(
    start: &Frame3D,
    world: &World,
    rail_id: &str,
    distance: f64,
    flight_ticks: u32,
    limits: AuditLimits,
    max_foot_speed: f64,
) -> Result<JumpPlan, String> {
    let plan = plan_jump_timed(
        start,
        distance,
        flight_ticks,
        constraints(limits),
        limits.min_gap,
        max_foot_speed,
    )?;
    check_world(&plan, world, rail_id)?;
    Ok(plan)
}

fn matches_endpoint(sim: &Simulation, pose: &Frame3D) -> bool {
    sim.body.pos.dist(xy(pose.body.origin)) <= TOL
        && (sim.body.heading - pose.body.yaw).abs() <= TOL
        && sim.legs.len() == pose.legs.len()
        && sim.legs.iter().all(|leg| {
            pose.legs.iter().any(|p| {
                p.name == leg.config.name
                    && p.stance
                    && leg.mode.is_stance()
                    && p.target.z.abs() <= TOL
                    && xy(p.target).dist(leg.foot_world()) <= TOL
            })
        })
}

/// Offline landing compatibility check only. Uses a translated CLONE of the
/// settled planar state; does not label this movement as surface transport or
/// publish a Runtime tick. The returned frame retains the old canonical tick.
/// Active landing handoff will require explicit clock and navigator contracts.
pub fn preview_landing(sim: &Simulation, plan: &JumpPlan) -> Result<FrameReport, String> {
    let first = &plan.samples.first().ok_or("empty jump")?.pose;
    let last = plan.samples.last().ok_or("empty jump")?;
    if !sim.turn_entry().settled
        || !matches_endpoint(sim, first)
        || !last.velocity.is_finite()
        || last.velocity.len() > TOL
    {
        return Err("jump landing preview requires matching settled start and stop".into());
    }
    let mut candidate = sim.clone();
    candidate.apply_frame_delta(xy(last.pose.body.origin) - sim.body.pos)?;
    if !matches_endpoint(&candidate, &last.pose) || !candidate.turn_entry().settled {
        return Err("jump landing anchors do not match planar state".into());
    }
    let frame = candidate.initial_frame()?;
    if !frame.violations.is_empty() {
        return Err(format!(
            "jump landing planar violations: {:?}",
            frame.violations
        ));
    }
    for (a, b) in &candidate.neighbor_pairs {
        let x = frame
            .legs
            .iter()
            .find(|l| &l.name == a)
            .ok_or("missing landing neighbor")?;
        let y = frame
            .legs
            .iter()
            .find(|l| &l.name == b)
            .ok_or("missing landing neighbor")?;
        for (p, q) in [
            (x.hip_world, x.joint_world),
            (x.joint_world, x.ik_foot_world),
        ] {
            for (r, s) in [
                (y.hip_world, y.joint_world),
                (y.joint_world, y.ik_foot_world),
            ] {
                let gap = segment_distance(p, q, r, s);
                if !gap.is_finite() || gap < 8.0 {
                    return Err(format!("jump landing planar reserve {a}/{b}: {gap}"));
                }
            }
        }
    }
    Ok(frame)
}
