//! J2b: reduced sagittal dynamics. Four parallel, actively supported virtual
//! rear springs drive one generalized compression coordinate. This is not a
//! rigid-body contact/Jacobian solver: mass is normalized to one, attitude is
//! constrained, and the supporting contacts compensate gravity while grounded.
//! Free-flight motion follows only gravity; the front contact applies a
//! bounded dissipative braking reaction. The IK checks every 960 Hz sample.
use super::{
    geometry, is_front, smooth, smooth_derivative, solve_leg_bounded, validate_pose, Frame3D,
    JumpMetrics, JumpPhase, JumpPlan, JumpSample, LegConstraints, LegRequest, EPS, GRAVITY, HEIGHT,
    JUMP_DT, SUBSTEPS_PER_TICK,
};
use crate::vec3::Vec3;

const FLOOR_HEIGHT: f64 = 25.5;
const FRONT_LIFT: f64 = 6.0;
const REAR_TUCK: f64 = 8.0;
const MAX_BRAKE_DROP: f64 = 3.5;
const MAX_BRAKE_S: f64 = 0.10;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringJumpConfig {
    /// Generalized actuator stroke, not an individual joint angle.
    pub compression: f64,
    pub angle_deg: f64,
    /// Sum of the four rear stiffnesses divided by body mass (s^-2).
    pub stiffness_per_mass: f64,
    pub damping_ratio: f64,
    /// Effective no-slip coefficient and normal acceleration cap, not
    /// measured biological properties. All contacts are unilateral.
    pub friction: f64,
    pub max_normal_per_mass: f64,
}

impl Default for SpringJumpConfig {
    fn default() -> Self {
        Self {
            compression: 8.0,
            angle_deg: 24.0,
            stiffness_per_mass: 2400.0,
            damping_ratio: 0.10,
            friction: 2.0,
            max_normal_per_mass: 25_000.0,
        }
    }
}

