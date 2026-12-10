//! J1 offline, forward-only, same-plane jump candidate. No Runtime mutation.
//! Kinematic propulsion and braking, ballistic flight, fixed gravity. This
//! does not model forces, energy, dynamic stability or continuous collision.
use super::{
    check_body_clearance, joint_angles, segment_distance, solve_leg_bounded, Frame3D, Leg3D,
    LegConstraints, LegGeometry, LegRequest,
};
use crate::vec3::Vec3;

pub mod dynamics;

pub const SUBSTEPS_PER_TICK: u32 = 16;
pub const JUMP_DT: f64 = 1.0 / 960.0;
pub const PREP_END: u32 = 96;
pub const LAUNCH_END: u32 = 144;
pub const FLIGHT_END: u32 = 336;
pub const LAND_END: u32 = 384;
pub const JUMP_END: u32 = 480;
pub const GRAVITY: f64 = 1800.0;
const HEIGHT: f64 = 32.0;
const CROUCH: f64 = 4.5;
const FRONT_LIFT: f64 = 6.0;
const REAR_LIFT: f64 = 12.0;
const EPS: f64 = 1e-7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpPhase {
    Prepare,
    Launch,
    Flight,
    Land,
    Recover,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JumpSample {
    pub phase: JumpPhase,
    pub velocity: Vec3,
    /// Tick counts local 960 Hz substeps, NOT canonical Runtime ticks.
    pub pose: Frame3D,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpMetrics {
    pub min_reach: f64,
    pub min_leg_gap: f64,
    pub min_body_gap: f64,
    pub min_floor_gap: f64,
    pub max_foot_speed: f64,
    pub max_segment_rate_deg_s: f64,
    pub min_rear_extension: f64,
    pub min_front_compression: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JumpPlan {
    pub samples: Vec<JumpSample>,
    pub metrics: JumpMetrics,
}

#[derive(Debug, Clone, Copy)]
struct Motion {
    phase: JumpPhase,
    x: f64,
    z: f64,
    vx: f64,
    vz: f64,
    front_x: f64,
    front_z: f64,
    rear_x: f64,
    rear_z: f64,
}

fn smooth(s: f64) -> f64 {
    s * s * (3.0 - 2.0 * s)
}
fn smooth_derivative(s: f64) -> f64 {
    6.0 * s * (1.0 - s)
}
fn time(n: u32) -> f64 {
    f64::from(n) * JUMP_DT
}

// All boundaries stay aligned to the canonical 60 Hz clock.
fn boundaries(flight_ticks: u32) -> (u32, u32, u32) {
    let flight_end = LAUNCH_END + flight_ticks * SUBSTEPS_PER_TICK;
    let land_end = flight_end + (LAND_END - FLIGHT_END);
    let jump_end = land_end + (JUMP_END - LAND_END);
    (flight_end, land_end, jump_end)
}

fn motion(i: u32, distance: f64, flight_ticks: u32) -> Motion {
    let (flight_end, land_end, jump_end) = boundaries(flight_ticks);
    let prep = time(PREP_END);
    let launch = time(LAUNCH_END - PREP_END);
    let flight = time(flight_end - LAUNCH_END);
    let land = time(land_end - flight_end);
    let recover = time(jump_end - land_end);
    let vx = distance / (flight + (launch + land) * 0.5);
    let vz = GRAVITY * flight * 0.5;
    let launch_x = vx * launch * 0.5;
    let launch_z = HEIGHT - CROUCH + vz * launch * 0.5;
    let front_z = FRONT_LIFT + vz * launch * 0.5;
    let land_x = launch_x + vx * flight;
    let mut m = Motion {
        phase: JumpPhase::Prepare,
        x: 0.0,
        z: HEIGHT,
        vx: 0.0,
        vz: 0.0,
        front_x: 0.0,
        front_z: 0.0,
        rear_x: 0.0,
        rear_z: 0.0,
    };
    if i < PREP_END {
        let s = time(i) / prep;
        m.z -= CROUCH * smooth(s);
        m.vz = -CROUCH * smooth_derivative(s) / prep;
        m.front_z = FRONT_LIFT * smooth(s);
    } else if i < LAUNCH_END {
        let t = time(i - PREP_END);
        m.phase = JumpPhase::Launch;
        m.x = vx * t * t / (2.0 * launch);
        m.z = HEIGHT - CROUCH + vz * t * t / (2.0 * launch);
        m.vx = vx * t / launch;
        m.vz = vz * t / launch;
        m.front_x = m.x;
        m.front_z = FRONT_LIFT + m.z - (HEIGHT - CROUCH);
    } else if i < flight_end {
        let t = time(i - LAUNCH_END);
        let s = t / flight;
        m.phase = JumpPhase::Flight;
        m.x = launch_x + vx * t;
        m.z = launch_z + vz * t - 0.5 * GRAVITY * t * t;
        m.vx = vx;
        m.vz = vz - GRAVITY * t;
        // Hermite approach to a stationary front contact; derivative at
        // launch matches body velocity, derivative at touchdown is zero.
        m.front_x = (1.0 - smooth(s)) * launch_x
            + s * (1.0 - s).powi(2) * flight * vx
            + smooth(s) * distance;
        m.front_z = (1.0 - s).powi(2) * (front_z + (2.0 * front_z + vz * flight) * s);
        let u = t / (flight + land);
        m.rear_x = distance * smooth(u);
        m.rear_z = 16.0 * REAR_LIFT * u.powi(2) * (1.0 - u).powi(2);
    } else if i < land_end {
        let t = time(i - flight_end);
        m.phase = JumpPhase::Land;
        m.x = land_x + vx * t - vx * t * t / (2.0 * land);
        m.z = launch_z - vz * t + vz * t * t / (2.0 * land);
        m.vx = vx * (1.0 - t / land);
        m.vz = -vz * (1.0 - t / land);
        m.front_x = distance;
        let u = (flight + t) / (flight + land);
        m.rear_x = distance * smooth(u);
        m.rear_z = 16.0 * REAR_LIFT * u.powi(2) * (1.0 - u).powi(2);
    } else {
        let s = time(i - land_end) / recover;
        m.phase = JumpPhase::Recover;
        m.x = distance;
        m.z = HEIGHT - CROUCH + CROUCH * smooth(s);
        m.vz = CROUCH * smooth_derivative(s) / recover;
        m.front_x = distance;
        m.rear_x = distance;
    }
    m
}

fn is_front(name: &str) -> bool {
    matches!(name, "L1" | "L2" | "R1" | "R2")
}
fn geometry(leg: &Leg3D) -> Result<LegGeometry, String> {
    leg.geometry
        .map_err(|e| format!("jump IK {}: {e:?}", leg.name))
}

fn validate_pose(
    pose: &mut Frame3D,
    limits: LegConstraints,
    min_gap: f64,
) -> Result<(f64, f64), String> {
    let mut reach = f64::INFINITY;
    let mut gap = f64::INFINITY;
    for (i, leg) in pose.legs.iter().enumerate() {
        let g = geometry(leg)?;
        if !leg.anatomy.validate()
            || !leg.target.is_finite()
            || !g.reach_margin.is_finite()
            || g.reach_margin < limits.min_reach
            || g.joints[7].dist(leg.target) > EPS
            || g.joints.iter().any(|p| !p.is_finite() || p.z < -EPS)
            || g.joints
                .windows(2)
                .zip(leg.anatomy.lengths)
                .any(|(p, l)| (p[0].dist(p[1]) - l).abs() > EPS * l.max(1.0))
            || limits
                .bounds
                .violations(joint_angles(&g).ok_or("jump joint angle")?)
                .iter()
                .any(|v| *v)
            || (leg.stance && leg.target.z.abs() > EPS)
        {
            return Err(format!("jump pose {} substep {}", leg.name, pose.tick));
        }
        reach = reach.min(g.reach_margin);
        for other in &pose.legs[i + 1..] {
            let h = geometry(other)?;
            for (a, seg) in g.joints.windows(2).enumerate() {
                for (b, next) in h.joints.windows(2).enumerate() {
                    let value = segment_distance(seg[0], seg[1], next[0], next[1])
                        - leg.anatomy.radii[a]
                        - other.anatomy.radii[b];
                    if !value.is_finite() || value < min_gap {
                        return Err(format!(
                            "jump gap {}:{a} {}:{b} substep {}: {value}",
                            leg.name, other.name, pose.tick
                        ));
                    }
                    gap = gap.min(value);
                }
            }
        }
    }
    pose.min_reach_margin = Some(reach);
    pose.min_capsule_clearance = Some(gap);
    let body = check_body_clearance(pose)?;
    Ok((body.min_leg_gap, body.min_floor_gap))
}

/// Preflight every 960 Hz sample before returning a plan. Input is a settled,
/// nominal-height compact rig with eight anchors. Caller must separately
/// verify stopped motor, world/support and landing area before real use.
/// No contact target is clamped and no partial plan is returned on failure.
pub fn plan_jump(
    start: &Frame3D,
    distance: f64,
    limits: LegConstraints,
    min_gap: f64,
    max_foot_speed: f64,
) -> Result<JumpPlan, String> {
    if !(20.0..=100.0).contains(&distance) {
        return Err("J1 distance must be 20..100 u".into());
    }
    plan_jump_timed(start, distance, 12, limits, min_gap, max_foot_speed)
}

/// Experimental range sweep. Flight time varies, gravity and all mechanical
/// gates remain fixed. A requested range is NOT guaranteed reachable.
/// The original J1 entry point still uses exactly twelve flight ticks.
pub fn plan_jump_timed(
    start: &Frame3D,
    distance: f64,
    flight_ticks: u32,
    limits: LegConstraints,
    min_gap: f64,
    max_foot_speed: f64,
) -> Result<JumpPlan, String> {
    if !distance.is_finite()
        || !(20.0..=820.0).contains(&distance)
        || !(12..=30).contains(&flight_ticks)
        || !limits.valid()
        || !min_gap.is_finite()
        || min_gap < 0.0
        || !max_foot_speed.is_finite()
        || max_foot_speed <= 0.0
        || !start.body.origin.is_finite()
        || !start.body.yaw.is_finite()
        || (start.body.origin.z - HEIGHT).abs() > EPS
        || [
            start.body.pitch,
            start.body.roll,
            start.body.abdomen_pitch,
            start.body.abdomen_yaw,
        ]
        .iter()
        .any(|a| !a.is_finite() || a.abs() > EPS)
        || !start.issues.is_empty()
        || start.legs.len() != 8
        || start
            .legs
            .iter()
            .any(|l| !l.stance || l.target.z.abs() > EPS)
        || ["L1", "L2", "L3", "L4", "R1", "R2", "R3", "R4"]
            .iter()
            .any(|name| {
                start
                    .legs
                    .iter()
                    .filter(|l| l.name.as_str() == *name)
                    .count()
                    != 1
            })
    {
        return Err(
            "jump requires settled nominal compact rig and distance 20..820 u, flight 12..30 ticks"
                .into(),
        );
    }
    let (flight_end, land_end, jump_end) = boundaries(flight_ticks);
    let (sin, cos) = start.body.yaw.sin_cos();
    let forward = Vec3::new(cos, sin, 0.0);
    let mut metrics = JumpMetrics {
        min_reach: f64::INFINITY,
        min_leg_gap: f64::INFINITY,
        min_body_gap: f64::INFINITY,
        min_floor_gap: f64::INFINITY,
        max_foot_speed: 0.0,
        max_segment_rate_deg_s: 0.0,
        min_rear_extension: f64::INFINITY,
        min_front_compression: f64::INFINITY,
    };
    let mut samples: Vec<JumpSample> = Vec::with_capacity(jump_end as usize + 1);
    for i in 0..=jump_end {
        let m = motion(i, distance, flight_ticks);
        let shift = forward * m.x + Vec3::UP * (m.z - HEIGHT);
        let mut pose = start.clone();
        pose.tick = u64::from(i);
        pose.body.origin = start.body.origin + shift;
        pose.max_foot_speed = 0.0;
        pose.max_segment_delta_rad = 0.0;
        if let Some(prev) = samples.last() {
            for (index, leg) in pose.legs.iter_mut().enumerate() {
                let original = &start.legs[index];
                let old = &prev.pose.legs[index];
                let front = is_front(&leg.name);
                let (x, z, stance) = if front {
                    (m.front_x, m.front_z, i >= flight_end)
                } else {
                    (m.rear_x, m.rear_z, !(LAUNCH_END..land_end).contains(&i))
                };
                leg.target = original.target + forward * x + Vec3::UP * z;
                leg.stance = stance;
                let release_boundary = i == LAUNCH_END && !front;
                if !stance && !release_boundary && leg.target.z <= 0.0 {
                    return Err(format!(
                        "jump airborne foot on plane {} substep {i}",
                        leg.name
                    ));
                }
                let hip = geometry(original)?.joints[0] + shift;
                let delta = leg.target - hip;
                let g = solve_leg_bounded(
                    LegRequest {
                        hip,
                        foot: leg.target,
                        outward: Vec3::new(delta.x, delta.y, 0.0),
                        anatomy: leg.anatomy,
                        previous: Some(geometry(old)?),
                        dt: JUMP_DT,
                    },
                    limits,
                )
                .map_err(|e| format!("jump IK {} substep {i}: {e:?}", leg.name))?;
                let moved = old.target.dist(leg.target);
                if old.stance && stance && moved > EPS {
                    return Err(format!("jump anchor moved {} {i}", leg.name));
                }
                pose.max_foot_speed = pose.max_foot_speed.max(moved / JUMP_DT);
                for (a, b) in geometry(old)?.joints.windows(2).zip(g.joints.windows(2)) {
                    let u = (a[1] - a[0]).unit().ok_or("jump previous segment")?;
                    let v = (b[1] - b[0]).unit().ok_or("jump segment")?;
                    pose.max_segment_delta_rad = pose
                        .max_segment_delta_rad
                        .max(u.dot(v).clamp(-1.0, 1.0).acos());
                }
                leg.geometry = Ok(g);
            }
        }
        let count = pose.legs.iter().filter(|l| l.stance).count();
        let expected = if i == 0 || i >= land_end {
            8
        } else if (LAUNCH_END..flight_end).contains(&i) {
            0
        } else {
            4
        };
        if count != expected
            || pose.max_foot_speed > max_foot_speed + EPS
            || pose.max_segment_delta_rad / JUMP_DT > limits.max_segment_rate + EPS
        {
            return Err(format!("jump contact or rate gate substep {i}"));
        }
        let (body_gap, floor_gap) = validate_pose(&mut pose, limits, min_gap)?;
        metrics.min_reach = metrics
            .min_reach
            .min(pose.min_reach_margin.ok_or("jump reach")?);
        metrics.min_leg_gap = metrics
            .min_leg_gap
            .min(pose.min_capsule_clearance.ok_or("jump gap")?);
        metrics.min_body_gap = metrics.min_body_gap.min(body_gap);
        metrics.min_floor_gap = metrics.min_floor_gap.min(floor_gap);
        metrics.max_foot_speed = metrics.max_foot_speed.max(pose.max_foot_speed);
        metrics.max_segment_rate_deg_s = metrics
            .max_segment_rate_deg_s
            .max(pose.max_segment_delta_rad.to_degrees() / JUMP_DT);
        samples.push(JumpSample {
            phase: m.phase,
            velocity: forward * m.vx + Vec3::UP * m.vz,
            pose,
        });
    }
    // Evidence of actual rear extension and front compression while grounded.
    let span = |index: u32, leg: usize| -> Result<f64, String> {
        let l = &samples[index as usize].pose.legs[leg];
        Ok(geometry(l)?.joints[0].dist(l.target))
    };
    for (i, leg) in start.legs.iter().enumerate() {
        if is_front(&leg.name) {
            metrics.min_front_compression = metrics
                .min_front_compression
                .min(span(flight_end, i)? - span(land_end, i)?);
        } else {
            metrics.min_rear_extension = metrics
                .min_rear_extension
                .min(span(LAUNCH_END, i)? - span(PREP_END, i)?);
        }
    }
    if metrics.min_front_compression <= EPS || metrics.min_rear_extension <= EPS {
        return Err("jump requires rear extension and front compression".into());
    }
    Ok(JumpPlan { samples, metrics })
}