impl SpringJumpConfig {
    fn valid(self) -> bool {
        (2.0..=24.0).contains(&self.compression)
            && (10.0..=40.0).contains(&self.angle_deg)
            && (600.0..=7200.0).contains(&self.stiffness_per_mass)
            && (0.01..=0.40).contains(&self.damping_ratio)
            && (0.1..=2.0).contains(&self.friction)
            && (GRAVITY..=25_000.0).contains(&self.max_normal_per_mass)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringEvidence {
    pub compression: f64,
    pub prep_end: u32,
    pub release: u32,
    pub front_touch: u32,
    pub rear_touch: u32,
    pub end: u32,
    pub range: f64,
    pub peak_height: f64,
    pub launch_speed: f64,
    /// Energy per unit mass, u^2/s^2. Ground gravity compensation is active.
    pub preload_energy: f64,
    pub remaining_energy: f64,
    pub launch_kinetic: f64,
    pub dissipated_spring_energy: f64,
    pub landing_dissipated_kinetic: f64,
    pub min_rear_preload: f64,
    pub peak_normal_per_mass: f64,
    pub peak_friction_ratio: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicsSample {
    pub substep: u32,
    pub phase: JumpPhase,
    pub x: f64,
    pub z: f64,
    pub vx: f64,
    pub vz: f64,
    /// Total mass-normalized ground reaction, expressed in the sagittal plane.
    pub reaction_x: f64,
    pub reaction_z: f64,
    /// Remaining effective compression and spring reaction divided by four.
    pub compression: f64,
    pub rear_force_per_leg_mass: f64,
    pub front_x: f64,
    pub front_z: f64,
    pub rear_x: f64,
    pub rear_z: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpringJump {
    pub plan: JumpPlan,
    pub dynamics: Vec<DynamicsSample>,
    pub evidence: SpringEvidence,
}

fn time(n: u32) -> f64 {
    f64::from(n) * JUMP_DT
}

/// Exact underdamped oscillator in the generalized compression coordinate.
/// Four identical parallel springs each contribute one quarter of the summed
/// stiffness and damping. The rear support's vertical reaction includes mg.
/// At lift-off the support and spring reaction vanish together.
fn spring(cfg: SpringJumpConfig, t: f64) -> (f64, f64, f64) {
    let k = cfg.stiffness_per_mass;
    let alpha = cfg.damping_ratio * k.sqrt();
    let w = (k - alpha * alpha).sqrt();
    let e = (-alpha * t).exp();
    let (sin, cos) = (w * t).sin_cos();
    let q = cfg.compression * e * (cos + alpha / w * sin);
    let v = cfg.compression * k / w * e * sin;
    (q, v, k * q - 2.0 * alpha * v)
}

fn check_reaction(cfg: SpringJumpConfig, fx: f64, fz: f64) -> Result<f64, String> {
    if !fx.is_finite() || !fz.is_finite() || fz <= 0.0 || fz > cfg.max_normal_per_mass {
        return Err(format!("normal reaction outside cap: {fz}"));
    }
    let ratio = fx.abs() / fz;
    if ratio > cfg.friction {
        return Err(format!("no-slip reaction outside cone: {ratio}"));
    }
    Ok(ratio)
}

/// Computes all body states before any IK. Launch and free flight are driven by
/// the spring state and gravity, never by a prescribed destination or speed.
/// Preparation/recovery are controlled poses; landing is a constant dissipative
/// reaction calculated from impact velocity and available compression stroke.
fn body_path(cfg: SpringJumpConfig) -> Result<(Vec<DynamicsSample>, SpringEvidence), String> {
    if !cfg.valid() {
        return Err("invalid spring jump configuration".into());
    }
    let (sin, cos) = cfg.angle_deg.to_radians().sin_cos();
    let crouch = HEIGHT - cfg.compression * sin;
    if crouch < FLOOR_HEIGHT {
        return Err("preload would penetrate body floor reserve".into());
    }
    let prep_end = (6 + (0.8 * cfg.compression).ceil() as u32) * SUBSTEPS_PER_TICK;
    // Release at the last sampled positive compressive force, never allow
    // tensile ground reaction. The residual spring energy is accounted for.
    let mut launch_steps = 0;
    while launch_steps < 192 {
        let (q, _, f) = spring(cfg, time(launch_steps + 1));
        if q <= 0.0 || f <= 0.0 {
            break;
        }
        launch_steps += 1;
    }
    if launch_steps == 0 || launch_steps == 192 {
        return Err("spring release outside bounded interval".into());
    }
    let release = prep_end + launch_steps;
    let (q, speed, _) = spring(cfg, time(launch_steps));
    let (x0, z0) = (-q * cos, HEIGHT - q * sin);
    let (vx, vz) = (speed * cos, speed * sin);
    // Quantize touchdown to the last 960 Hz sample at/above release height.
    // Contact location and velocity are both computed from this same time.
    let flight_steps = (2.0 * vz / GRAVITY / JUMP_DT).floor() as u32;
    if !(8..=960).contains(&flight_steps) {
        return Err("flight interval outside bounded range".into());
    }
    let flight = time(flight_steps);
    let front_touch = release + flight_steps;
    let xt = x0 + vx * flight;
    let zt = z0 + vz * flight - 0.5 * GRAVITY * flight * flight;
    let vdown = GRAVITY * flight - vz;
    if vdown <= 0.0 || zt <= FLOOR_HEIGHT {
        return Err("invalid descending touchdown".into());
    }
    let drop = MAX_BRAKE_DROP.min(zt - FLOOR_HEIGHT);
    let land_steps = (MAX_BRAKE_S.min(2.0 * drop / vdown) / JUMP_DT).floor() as u32;
    if land_steps < 8 {
        return Err("insufficient front compression stroke for impact".into());
    }
    let land = time(land_steps);
    let ax = vx / land;
    let az = vdown / land;
    let rear_touch = front_touch + land_steps;
    // The smoothstep acceleration peaks at 6 * rise / T^2. Leave
    // at least 20% of gravity as normal reaction throughout recovery.
    // Round UP to a 60 Hz tick; never shorten the original 100 ms.
    let rise = (HEIGHT - (zt - 0.5 * vdown * land)).abs();
    let recovery_s = (6.0 * rise / (0.8 * GRAVITY)).sqrt();
    let recovery = ((recovery_s * 60.0).ceil() as u32).max(6) * SUBSTEPS_PER_TICK;
    let end = (rear_touch + recovery).div_ceil(SUBSTEPS_PER_TICK) * SUBSTEPS_PER_TICK;
    let range = xt + 0.5 * vx * land;
    let z_end = zt - 0.5 * vdown * land;
    if range <= 0.0 || z_end < FLOOR_HEIGHT - EPS {
        return Err("non-forward or floor-penetrating landing".into());
    }
    let preload_energy = 0.5 * cfg.stiffness_per_mass * cfg.compression.powi(2);
    let remaining_energy = 0.5 * cfg.stiffness_per_mass * q * q;
    let launch_kinetic = 0.5 * speed * speed;
    let dissipated = preload_energy - remaining_energy - launch_kinetic;
    if !dissipated.is_finite() || dissipated < -EPS {
        return Err("spring energy budget violated".into());
    }
    let mut evidence = SpringEvidence {
        compression: cfg.compression,
        prep_end,
        release,
        front_touch,
        rear_touch,
        end,
        range,
        peak_height: HEIGHT,
        launch_speed: speed,
        preload_energy,
        remaining_energy,
        launch_kinetic,
        dissipated_spring_energy: dissipated,
        landing_dissipated_kinetic: 0.5 * (vx * vx + vdown * vdown),
        min_rear_preload: f64::INFINITY,
        peak_normal_per_mass: 0.0,
        peak_friction_ratio: 0.0,
    };
    let mut rows = Vec::with_capacity(end as usize + 1);
    for i in 0..=end {
        let mut m = DynamicsSample {
            substep: i,
            phase: JumpPhase::Prepare,
            x: 0.0,
            z: HEIGHT,
            vx: 0.0,
            vz: 0.0,
            reaction_x: 0.0,
            reaction_z: GRAVITY,
            compression: 0.0,
            rear_force_per_leg_mass: 0.0,
            front_x: 0.0,
            front_z: 0.0,
            rear_x: 0.0,
            rear_z: 0.0,
        };
        if i < prep_end {
            let duration = time(prep_end);
            let s = time(i) / duration;
            m.compression = cfg.compression * smooth(s);
            m.x = -m.compression * cos;
            m.z = HEIGHT - m.compression * sin;
            let v = -cfg.compression * smooth_derivative(s) / duration;
            m.vx = v * cos;
            m.vz = v * sin;
            // Controlled preparation, including its acceleration in reaction.
            let a = -cfg.compression * (6.0 - 12.0 * s) / duration.powi(2);
            m.reaction_x = a * cos;
            m.reaction_z = GRAVITY + a * sin;
            m.front_x = m.x;
            m.front_z = FRONT_LIFT * smooth(s);
        } else if i < release {
            let (q, v, f) = spring(cfg, time(i - prep_end));
            m.phase = JumpPhase::Launch;
            m.compression = q;
            m.x = -q * cos;
            m.z = HEIGHT - q * sin;
            m.vx = v * cos;
            m.vz = v * sin;
            m.reaction_x = f * cos;
            m.reaction_z = GRAVITY + f * sin;
            m.rear_force_per_leg_mass = f * 0.25;
            m.front_x = m.x;
            m.front_z = FRONT_LIFT + m.z - crouch;
        } else if i < front_touch {
            let t = time(i - release);
            m.phase = JumpPhase::Flight;
            m.x = x0 + vx * t;
            m.z = z0 + vz * t - 0.5 * GRAVITY * t * t;
            m.vx = vx;
            m.vz = vz - GRAVITY * t;
            m.reaction_z = 0.0;
            // Follow the body while free, then blend into the stationary
            // final front anchors with zero contact velocity.
            let window = 0.12_f64.min(flight);
            let s = smooth(((t - (flight - window)) / window).clamp(0.0, 1.0));
            m.front_x = m.x + (range - m.x) * s;
            m.front_z = (FRONT_LIFT + m.z - crouch) * (1.0 - s);
        } else if i < rear_touch {
            let t = time(i - front_touch);
            m.phase = JumpPhase::Land;
            m.x = xt + vx * t - 0.5 * ax * t * t;
            m.z = zt - vdown * t + 0.5 * az * t * t;
            m.vx = vx - ax * t;
            m.vz = -vdown + az * t;
            m.reaction_x = -ax;
            m.reaction_z = GRAVITY + az;
            m.front_x = range;
        } else {
            let duration = time(recovery);
            let s = (time(i - rear_touch) / duration).min(1.0);
            m.phase = JumpPhase::Recover;
            m.x = range;
            m.z = z_end + (HEIGHT - z_end) * smooth(s);
            m.vz = (HEIGHT - z_end) * smooth_derivative(s) / duration;
            if s < 1.0 {
                m.reaction_z += (HEIGHT - z_end) * (6.0 - 12.0 * s) / duration.powi(2);
            }
            m.front_x = range;
            m.rear_x = range;
        }
        if (release..rear_touch).contains(&i) {
            let elapsed = time(i - release);
            let duration = flight + land;
            let up = 0.08_f64.min(duration * 0.5);
            let down = 0.12_f64.min(duration * 0.5);
            let rise = smooth((elapsed / up).clamp(0.0, 1.0));
            let fall = smooth(((elapsed - (duration - down)) / down).clamp(0.0, 1.0));
            m.rear_x = (1.0 - fall) * rise * m.x + fall * range;
            m.rear_z = (1.0 - fall) * rise * (REAR_TUCK + m.z - crouch);
        }
        if m.phase != JumpPhase::Flight {
            let ratio = check_reaction(cfg, m.reaction_x, m.reaction_z)?;
            evidence.peak_friction_ratio = evidence.peak_friction_ratio.max(ratio);
            evidence.peak_normal_per_mass = evidence.peak_normal_per_mass.max(m.reaction_z);
        }
        evidence.peak_height = evidence.peak_height.max(m.z);
        rows.push(m);
    }
    Ok((rows, evidence))
}

/// Cheap body-only estimate for ranking candidates. Not an IK acceptance.
pub fn estimate_range(cfg: SpringJumpConfig) -> Result<f64, String> {
    body_path(cfg).map(|(_, evidence)| evidence.range)
}

/// Check the existing spring-jump start contract without planning or mutation.
/// A planar stop is not enough: the spatial suspension must also be nominal.
pub fn validate_start(
    start: &Frame3D,
    limits: LegConstraints,
    min_gap: f64,
    max_foot_speed: f64,
) -> Result<(), String> {
    if !limits.valid()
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
        return Err("spring jump requires settled nominal compact rig".into());
    }
    Ok(())
}

/// All 960 Hz IK, contact, clearance, rate and energy checks are performed
/// before returning a trajectory. No rejected trajectory or partial pose is
/// committed. The caller must also perform static-world/landing preflight.
pub fn plan_spring_jump(
    start: &Frame3D,
    cfg: SpringJumpConfig,
    limits: LegConstraints,
    min_gap: f64,
    max_foot_speed: f64,
) -> Result<SpringJump, String> {
    validate_start(start, limits, min_gap, max_foot_speed)?;
    let (rows, mut evidence) = body_path(cfg)?;
    let (sin, cos) = start.body.yaw.sin_cos();
    let forward = Vec3::new(cos, sin, 0.0);
    let mut samples: Vec<JumpSample> = Vec::with_capacity(rows.len());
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
    for m in &rows {
        let i = m.substep;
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
                    (m.front_x, m.front_z, i >= evidence.front_touch)
                } else {
                    (
                        m.rear_x,
                        m.rear_z,
                        !(evidence.release..evidence.rear_touch).contains(&i),
                    )
                };
                leg.target = original.target + forward * x + Vec3::UP * z;
                leg.stance = stance;
                let release_boundary = i == evidence.release && !front;
                if !stance && !release_boundary && leg.target.z <= 0.0 {
                    return Err(format!(
                        "spring airborne foot on plane {} substep {i}",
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
                .map_err(|e| format!("spring IK {} substep {i}: {e:?}", leg.name))?;
                let moved = old.target.dist(leg.target);
                if old.stance && stance && moved > EPS {
                    return Err(format!("spring anchor moved {} substep {i}", leg.name));
                }
                pose.max_foot_speed = pose.max_foot_speed.max(moved / JUMP_DT);
                for (a, b) in geometry(old)?.joints.windows(2).zip(g.joints.windows(2)) {
                    let u = (a[1] - a[0]).unit().ok_or("spring previous segment")?;
                    let v = (b[1] - b[0]).unit().ok_or("spring segment")?;
                    pose.max_segment_delta_rad = pose
                        .max_segment_delta_rad
                        .max(u.dot(v).clamp(-1.0, 1.0).acos());
                }
                leg.geometry = Ok(g);
            }
        }
        let count = pose.legs.iter().filter(|l| l.stance).count();
        let expected = if i == 0 || i >= evidence.rear_touch {
            8
        } else if (evidence.release..evidence.front_touch).contains(&i) {
            0
        } else {
            4
        };
        if count != expected {
            return Err(format!("spring contact count substep {i}"));
        }
        if pose.max_foot_speed > max_foot_speed + EPS {
            return Err(format!(
                "spring foot speed {} substep {i}",
                pose.max_foot_speed
            ));
        }
        if pose.max_segment_delta_rad / JUMP_DT > limits.max_segment_rate + EPS {
            return Err(format!("spring segment rate substep {i}"));
        }
        let (body_gap, floor_gap) = validate_pose(&mut pose, limits, min_gap)?;
        metrics.min_reach = metrics
            .min_reach
            .min(pose.min_reach_margin.ok_or("spring reach")?);
        metrics.min_leg_gap = metrics
            .min_leg_gap
            .min(pose.min_capsule_clearance.ok_or("spring gap")?);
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
    let span = |step: u32, index: usize| -> Result<f64, String> {
        let l = &samples[step as usize].pose.legs[index];
        Ok(geometry(l)?.joints[0].dist(l.target))
    };
    for (i, leg) in start.legs.iter().enumerate() {
        if is_front(&leg.name) {
            metrics.min_front_compression = metrics
                .min_front_compression
                .min(span(evidence.front_touch, i)? - span(evidence.rear_touch, i)?);
        } else {
            evidence.min_rear_preload = evidence
                .min_rear_preload
                .min(span(0, i)? - span(evidence.prep_end, i)?);
            metrics.min_rear_extension = metrics
                .min_rear_extension
                .min(span(evidence.release, i)? - span(evidence.prep_end, i)?);
        }
    }
    if evidence.min_rear_preload <= EPS
        || metrics.min_rear_extension <= EPS
        || metrics.min_front_compression <= EPS
    {
        return Err("spring requires actual rear flexion, extension and front compression".into());
    }
    Ok(SpringJump {
        plan: JumpPlan { samples, metrics },
        dynamics: rows,
        evidence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_springs_create_more_energy_and_range_when_preloaded() {
        let small = SpringJumpConfig {
            compression: 4.0,
            ..SpringJumpConfig::default()
        };
        let (_, a) = body_path(small).expect("small preload must produce a valid body path");
        let (rows, b) =
            body_path(SpringJumpConfig::default()).expect("default preload must recover safely");
        assert!(b.prep_end > a.prep_end);
        assert_eq!(b.preload_energy, 4.0 * a.preload_energy);
        assert!(b.range > a.range && b.launch_speed > a.launch_speed);
        assert!(b.dissipated_spring_energy > 0.0);
        assert!(b.peak_friction_ratio <= 2.0);
        assert_eq!(rows.last().expect("body path has a final sample").vx, 0.0);
        assert_eq!(rows.last().expect("body path has a final sample").vz, 0.0);
        assert!(b.end.is_multiple_of(SUBSTEPS_PER_TICK));
        assert!(b.end - b.rear_touch > 6 * SUBSTEPS_PER_TICK);
        assert!(rows
            .iter()
            .filter(|r| r.phase == JumpPhase::Recover)
            .all(|r| {
                r.reaction_z >= 0.2 * GRAVITY - EPS
                    && r.reaction_z <= SpringJumpConfig::default().max_normal_per_mass
                    && r.reaction_x == 0.0
            }));
    }

    #[test]
    fn free_flight_has_zero_reaction_and_constant_gravity() {
        let (rows, e) = body_path(SpringJumpConfig::default())
            .expect("default preload must produce ballistic flight");
        for pair in rows[e.release as usize..e.front_touch as usize].windows(2) {
            assert_eq!(pair[0].reaction_x, 0.0);
            assert_eq!(pair[0].reaction_z, 0.0);
            assert_eq!(pair[0].vx, pair[1].vx);
            assert!((pair[1].vz - pair[0].vz + GRAVITY * JUMP_DT).abs() < 1e-8);
        }
    }

    #[test]
    fn insufficient_friction_and_floor_reserve_reject() {
        let slippery = SpringJumpConfig {
            friction: 0.1,
            ..SpringJumpConfig::default()
        };
        assert!(body_path(slippery).is_err());
        let deep = SpringJumpConfig {
            compression: 24.0,
            angle_deg: 30.0,
            ..SpringJumpConfig::default()
        };
        assert!(body_path(deep).is_err());
    }
}
