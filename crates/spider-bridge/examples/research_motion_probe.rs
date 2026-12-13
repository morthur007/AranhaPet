//! H2.4: offline sampled dynamic screening. Never admits a production motor.
//! H3.1 body pose and H3.2 stride calibration, audited in real and predicted frames.
#[path = "ground_envelope/a02_metrics.rs"]
mod a02_metrics;
#[path = "ground_envelope/a2b_stop.rs"]
mod a2b_stop;
mod ground_envelope;
mod walk_windows;

use spider_bridge::{
    capability_units::{MotionMeasurement, MotionMeter, MotionUnits},
    compact::constraints,
    functional_profile::{FunctionalProfile, TargetPace},
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{
        capsule_ellipsoid_gap, joint_angles, segment_distance, solve_leg, solve_leg_bounded,
        BodyPose3D, Frame3D, Leg3D, LegRequest,
    },
    geometry::{convex_hull, point_in_convex_polygon, point_segment_distance},
    vec3::Vec3,
    Body, BodyContour, BodyLimits, FrameReport, Simulation, Vec2,
};
use spider_world::{
    continuous::{ContinuousWorld, ScreenEnvelope},
    motor::{MotorController, MotorIntent, MotorPhase},
    Rect,
};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
// Research example only. Normal builds remain exactly 60 Hz.
const CLOCK_HZ: u32 = if option_env!("ARANHAPET_A5_CLOCK_240").is_some() {
    240
} else if option_env!("ARANHAPET_A5_CLOCK_120").is_some() {
    120
} else {
    60
};
const DT: f64 = 1.0 / CLOCK_HZ as f64;
const EPS: f64 = 1e-7;
const MAX_STOP_TICKS: usize = 240 * (CLOCK_HZ as usize / 60);
// Preserve the original five-second recovery window at every research clock.
const RECOVERY_TICKS: u64 = 300 * (CLOCK_HZ as u64 / 60);
const SPECIES: [&str; 3] = [
    "phidippus_regius",
    "trochosa_ruricola",
    "latrodectus_occidentalis",
];

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    intent: MotorIntent,
    ticks: u64,
}

/// A fixed, auditable scheduler calibration; no anatomy or safety changes.
#[derive(Clone, Copy)]
struct GaitTrial {
    id: &'static str,
    threshold_a: f64,
    threshold_b: f64,
    first_b: bool,
    swing_max: Option<f64>,
    forecast: bool,
}

const BASELINE: GaitTrial = GaitTrial {
    id: "baseline-18",
    threshold_a: 18.0,
    threshold_b: 18.0,
    first_b: false,
    swing_max: None,
    forecast: false,
};

// Deliberately small, predefined matrix. Group B contains L4. Earlier
// trigger and first-group order are independent from swing duration.
const TRIALS: [GaitTrial; 9] = [
    BASELINE,
    GaitTrial {
        id: "global-15",
        threshold_a: 15.0,
        threshold_b: 15.0,
        forecast: true,
        ..BASELINE
    },
    GaitTrial {
        id: "global-12",
        threshold_a: 12.0,
        threshold_b: 12.0,
        forecast: true,
        ..BASELINE
    },
    GaitTrial {
        id: "b-first-15",
        threshold_a: 18.0,
        threshold_b: 15.0,
        first_b: true,
        forecast: true,
        ..BASELINE
    },
    GaitTrial {
        id: "b-first-12",
        threshold_a: 18.0,
        threshold_b: 12.0,
        first_b: true,
        forecast: true,
        ..BASELINE
    },
    GaitTrial {
        id: "a15-b12",
        threshold_a: 15.0,
        threshold_b: 12.0,
        first_b: true,
        forecast: true,
        ..BASELINE
    },
    GaitTrial {
        id: "global-15-swing20",
        threshold_a: 15.0,
        threshold_b: 15.0,
        swing_max: Some(0.20),
        forecast: true,
        ..BASELINE
    },
    GaitTrial {
        id: "global-12-swing20",
        threshold_a: 12.0,
        threshold_b: 12.0,
        swing_max: Some(0.20),
        forecast: true,
        ..BASELINE
    },
    GaitTrial {
        id: "a12-b12-swing18",
        threshold_a: 12.0,
        threshold_b: 12.0,
        first_b: true,
        swing_max: Some(0.18),
        forecast: true,
    },
];

/// H3.2a opt-in; the H3.1 control retains the exact original scheduler.
#[derive(Clone, Copy)]
struct StrideTrial {
    id: &'static str,
    lookahead: Option<f64>,
    extra_threshold: f64,
    curve_ratio: f64,
    swing_max: Option<f64>,
    phase_ticks: u32,
}

const STRIDE_CONTROL: StrideTrial = StrideTrial {
    id: "control-h31",
    lookahead: None,
    extra_threshold: 0.0,
    curve_ratio: 0.0,
    swing_max: None,
    phase_ticks: 0,
};

#[derive(Clone, Copy)]
struct Probe<'a> {
    rig: &'a ResearchRig,
    limits: AuditLimits,
    world: ContinuousWorld,
    template: &'a CanonicalSpecies,
    accel: f64,
    decel: Option<f64>,
    yaw: f64,
    trial: GaitTrial,
    body_motion: f64,
    stride: StrideTrial,
    window_policy: walk_windows::Policy,
    cadence: Option<CadencePolicy>,
    a5: Option<A5Tuning>,
    a5_speed: Option<A5SpeedProfile>,
}

/// Explicit research-only timing/rate hypothesis. Never set by production
/// or the historical A5 runner. Geometry and angle bounds stay unchanged.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct A5SpeedProfile {
    rate_factor: f64,
    swing_min_s: f64,
    max_foot_speed_u_s: f64,
    max_segment_rate_deg_s: f64,
}

/// Offline-only, bilateral parameterization. Distances are in BL except
/// the requested stroke cap; neither anatomy nor audit limits are changed.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct A5Tuning {
    stroke_cap_u: f64,
    cycle_scale: f64,
    duty_factor: f64,
    home_x_bl: [f64; 4],
    home_out_bl: [f64; 4],
    curve_ratio: [f64; 4],
    height_scale: [f64; 4],
    lift_offsets: [f64; 4],
    duration_scale: [f64; 4],
}

#[derive(Clone, Copy)]
struct CadencePolicy {
    swing_k: f64,
    phase_start: bool,
    // Optional planning-only reserve. The hard spatial audit is unchanged.
    planning_reach: Option<f64>,
}

#[derive(Clone)]
struct Sample {
    frame: Frame3D,
    errors: Vec<String>,
    support_gap: Option<f64>,
    body_gap: Option<f64>,
    closest: Option<(String, usize, String, usize, f64)>,
    // On a failed bounded IK only, retain an unconstrained candidate for
    // display. Never put it into a valid frame or commit it.
    diagnostic: Vec<Leg3D>,
}

fn minimum(slot: &mut Option<f64>, value: f64) {
    *slot = Some(slot.map_or(value, |old| old.min(value)));
}

fn divide(p: Vec3, r: Vec3) -> Vec3 {
    Vec3::new(p.x / r.x, p.y / r.y, p.z / r.z)
}

// H3.1 engineering hypotheses, not species measurements. A first-order
// response to actual swing lift; no clock-driven decorative oscillation.
// All state needed for preview is in the previous validated body pose.
fn relax(old: f64, target: f64) -> f64 {
    let next = old + (target - old) * (1.0 - (-DT / 0.08).exp());
    if (next - target).abs() < 1e-8 {
        target
    } else {
        next
    }
}

fn inverse_body(body: BodyPose3D, point: Vec3) -> Vec3 {
    (point - body.origin)
        .rotate(0.0, 0.0, -body.yaw)
        .rotate(0.0, -body.pitch, 0.0)
        .rotate(-body.roll, 0.0, 0.0)
}

fn body_floor(body: BodyPose3D, center: Vec3, radii: Vec3) -> f64 {
    let up = inverse_body(body, body.origin + Vec3::UP);
    let extent = Vec3::new(up.x * radii.x, up.y * radii.y, up.z * radii.z).len();
    body.transform(center).z - extent
}

impl Probe<'_> {
    fn distance_phase(&self, cycle_u: f64) -> Option<spider_core::walk_phase::WalkPhaseConfig> {
        if let Some(tune) = self.a5 {
            return Some(spider_core::walk_phase::WalkPhaseConfig {
                cycle_u: cycle_u * tune.cycle_scale,
                duty_factor: tune.duty_factor,
                lift_offsets: std::array::from_fn(|i| tune.lift_offsets[self.rig.legs[i].pair]),
            });
        }
        (std::env::var_os("ARANHAPET_H4_A4").is_some() && a2b_stop::enabled(self)).then(|| {
            // Initial A4 hypotheses rounded from the fast A3b replay. Use
            // the window width as the initial cycle target; measure the
            // resulting touchdown cycle independently.
            let duty_factor = if self.rig.scientific_name.starts_with("Latrodectus ") {
                0.70
            } else {
                0.60
            };
            spider_core::walk_phase::WalkPhaseConfig {
                cycle_u,
                duty_factor,
                lift_offsets: [0.0; 8],
            }
        })
    }

    fn walk_plan(
        &self,
        sim: &Simulation,
        intent: MotorIntent,
    ) -> Result<Option<walk_windows::Plan>> {
        let MotorIntent::Walk { v, omega } = intent else {
            return Ok(None);
        };
        if v <= EPS
            || omega.abs() > EPS
            || !(self.stride.id.starts_with("wide-")
                || matches!(self.stride.id, "wave-control" | "inward-wave"))
        {
            return Ok(None);
        }
        let mut plan = walk_windows::plan(
            self.rig,
            sim,
            v,
            self.body_motion,
            self.stride.phase_ticks,
            self.a5.map_or(self.stride.curve_ratio, |tune| {
                tune.curve_ratio.iter().map(|x| x.abs()).fold(0.0, f64::max)
            }),
            walk_windows::PlanningLimits {
                min_reach: self
                    .cadence
                    .and_then(|c| c.planning_reach)
                    .map_or(self.limits.min_reach, |reserve| {
                        reserve.max(self.limits.min_reach)
                    }),
                policy: self.window_policy,
            },
        )?;
        if self.cadence.is_some_and(|c| c.phase_start) {
            plan.phase_start(sim, v, self.window_policy.steady_touchdown)?;
        }
        Ok(Some(plan))
    }

    fn pose(&self, planar: &FrameReport, previous: Option<&Frame3D>) -> BodyPose3D {
        let mut body = BodyPose3D {
            origin: Vec3::from_xy(planar.body.pos, self.rig.height),
            yaw: planar.body.heading,
            pitch: 0.0,
            roll: 0.0,
            abdomen_pitch: 0.0,
            abdomen_yaw: 0.0,
        };
        if self.body_motion <= 0.0 {
            return body;
        }
        let lift = planar
            .legs
            .iter()
            .filter(|leg| !leg.stance)
            .map(|leg| leg.swing_height)
            .sum::<f64>();
        let h_max = self.template.loaded().gait.gait.h_max;
        let activity = (lift / (4.0 * h_max)).clamp(0.0, 1.0);
        let group_sign = match planar.active_group.as_deref() {
            Some("A") => 1.0,
            Some("B") => -1.0,
            _ => 0.0,
        };
        let gain = self.body_motion * activity;
        let target_z = self.rig.height + gain * self.rig.body_length_u * 0.01;
        let target_roll = gain * group_sign * 2.0_f64.to_radians();
        // Pitch and roll hypotheses are deliberately bounded. Roll reverses
        // with alternating support groups; pitch follows transfer activity.
        let target_pitch = gain * 1.5_f64.to_radians();
        if let Some(prior) = previous {
            body.origin.z = relax(prior.body.origin.z, target_z);
            body.roll = relax(prior.body.roll, target_roll);
            body.pitch = relax(prior.body.pitch, target_pitch);
        }
        body
    }

    fn pose_settled(&self, body: BodyPose3D) -> bool {
        (body.origin.z - self.rig.height).abs() <= 1e-8
            && body.pitch.abs() <= 1e-8
            && body.roll.abs() <= 1e-8
    }

    fn simulation(&self) -> Result<(Simulation, MotorController)> {
        let mut config = self.template.loaded().gait.clone();
        if let Some(profile) = self.a5_speed {
            config.gait.swing_dur_min = profile.swing_min_s;
            config.gait.max_foot_speed = profile.max_foot_speed_u_s;
        }
        config.legs = self.rig.legs.iter().map(|l| l.planar.clone()).collect();
        if let Some(tune) = self.a5 {
            for (leg, rig_leg) in config.legs.iter_mut().zip(&self.rig.legs) {
                let pair = rig_leg.pair;
                let sign = rig_leg.home.y.signum();
                leg.home_local = leg.home_local
                    + Vec2::new(tune.home_x_bl[pair], sign * tune.home_out_bl[pair])
                        * self.rig.body_length_u;
            }
        }
        // Research-only configuration. The two-link proxy still schedules
        // anchors, but its crossing/clearance tests must not decide anatomy.
        // Keep the original neighbor pairs in the immutable template for
        // record_planar; all legacy constructors retain their original pairs.
        config.neighbor_pairs.clear();
        if self.trial.id != BASELINE.id {
            for leg in &mut config.legs {
                leg.step_threshold = match leg.group.as_str() {
                    "A" => self.trial.threshold_a,
                    "B" => self.trial.threshold_b,
                    _ => return Err("unexpected calibration gait group".into()),
                };
            }
        }
        if let Some(lookahead) = self.stride.lookahead {
            config.gait.foot_lookahead = lookahead;
        }
        for leg in &mut config.legs {
            leg.step_threshold += self.stride.extra_threshold;
        }
        if self.trial.first_b {
            config.gait.groups.sort_by_key(|g| g.name != "B");
        }
        if let Some(max) = self.stride.swing_max.or(self.trial.swing_max) {
            config.gait.swing_dur_max = max;
        }
        config.body_contour = BodyContour {
            half_length: self.rig.prosoma.radii.x,
            half_width: self.rig.prosoma.radii.y,
        };
        // All unlisted scheduler parameters remain unchanged at reference L.
        // Body acceleration and turn cap come from the H2.3 hypotheses.
        let nav = &self.template.loaded().nav;
        let mut sim = Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: self.accel,
                max_decel: self.decel,
                max_omega: nav.max_omega,
            },
            config,
            DT,
        )?;
        if let Some(cadence) = self.cadence {
            sim.gait.k = cadence.swing_k;
            // Normal Stop retains contacts. Recenter only when a later
            // action (for example precise yaw preparation) requests it.
            sim.enable_sequential_recenter();
            sim.enable_rest_hold();
            if std::env::var_os("ARANHAPET_H4_A02").is_some() {
                let models = self
                    .rig
                    .legs
                    .iter()
                    .map(|leg| {
                        let angle = (3.5 * self.body_motion).to_radians();
                        let root_motion = 2.0 * leg.root.len() * (angle * 0.5).sin();
                        let bob = self.body_motion * self.rig.body_length_u * 0.01;
                        spider_core::brake_reach::ReachModel::new(
                            leg.root,
                            self.rig.height,
                            leg.anatomy,
                            root_motion,
                            bob,
                        )
                        .map(|model| (leg.name.clone(), model))
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                sim.enable_brake_reach(models, self.rig.com, self.limits.min_reach)?;
            }
        }
        for (leg, rig_leg) in sim.legs.iter_mut().zip(&self.rig.legs) {
            if let Some(tune) = self.a5 {
                let pair = rig_leg.pair;
                leg.configure_swing_curve(tune.curve_ratio[pair])?;
                leg.configure_walk_swing_scales(
                    tune.height_scale[pair],
                    tune.duration_scale[pair],
                )?;
            } else {
                leg.configure_swing_curve(self.stride.curve_ratio)?;
            }
            // One leg of each pair per group; forward wave 4-3-1-2.
            let rank = match leg.config.name.as_bytes().last() {
                Some(b'4') => 0,
                Some(b'3') => 1,
                Some(b'1') => 2,
                Some(b'2') => 3,
                _ => return Err("unknown anatomical leg pair".into()),
            };
            leg.configure_swing_delay(rank * self.stride.phase_ticks)?;
        }
        let mut motor_config = nav.motor.clone().ok_or("missing motor config")?;
        motor_config.max_stationary_omega = self.yaw.min(motor_config.max_stationary_omega);
        let motor = MotorController::new(motor_config, &sim)?;
        Ok((sim, motor))
    }

    fn sample(&self, planar: &FrameReport, previous: Option<&Frame3D>) -> Result<Sample> {
        let _timer = a02_metrics::sample();
        let rig = self.rig;
        let body = self.pose(planar, previous);
        let mut out = Sample {
            frame: Frame3D {
                tick: planar.tick,
                body,
                legs: Vec::with_capacity(8),
                issues: Vec::new(),
                min_reach_margin: None,
                min_capsule_clearance: None,
                max_foot_speed: 0.0,
                max_segment_delta_rad: 0.0,
            },
            errors: Vec::new(),
            support_gap: None,
            body_gap: None,
            closest: None,
            diagnostic: Vec::with_capacity(8),
        };
        // With no experimental neighbor pairs, remaining scheduler errors
        // are NOT collision proxies: contact, reach, support, speed, clocks.
        if !planar.violations.is_empty() {
            out.errors
                .push(format!("scheduler: {:?}", planar.violations));
        }
        if previous.is_some_and(|p| p.tick.checked_add(1) != Some(planar.tick)) {
            out.errors.push("clock mismatch".into());
        }
        if !planar.body.pos.is_finite()
            || !planar.body.heading.is_finite()
            || !planar.body.vel.is_finite()
            || !planar.body.omega.is_finite()
            || !self.world.contains_center(planar.body.pos)
        {
            out.errors
                .push("planar-domain: invalid body or center outside safe zone".into());
        }
        if planar.legs.len() != rig.legs.len()
            || rig
                .legs
                .iter()
                .any(|l| planar.legs.iter().filter(|p| p.name == l.name).count() != 1)
        {
            return Err("unexpected leg count or identity".into());
        }
        for p in &planar.legs {
            if !self.world.contains_foot(planar.body.pos, p.foot_world)
                || !p.swing_height.is_finite()
                || p.swing_height < 0.0
            {
                out.errors.push(format!(
                    "planar-domain: {} invalid foot/height/reach",
                    p.name
                ));
            }
        }
        let limits = constraints(self.limits);
        for leg in &rig.legs {
            let p = planar
                .legs
                .iter()
                .find(|p| p.name == leg.name)
                .ok_or("missing planar leg")?;
            let old = previous.and_then(|f| f.legs.iter().find(|p| p.name == leg.name));
            let hip = body.transform(leg.root);
            let foot = Vec3::from_xy(p.foot_world, if p.stance { 0.0 } else { p.swing_height });
            let outward = Vec3::from_xy(foot.xy() - hip.xy(), 0.0);
            let request = LegRequest {
                hip,
                foot,
                outward,
                anatomy: leg.anatomy,
                previous: old.and_then(|p| p.geometry.as_ref().ok().copied()),
                dt: DT,
            };
            let geometry = solve_leg_bounded(request, limits);
            let display = match geometry {
                Ok(g) => Ok(g),
                Err(e) => {
                    out.errors
                        .push(format!("ik-failure: {} bounded IK: {e:?}", leg.name));
                    let raw = solve_leg(hip, foot, outward, Vec3::UP, leg.anatomy);
                    match &raw {
                        Ok(g) => {
                            let angles = joint_angles(g).map(|a| a.map(f64::to_degrees));
                            let rate = request.previous.map(|prev| {
                                prev.joints
                                    .windows(2)
                                    .zip(g.joints.windows(2))
                                    .filter_map(|(a, b)| {
                                        let u = (a[1] - a[0]).unit()?;
                                        let v = (b[1] - b[0]).unit()?;
                                        Some(u.cross(v).len().atan2(u.dot(v)).to_degrees() / DT)
                                    })
                                    .fold(0.0_f64, f64::max)
                            });
                            let floor = g.joints.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
                            out.errors.push(format!("{} unbounded diagnostic: reach={:.6} min_z={floor:.6} joint_deg={angles:?} rate_deg_s={rate:?}", leg.name, g.reach_margin));
                        }
                        Err(raw_error) => out
                            .errors
                            .push(format!("{} analytic IK: {raw_error:?}", leg.name)),
                    }
                    raw
                }
            };
            if let Some(old) = old {
                let speed = foot.dist(old.target) / DT;
                out.frame.max_foot_speed = out.frame.max_foot_speed.max(speed);
                if old.stance && p.stance && foot.dist(old.target) > 1e-9 {
                    out.errors
                        .push(format!("3d-contact: {} stance anchor moved", leg.name));
                }
                if let (Ok(a), Ok(b)) = (&old.geometry, &geometry) {
                    for (u, v) in a.joints.windows(2).zip(b.joints.windows(2)) {
                        let u = (u[1] - u[0]).unit().ok_or("degenerate old segment")?;
                        let v = (v[1] - v[0]).unit().ok_or("degenerate new segment")?;
                        let delta = u.cross(v).len().atan2(u.dot(v));
                        out.frame.max_segment_delta_rad =
                            out.frame.max_segment_delta_rad.max(delta);
                    }
                }
            }
            let entry = Leg3D {
                name: leg.name.clone(),
                target: foot,
                stance: p.stance,
                anatomy: leg.anatomy,
                geometry,
            };
            let mut shown = entry.clone();
            shown.geometry = display;
            out.frame.legs.push(entry);
            out.diagnostic.push(shown);
        }
        // Body and inter-leg tests use actual measured geometry, not the
        // planar proxies. The intentional first-coxa exception matches H2.1b.
        for (i, leg) in out.frame.legs.iter().enumerate() {
            let Ok(g) = &leg.geometry else {
                continue;
            };
            minimum(&mut out.frame.min_reach_margin, g.reach_margin);
            if g.joints[7].dist(leg.target) > EPS
                || g.joints.iter().any(|p| !p.is_finite() || p.z < -EPS)
            {
                out.errors
                    .push(format!("3d-contact: {} contact/floor", leg.name));
            }
            if joint_angles(g).is_none_or(|a| limits.bounds.violations(a).iter().any(|v| *v)) {
                out.errors
                    .push(format!("3d-joint: {} joint bounds", leg.name));
            }
            for (k, pair) in g.joints.windows(2).enumerate() {
                let a = inverse_body(body, pair[0]);
                let b = inverse_body(body, pair[1]);
                let r = leg.anatomy.radii[k];
                let pr = rig.prosoma.radii;
                let start = divide(a, pr);
                let end = divide(b, pr);
                if k == 0 && (start.len() > 1.0 + EPS || start.dot(end - start) <= 0.0) {
                    out.errors
                        .push(format!("3d-leg-body: {} invalid coxa", leg.name));
                }
                let pg = capsule_ellipsoid_gap(if k == 0 { b } else { a }, b, r, pr);
                let ag = capsule_ellipsoid_gap(
                    a - rig.abdomen.center,
                    b - rig.abdomen.center,
                    r,
                    rig.abdomen.radii,
                );
                match (pg, ag) {
                    (Some(pg), Some(ag)) => {
                        let gap = pg.min(ag);
                        minimum(&mut out.body_gap, gap);
                        if gap <= EPS {
                            out.errors
                                .push(format!("3d-leg-body: {}:{k} body gap {gap:.9}", leg.name));
                        }
                    }
                    _ => out.errors.push(format!(
                        "3d-leg-body: {}:{k} indeterminate body gap",
                        leg.name
                    )),
                }
                if !self.world.contains_capsule(pair[0].xy(), pair[1].xy(), r) {
                    out.errors.push(format!(
                        "planar-domain: {}:{k} capsule outside world",
                        leg.name
                    ));
                }
                for other in &out.frame.legs[i + 1..] {
                    let Ok(og) = &other.geometry else {
                        continue;
                    };
                    for (j, q) in og.joints.windows(2).enumerate() {
                        let gap = segment_distance(pair[0], pair[1], q[0], q[1])
                            - r
                            - other.anatomy.radii[j];
                        if gap.is_finite() && out.closest.as_ref().is_none_or(|p| gap < p.4) {
                            out.closest = Some((leg.name.clone(), k, other.name.clone(), j, gap));
                        }
                        minimum(&mut out.frame.min_capsule_clearance, gap);
                        if !gap.is_finite() || gap < self.limits.min_gap {
                            out.errors.push(format!(
                                "3d-leg-leg: {}:{k}/{}:{j} capsule gap {gap:.9}",
                                leg.name, other.name
                            ));
                        }
                    }
                }
            }
        }
        let contacts = out
            .frame
            .legs
            .iter()
            .filter(|p| p.stance)
            .map(|p| p.target.xy())
            .collect::<Vec<_>>();
        let com = body.transform(Vec3::from_xy(rig.com, 0.0)).xy();
        let hull = convex_hull(&contacts);
        if contacts.len() < 4 || !point_in_convex_polygon(com, &hull, EPS) {
            out.errors
                .push("3d-support: COM outside support polygon or insufficient contacts".into());
        } else {
            let gap = hull
                .iter()
                .enumerate()
                .map(|(i, p)| point_segment_distance(com, *p, hull[(i + 1) % hull.len()]))
                .fold(f64::INFINITY, f64::min);
            out.support_gap = Some(gap);
            if gap <= EPS || !gap.is_finite() {
                out.errors
                    .push("3d-support: degenerate support margin".into());
            }
        }
        if !self.world.contains_center(planar.body.pos)
            || !self.world.contains_disk(body.origin.xy(), rig.body_extent)
        {
            out.errors.push("planar-domain: body outside world".into());
        }
        for ellipsoid in [rig.prosoma, rig.abdomen] {
            let floor = body_floor(body, ellipsoid.center, ellipsoid.radii);
            if !floor.is_finite() || floor <= EPS {
                out.errors.push(format!("3d-leg-body: body floor {floor}"));
            }
            let radius = ellipsoid
                .radii
                .x
                .max(ellipsoid.radii.y)
                .max(ellipsoid.radii.z);
            if !self
                .world
                .contains_disk(body.transform(ellipsoid.center).xy(), radius)
            {
                out.errors
                    .push("planar-domain: rotated body outside world".into());
            }
        }
        // The spatial gate and scheduler use the same explicit rate profile.
        let max_foot_speed = self
            .a5_speed
            .map_or(self.template.loaded().gait.gait.max_foot_speed, |profile| {
                profile.max_foot_speed_u_s
            });
        if out.frame.max_foot_speed > max_foot_speed + EPS {
            out.errors
                .push(format!("3d-foot-speed: {}", out.frame.max_foot_speed));
        }
        let mut audit = Audit::default();
        let mut log = Vec::new();
        audit.observe(&out.frame, self.limits, DT, &mut log)?;
        if !audit.passed() {
            out.errors
                .push(format!("3d-audit: {}", String::from_utf8_lossy(&log)));
        }
        Ok(out)
    }
}

fn clean(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}
fn opt(v: Option<f64>) -> String {
    v.map_or_else(|| "-".into(), |v| v.to_string())
}

// Write a complete block for EVERY sampled frame, including rejected frames.
// A failed motor step without a returned candidate gets an E record instead.
fn record(
    out: &mut impl Write,
    rig: &ResearchRig,
    sample: &Sample,
    p: &FrameReport,
    intent: MotorIntent,
    phase: MotorPhase,
) -> Result<()> {
    let status = if sample.errors.is_empty() {
        "ok"
    } else {
        "rejected"
    };
    writeln!(
        out,
        "F\t{}\t{status}\t{phase:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        p.tick,
        p.body.pos.x,
        p.body.pos.y,
        p.body.heading,
        p.body.vel,
        p.body.omega,
        opt(sample.frame.min_reach_margin),
        opt(sample.frame.min_capsule_clearance),
        opt(sample.body_gap),
        opt(sample.support_gap),
        clean(&format!("{intent:?}")),
        clean(&sample.errors.join(" | "))
    )?;
    let pose = sample.frame.body;
    writeln!(out, "T\t{}\t{}\t{}", pose.origin.z, pose.pitch, pose.roll)?;
    for (leg, shown) in rig.legs.iter().zip(&sample.diagnostic) {
        let valid = sample
            .frame
            .legs
            .iter()
            .find(|p| p.name == shown.name)
            .is_some_and(|p| p.geometry.is_ok());
        let root = sample.frame.body.transform(leg.root);
        write!(
            out,
            "L\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            shown.name,
            u8::from(shown.stance),
            u8::from(valid),
            shown.target.x,
            shown.target.y,
            shown.target.z,
            root.x,
            root.y,
            root.z
        )?;
        if let Ok(g) = &shown.geometry {
            for p in g.joints {
                write!(out, "\t{}\t{}\t{}", p.x, p.y, p.z)?;
            }
        }
        writeln!(out)?;
        if let Ok(g) = &shown.geometry {
            let length = shown.anatomy.lengths.iter().sum::<f64>();
            let extension = g.joints[0].dist(g.joints[7]) / length;
            writeln!(out, "A\t{}\t{}\t{}", shown.name, g.reach_margin, extension)?;
        }
    }
    if let Some((a, i, b, j, gap)) = &sample.closest {
        writeln!(out, "C\t{a}\t{i}\t{b}\t{j}\t{gap:.12}")?;
    }
    out.flush()?;
    Ok(())
}

// Historical virtual two-link clearance is diagnostic ONLY. Use the
// template's pairs, not the cleared pairs of the research simulation.
fn record_planar(out: &mut impl Write, probe: &Probe<'_>, frame: &FrameReport) -> Result<()> {
    for l in &frame.legs {
        writeln!(
            out,
            "P\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            l.name,
            l.hip_world.x,
            l.hip_world.y,
            l.joint_world.x,
            l.joint_world.y,
            l.ik_foot_world.x,
            l.ik_foot_world.y
        )?;
    }
    let mut minimum: Option<(&str, usize, &str, usize, f64)> = None;
    for (a, b) in &probe.template.loaded().gait.neighbor_pairs {
        let x = frame
            .legs
            .iter()
            .find(|l| &l.name == a)
            .ok_or("missing planar neighbor")?;
        let y = frame
            .legs
            .iter()
            .find(|l| &l.name == b)
            .ok_or("missing planar neighbor")?;
        let px = [x.hip_world, x.joint_world, x.ik_foot_world];
        let py = [y.hip_world, y.joint_world, y.ik_foot_world];
        for (i, p) in px.windows(2).enumerate() {
            for (j, q) in py.windows(2).enumerate() {
                let gap = spider_core::geometry::segment_distance(p[0], p[1], q[0], q[1]);
                if minimum.is_none_or(|entry| gap.total_cmp(&entry.4).is_lt()) {
                    minimum = Some((a.as_str(), i, b.as_str(), j, gap));
                }
            }
        }
    }
    if let Some((a, i, b, j, gap)) = minimum {
        writeln!(out, "G\t{a}\t{i}\t{b}\t{j}\t{gap:.12}")?;
    }
    out.flush()?;
    Ok(())
}

// Keep the actual speculative frames, not a separate re-simulation of
// a rejected request. No candidate or preview frame mutates the live state.
#[derive(Clone, Copy)]
enum PreviewMode {
    Stop,
    Swing { intent: MotorIntent, remaining: u64 },
}

impl PreviewMode {
    fn name(self) -> &'static str {
        match self {
            Self::Stop => "stop-tail",
            Self::Swing { .. } => "swing-tail",
        }
    }

    fn intent(self) -> MotorIntent {
        match self {
            Self::Stop => MotorIntent::Stop,
            Self::Swing { intent, .. } => intent,
        }
    }
}

#[derive(Clone)]
struct TailPreview {
    mode: PreviewMode,
    frames: Vec<(FrameReport, Sample, MotorPhase)>,
    failure: Option<(u64, String)>,
    edits: Vec<a2b_stop::TimedEdit>,
}

fn preview_stop(
    probe: &Probe<'_>,
    candidate: &Simulation,
    candidate_motor: &MotorController,
    first: &Frame3D,
) -> TailPreview {
    if a2b_stop::enabled(probe) {
        a2b_stop::plan_stop(probe, candidate, candidate_motor, first)
    } else {
        preview_branch(probe, candidate, candidate_motor, first, PreviewMode::Stop)
    }
}

/// Forecast a complete active swing at the actual requested pace, or only
/// until the planned end of that command. The ordinary Stop reserve is still
/// mandatory on every committed tick. Neither preview changes live state.
fn preview_branch(
    probe: &Probe<'_>,
    candidate: &Simulation,
    candidate_motor: &MotorController,
    first: &Frame3D,
    mode: PreviewMode,
) -> TailPreview {
    preview_branch_with_edits(probe, candidate, candidate_motor, first, mode, &[])
}

fn preview_branch_with_edits(
    probe: &Probe<'_>,
    candidate: &Simulation,
    candidate_motor: &MotorController,
    first: &Frame3D,
    mode: PreviewMode,
    edits: &[a2b_stop::TimedEdit],
) -> TailPreview {
    let _timer = a02_metrics::preview();
    let mut sim = candidate.clone();
    let mut motor = candidate_motor.clone();
    let swing_members: Vec<_> = candidate
        .legs
        .iter()
        .filter(|l| l.mode.is_swing())
        .map(|l| {
            // Pending swing contacts still need both lift-off and touchdown.
            let transitions = if l.has_contact() { 2 } else { 1 };
            (
                l.config.name.as_str(),
                l.transition_count.saturating_add(transitions),
            )
        })
        .collect();
    let mut preview = TailPreview {
        mode,
        frames: Vec::new(),
        failure: None,
        edits: edits.to_vec(),
    };
    for i in 0..=MAX_STOP_TICKS {
        let body = preview
            .frames
            .last()
            .map_or(first.body, |(_, s, _)| s.frame.body);
        let done = match mode {
            PreviewMode::Stop => {
                motor.phase() == MotorPhase::Walking && sim.rest_ready() && probe.pose_settled(body)
            }
            PreviewMode::Swing { remaining, .. } => {
                i as u64 >= remaining
                    || swing_members.iter().all(|(name, count)| {
                        sim.legs
                            .iter()
                            .any(|leg| leg.config.name == *name && leg.transition_count >= *count)
                    })
            }
        };
        if done {
            return preview;
        }
        if i == MAX_STOP_TICKS {
            break;
        }
        let expected = sim.tick + 1;
        if let Err(error) = a2b_stop::apply_edits(&mut sim, edits, expected) {
            preview.failure = Some((expected, format!("spatial brake edit: {error}")));
            return preview;
        }
        let result = {
            let _timer = a02_metrics::motor();
            motor.step(&mut sim, mode.intent())
        };
        let planar = match result {
            Ok(frame) => frame,
            Err(e) => {
                preview.failure = Some((expected, format!("{}-motor: {e}", mode.name())));
                return preview;
            }
        };
        let previous = preview
            .frames
            .last()
            .map_or(first, |(_, sample, _)| &sample.frame);
        let mut sample = match probe.sample(&planar, Some(previous)) {
            Ok(sample) => sample,
            Err(e) => {
                preview.failure = Some((expected, format!("{}-sample: {e}", mode.name())));
                return preview;
            }
        };
        if planar.tick != expected || sim.tick != expected {
            sample
                .errors
                .push(format!("{}-clock mismatch", mode.name()));
        }
        let failed = !sample.errors.is_empty();
        if failed {
            preview.failure = Some((planar.tick, sample.errors.join(" | ")));
        }
        preview.frames.push((planar, sample, motor.phase()));
        if failed {
            return preview;
        }
    }
    preview.failure = Some((
        sim.tick,
        format!(
            "{}-timeout: did not complete in {MAX_STOP_TICKS} ticks",
            mode.name()
        ),
    ));
    preview
}

fn record_rejected_preview(
    probe: &Probe<'_>,
    out: &mut impl Write,
    first: &FrameReport,
    sample: &Sample,
    phase: MotorPhase,
    requested: MotorIntent,
    preview: &TailPreview,
) -> Result<()> {
    let Some((tick, error)) = &preview.failure else {
        return Err("cannot record a rejected tail without a failure".into());
    };
    writeln!(out, "H\t{}\t{}", preview.mode.name(), first.tick)?;
    record(out, probe.rig, sample, first, requested, phase)?;
    record_planar(out, probe, first)?;
    for (planar, sample, phase) in &preview.frames {
        record(
            out,
            probe.rig,
            sample,
            planar,
            preview.mode.intent(),
            *phase,
        )?;
        record_planar(out, probe, planar)?;
    }
    if preview
        .frames
        .last()
        .is_some_and(|(p, s, _)| p.tick == *tick && !s.errors.is_empty())
    {
        writeln!(out, "Q\t{}", clean(error))?;
    } else {
        // Motor error or timeout without an invalid spatial frame.
        writeln!(
            out,
            "E\t{tick}\t{:?}\t{}",
            preview.mode.intent(),
            clean(error)
        )?;
    }
    writeln!(out, "S\tPREDICTED_REJECTION\t{}", clean(error))?;
    out.flush()?;
    Ok(())
}

struct RunEvidence {
    motion: MotionMeasurement,
    yaw_rad: f64,
    min_reach: Option<f64>,
    min_l4_reach: Option<f64>,
    min_preview_reach: Option<f64>,
    max_bob_u: f64,
    max_pitch_deg: f64,
    max_roll_deg: f64,
    // Minimum of the eight per-leg peak lateral deviations, measured only
    // on accepted translation frames while the requested movement is active.
    min_curve_bl: f64,
    max_curve_bl: f64,
}

fn run(
    probe: &Probe<'_>,
    scenario: Scenario,
    out: &mut impl Write,
    tail: &mut impl Write,
    swing_tail: &mut impl Write,
) -> Result<RunEvidence> {
    let (mut sim, mut motor) = probe.simulation()?;
    let start = sim.initial_frame()?;
    let mut prior = probe.sample(&start, None)?;
    record(
        out,
        probe.rig,
        &prior,
        &start,
        MotorIntent::Stop,
        motor.phase(),
    )?;
    record_planar(out, probe, &start)?;
    if !prior.errors.is_empty() {
        return Err(prior.errors.join(" | ").into());
    }
    // Select physical foot-placement windows before the first motion tick.
    // The actual motor and every speculative Stop/swing clone share them.
    if let Some(plan) = probe.walk_plan(&sim, scenario.intent)? {
        plan.apply(&mut sim)?;
        if let Some(config) = probe.distance_phase(plan.stroke_u()) {
            sim.enable_walk_phase(config)?;
        }
        println!(
            "{} {} {} longitudinal window:\n{}",
            probe.rig.scientific_name,
            probe.stride.id,
            scenario.name,
            plan.tsv()
        );
    }
    let mut meter = MotionMeter::new(probe.rig.body_length_u, DT, &start)?;
    let mut yaw_travel = 0.0;
    let mut max_bob_u = 0.0_f64;
    let mut max_pitch_deg = 0.0_f64;
    let mut max_roll_deg = 0.0_f64;
    let mut min_reach = prior.frame.min_reach_margin;
    let mut min_l4_reach = prior
        .frame
        .legs
        .iter()
        .find(|l| l.name == "L4")
        .and_then(|l| l.geometry.as_ref().ok())
        .map(|g| g.reach_margin);
    let mut min_preview_reach = None;
    let mut curve_peaks = [0.0_f64; 8];
    let mut certified_stop: Option<TailPreview> = None;
    let mut certified_swing: Option<TailPreview> = None;
    // Each scenario is independent. No fallback, no reduced action and no
    // partial commit: the exact requested tick and full Stop tail must pass.
    for i in 0..scenario.ticks + RECOVERY_TICKS {
        let intent = if i < scenario.ticks {
            scenario.intent
        } else {
            MotorIntent::Stop
        };
        let mut candidate = sim.clone();
        let mut candidate_motor = motor.clone();
        let replay_stop = i >= scenario.ticks && certified_stop.is_some();
        let replay_swing = i < scenario.ticks
            && certified_swing.as_ref().is_some_and(|plan| {
                plan.frames
                    .last()
                    .is_some_and(|(frame, _, _)| frame.tick > sim.tick)
            });
        if let Some(plan) = certified_stop.as_ref().filter(|_| replay_stop) {
            a2b_stop::apply_edits(&mut candidate, &plan.edits, sim.tick + 1)?;
        } else if let Some(plan) = certified_swing.as_ref().filter(|_| replay_swing) {
            a2b_stop::apply_edits(&mut candidate, &plan.edits, sim.tick + 1)?;
        }
        let planar = match candidate_motor.step(&mut candidate, intent) {
            Ok(p) => p,
            Err(e) => {
                writeln!(
                    out,
                    "E\t{}\t{}\t{}",
                    sim.tick + 1,
                    clean(&format!("{intent:?}")),
                    clean(&e)
                )?;
                out.flush()?;
                return Err(e.into());
            }
        };
        let mut next = match probe.sample(&planar, Some(&prior.frame)) {
            Ok(sample) => sample,
            Err(e) => {
                writeln!(
                    out,
                    "E\t{}\t{}\t{}",
                    planar.tick,
                    clean(&format!("{intent:?}")),
                    clean(&format!("spatial sample: {e}"))
                )?;
                out.flush()?;
                return Err(e);
            }
        };
        if planar.tick != sim.tick + 1 || candidate.tick != planar.tick {
            next.errors.push("clock mismatch".into());
        }
        if replay_stop {
            let expected = certified_stop
                .as_ref()
                .and_then(|plan| plan.frames.get((i - scenario.ticks) as usize));
            if !expected.is_some_and(|(frame, _, phase)| {
                frame == &planar && *phase == candidate_motor.phase()
            }) {
                next.errors
                    .push("spatial Stop replay differs from certified plan".into());
            }
        }
        if replay_swing {
            let expected = certified_swing.as_ref().and_then(|plan| {
                plan.frames
                    .iter()
                    .find(|(frame, _, _)| frame.tick == planar.tick)
            });
            if !expected.is_some_and(|(frame, _, phase)| {
                frame == &planar && *phase == candidate_motor.phase()
            }) {
                next.errors
                    .push("spatial swing replay differs from certified plan".into());
            }
        }
        let swing_continues = replay_swing
            && certified_swing.as_ref().is_some_and(|plan| {
                plan.frames
                    .last()
                    .is_some_and(|(frame, _, _)| frame.tick > planar.tick)
            });
        if next.errors.is_empty() && !replay_stop {
            let preview = preview_stop(probe, &candidate, &candidate_motor, &next.frame);
            for (_, sample, _) in &preview.frames {
                if let Some(reach) = sample.frame.min_reach_margin {
                    minimum(&mut min_preview_reach, reach);
                }
            }
            if let Some((tick, error)) = &preview.failure {
                // First save the actual future branch while the first sample
                // is still marked valid; then mark the request rejected.
                record_rejected_preview(
                    probe,
                    tail,
                    &planar,
                    &next,
                    candidate_motor.phase(),
                    intent,
                    &preview,
                )?;
                next.errors
                    .push(format!("spatial Stop reserve: future tick {tick}: {error}"));
            } else if a2b_stop::enabled(probe) && i + 1 == scenario.ticks {
                // Execute exactly the certified schedule at the real Stop.
                // Every real frame still goes through the complete auditor.
                certified_stop = Some(preview);
            }
        }
        // At group entry, verify the still-anchored opposite group through
        // the actual swing, including the first frame of its next turn.
        // An edited forecast is replayed until its last frame. Delayed
        // lifts inside that schedule cannot replace its certified edits.
        if next.errors.is_empty()
            && !swing_continues
            && probe.trial.forecast
            && matches!(intent, MotorIntent::Walk { v, .. } if v > 0.0)
            && candidate.legs.iter().zip(&sim.legs).any(|(new, old)| {
                new.mode.is_swing() && new.transition_count > old.transition_count
            })
        {
            let mode = PreviewMode::Swing {
                intent,
                remaining: scenario.ticks.saturating_sub(i + 1),
            };
            let preview = if a2b_stop::enabled(probe) {
                a2b_stop::plan_swing(probe, &candidate, &candidate_motor, &next.frame, mode)
            } else {
                preview_branch(probe, &candidate, &candidate_motor, &next.frame, mode)
            };
            for (_, sample, _) in &preview.frames {
                if let Some(reach) = sample.frame.min_reach_margin {
                    minimum(&mut min_preview_reach, reach);
                }
            }
            if let Some((tick, error)) = &preview.failure {
                record_rejected_preview(
                    probe,
                    swing_tail,
                    &planar,
                    &next,
                    candidate_motor.phase(),
                    intent,
                    &preview,
                )?;
                next.errors
                    .push(format!("swing-reserve: future tick {tick}: {error}"));
            } else if !preview.edits.is_empty() {
                certified_swing = Some(preview);
            }
        }
        if next.errors.is_empty() {
            next.errors
                .extend(meter.observe(&planar).err().map(|e| format!("meter: {e}")));
        }
        record(
            out,
            probe.rig,
            &next,
            &planar,
            intent,
            candidate_motor.phase(),
        )?;
        record_planar(out, probe, &planar)?;
        if !next.errors.is_empty() {
            return Err(next.errors.join(" | ").into());
        }
        if let Some(reach) = next.frame.min_reach_margin {
            minimum(&mut min_reach, reach);
        }
        if let Some(g) = next
            .frame
            .legs
            .iter()
            .find(|l| l.name == "L4")
            .and_then(|l| l.geometry.as_ref().ok())
        {
            minimum(&mut min_l4_reach, g.reach_margin);
        }
        if matches!(intent, MotorIntent::Walk { v, .. } if v > 0.0) {
            for (peak, leg) in curve_peaks.iter_mut().zip(&candidate.legs) {
                if let spider_core::LegMode::Swing { start, end, .. } = leg.mode {
                    let chord = end - start;
                    let length = chord.len();
                    if length > EPS {
                        let deviation = chord.cross(leg.foot_world() - start).abs() / length;
                        *peak = (*peak).max(deviation / probe.rig.body_length_u);
                    }
                }
            }
        }
        let body = next.frame.body;
        max_bob_u = max_bob_u.max((body.origin.z - probe.rig.height).abs());
        max_pitch_deg = max_pitch_deg.max(body.pitch.to_degrees().abs());
        max_roll_deg = max_roll_deg.max(body.roll.to_degrees().abs());
        yaw_travel += planar.body.omega * DT;
        sim = candidate;
        motor = candidate_motor;
        prior = next;
        if i + 1 >= scenario.ticks
            && sim.body.vel.abs() < 1e-8
            && sim.body.omega.abs() < 1e-8
            && motor.phase() == MotorPhase::Walking
            && sim.rest_ready()
            && probe.pose_settled(prior.frame.body)
        {
            let m = meter.measurement()?;
            let steps: u64 = m.legs.iter().map(|l| l.touchdowns).sum();
            let performed = match scenario.intent {
                MotorIntent::Walk { v, .. } => {
                    m.travel_bl >= v * (scenario.ticks as f64 * DT) / probe.rig.body_length_u * 0.75
                        && steps > 0
                }
                MotorIntent::Turn { omega } => {
                    yaw_travel * omega.signum() >= omega.abs() * scenario.ticks as f64 * DT * 0.75
                        && steps > 0
                }
                MotorIntent::Stop => {
                    m.travel_bl <= EPS
                        && yaw_travel.abs() <= EPS
                        && steps == 0
                        && max_bob_u <= EPS
                        && max_pitch_deg <= EPS
                        && max_roll_deg <= EPS
                }
            };
            println!(
                "{} {}: {m:?} yaw_rad={yaw_travel} hash={:016x}",
                probe.rig.scientific_name,
                scenario.name,
                sim.trajectory_hash()
            );
            let active_pose = probe.body_motion <= 0.0
                || !matches!(scenario.intent, MotorIntent::Walk { .. })
                || (max_bob_u > EPS && max_roll_deg > EPS && max_pitch_deg > EPS);
            if !performed || !active_pose {
                return Err(
                    format!("insufficient intended motion: {m:?}, yaw_rad={yaw_travel}").into(),
                );
            }
            return Ok(RunEvidence {
                motion: m,
                yaw_rad: yaw_travel,
                min_reach,
                min_l4_reach,
                min_preview_reach,
                max_bob_u,
                max_pitch_deg,
                max_roll_deg,
                min_curve_bl: curve_peaks.iter().copied().fold(f64::INFINITY, f64::min),
                max_curve_bl: curve_peaks.iter().copied().fold(0.0, f64::max),
            });
        }
    }
    Err(format!(
        "settling timeout after {RECOVERY_TICKS} recovery ticks ({:.3}s)",
        RECOVERY_TICKS as f64 * DT
    )
    .into())
}

fn rig_metadata(out: &Path, rig: &ResearchRig) -> Result<()> {
    let mut f = File::create(out.join("rig.tsv"))?;
    writeln!(
        f,
        "M\t{}\t{}\t{}\t{}\t{}",
        rig.scientific_name, rig.body_length_u, rig.height, rig.com.x, rig.com.y
    )?;
    for (name, e) in [("prosoma", rig.prosoma), ("abdomen", rig.abdomen)] {
        writeln!(
            f,
            "B\t{name}\t{}\t{}\t{}\t{}\t{}\t{}",
            e.center.x, e.center.y, e.center.z, e.radii.x, e.radii.y, e.radii.z
        )?;
    }
    for l in &rig.legs {
        write!(f, "R\t{}", l.name)?;
        for r in l.anatomy.radii {
            write!(f, "\t{r}")?;
        }
        writeln!(f)?;
    }
    Ok(())
}

fn species(
    root: &Path,
    out: &Path,
    name: &str,
    h3: bool,
    h32: bool,
    wave: bool,
    h33: Option<bool>,
) -> Result<bool> {
    let out = out.join(name);
    fs::create_dir_all(&out)?;
    let morph = Morphology::load(&root.join(format!("species/morphology/{name}.ron")))?;
    let model = RigModel::load(&root.join(format!("species/rigs/{name}.ron")))?;
    let functional = FunctionalProfile::load(&root.join(format!("species/functional/{name}.ron")))?;
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?;
    let rig = ResearchRig::build(&morph, &model, REFERENCE_L, limits)?;
    rig_metadata(&out, &rig)?;
    if functional.scientific_name() != rig.scientific_name || functional.family() != morph.family {
        return Err("functional profile identity mismatch".into());
    }
    let template = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let ground = functional.ground();
    let units = MotionUnits::new(rig.body_length_u, 1.0)?;
    let creep = ground.canonical(TargetPace::Creep, units)?.values();
    let walk = ground.canonical(TargetPace::Walk, units)?.values();
    let yaw = ground.stationary_yaw_rad_s.min(0.10);
    let probe = Probe {
        rig: &rig,
        limits,
        template: &template,
        world: ContinuousWorld::new(
            Rect::new(Vec2::new(-3000.0, -3000.0), Vec2::new(3000.0, 3000.0))?,
            ScreenEnvelope::new(rig.r_max, rig.body_extent, 10.0)?,
        )?,
        accel: walk.acceleration.min(walk.braking),
        decel: template.loaded().nav.max_decel,
        yaw: ground.stationary_yaw_rad_s,
        trial: BASELINE,
        body_motion: 0.0,
        stride: STRIDE_CONTROL,
        window_policy: walk_windows::Policy::default(),
        cadence: None,
        a5: None,
        a5_speed: None,
    };
    let scenarios = [
        Scenario {
            name: "idle",
            intent: MotorIntent::Stop,
            ticks: 120,
        },
        Scenario {
            name: "creep",
            intent: MotorIntent::Walk {
                v: creep.speed,
                omega: 0.0,
            },
            ticks: 360,
        },
        Scenario {
            name: "walk",
            intent: MotorIntent::Walk {
                v: walk.speed,
                omega: 0.0,
            },
            ticks: 360,
        },
        Scenario {
            name: "turn-cw",
            intent: MotorIntent::Turn { omega: yaw },
            ticks: 360,
        },
        Scenario {
            name: "turn-ccw",
            intent: MotorIntent::Turn { omega: -yaw },
            ticks: 360,
        },
    ];
    if h3 {
        let mut scenarios = scenarios;
        scenarios[0].ticks = 1800;
        let trial = if name == SPECIES[0] {
            TRIALS[3]
        } else {
            BASELINE
        };
        let probe = Probe { trial, ..probe };
        if let Some(audit) = h33 {
            if audit {
                let run = ground.canonical(TargetPace::Run, units)?.values();
                let mut probe = probe;
                if let Some(value) = std::env::var_os("ARANHAPET_H4_BRAKE_TICKS") {
                    let ticks: u32 = value.to_str().ok_or("invalid brake ticks")?.parse()?;
                    if ticks == 0 {
                        return Err("brake ticks must be positive".into());
                    }
                    probe.decel = Some(run.speed / (f64::from(ticks) * DT));
                    fs::write(
                        out.join("brake.txt"),
                        format!(
                            "target_ticks={ticks}\nmax_accel_u_s2={}\nmax_decel_u_s2={}\n",
                            probe.accel,
                            probe.decel.ok_or("missing brake limit")?,
                        ),
                    )?;
                }
                return ground_envelope::advance_cadence(&probe, &out, name, &scenarios, run.speed);
            }
            return ground_envelope::advance(
                &probe,
                &out,
                name,
                &scenarios,
                ground.moving_yaw_rad_s,
            );
        }
        if h32 {
            return stride_trials(&probe, &out, &scenarios, name, wave);
        }
        return body_motion_trials(&probe, &out, &scenarios);
    }
    if name != SPECIES[0] {
        return Ok(run_trial(&probe, &out, &scenarios)?.passed == scenarios.len());
    }
    let calibration = out.join("calibration");
    fs::create_dir_all(&calibration)?;
    let mut table = BufWriter::new(File::create(calibration.join("summary.tsv"))?);
    writeln!(table, "trial\tthreshold_a_u\tthreshold_b_u\tfirst_group\tswing_max_s\tforecast\tpassed\ttotal\twalk_stride_bl\twalk_peak_bl_s\twalk_min_reach_u\twalk_min_l4_reach_u\twalk_min_preview_reach_u")?;
    let mut best: Option<(GaitTrial, f64)> = None;
    for trial in TRIALS {
        let directory = calibration.join(trial.id);
        fs::create_dir_all(&directory)?;
        let trial_probe = Probe { trial, ..probe };
        let evidence = run_trial(&trial_probe, &directory, &scenarios)?;
        let stride = evidence.walk_stride;
        writeln!(
            table,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            trial.id,
            trial.threshold_a,
            trial.threshold_b,
            if trial.first_b { "B" } else { "A" },
            trial
                .swing_max
                .unwrap_or(template.loaded().gait.gait.swing_dur_max),
            trial.forecast,
            evidence.passed,
            scenarios.len(),
            opt(stride),
            opt(evidence.walk_peak),
            opt(evidence.walk_reach),
            opt(evidence.walk_l4_reach),
            opt(evidence.walk_preview_reach)
        )?;
        table.flush()?;
        // Prefer the longest observed average stride among fully passing
        // trials. Equal scores keep the earlier declaration.
        if let Some(stride) = stride.filter(|v| {
            trial.forecast
                && evidence.passed == scenarios.len()
                && v.is_finite()
                && *v > 0.0
                && best.is_none_or(|(_, old)| *v > old)
        }) {
            best = Some((trial, stride));
        }
    }
    let chosen = best.map_or(BASELINE, |(trial, _)| trial);
    // A failed sweep displays the control; never label it selected/pass.
    // The historical control has no swing forecast, so is not selectable.
    fs::write(
        calibration.join("selected.txt"),
        if best.is_some() {
            format!("{}\n", chosen.id)
        } else {
            "NONE — no fully passing calibration\n".into()
        },
    )?;
    let directory = calibration.join(chosen.id);
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), out.join(entry.file_name()))?;
        }
    }
    println!(
        "{name} calibration selected={:?}",
        best.map(|(trial, score)| (trial.id, score))
    );
    Ok(best.is_some())
}

// Preserve the R3 gait while comparing only body pose amplitude. All trials
// have the same requested speed; no silent fallback inside a run.
fn body_motion_trials(probe: &Probe<'_>, out: &Path, scenarios: &[Scenario]) -> Result<bool> {
    let directory = out.join("motion-calibration");
    fs::create_dir_all(&directory)?;
    let mut table = BufWriter::new(File::create(directory.join("summary.tsv"))?);
    writeln!(table, "variant\tgain\tpassed\ttotal\twalk_stride_bl\twalk_peak_bl_s\twalk_min_reach_u\twalk_bob_u\twalk_pitch_deg\twalk_roll_deg")?;
    let mut control = false;
    let mut selected = None;
    for (name, gain) in [("rigid", 0.0), ("soft", 0.5), ("expressive", 1.0)] {
        let path = directory.join(name);
        fs::create_dir_all(&path)?;
        let variant = Probe {
            body_motion: gain,
            ..*probe
        };
        let evidence = run_trial(&variant, &path, scenarios)?;
        let passed = evidence.passed == scenarios.len();
        if gain <= 0.0 {
            control = passed;
        } else if passed && selected.is_none() {
            // Prefer the lower amplitude among passing candidates; visual
            // preference is not inferred from the numerical safety gate.
            selected = Some(name);
        }
        writeln!(
            table,
            "{name}\t{gain}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            evidence.passed,
            scenarios.len(),
            opt(evidence.walk_stride),
            opt(evidence.walk_peak),
            opt(evidence.walk_reach),
            opt(evidence.walk_bob),
            opt(evidence.walk_pitch),
            opt(evidence.walk_roll)
        )?;
        table.flush()?;
    }
    let accepted = control && selected.is_some();
    let shown = selected.filter(|_| accepted).unwrap_or("rigid");
    fs::write(
        directory.join("selected.txt"),
        if accepted { shown } else { "NONE" },
    )?;
    for entry in fs::read_dir(directory.join(shown))? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), out.join(entry.file_name()))?;
        }
    }
    println!(
        "{} H3.1 control={control} selected={selected:?}",
        probe.rig.scientific_name
    );
    Ok(accepted)
}

// All parameters below are engineering candidates, not biological joint data.
// The curve-only and straight-long ablations isolate the two mechanisms.
fn stride_trials(
    probe: &Probe<'_>,
    out: &Path,
    scenarios: &[Scenario],
    name: &str,
    wave: bool,
) -> Result<bool> {
    let directory = out.join("stride-calibration");
    fs::create_dir_all(&directory)?;
    let target: f64 = match name {
        "phidippus_regius" => 0.20,
        "trochosa_ruricola" => 0.18,
        "latrodectus_occidentalis" => 0.16,
        _ => return Err("unknown stride calibration species".into()),
    };
    let extra = if name == SPECIES[0] { 0.0 } else { 4.0 };
    let quick = if name == SPECIES[0] { 0.18 } else { 0.20 };
    let original_trials = [
        STRIDE_CONTROL,
        StrideTrial {
            id: "curve-only",
            curve_ratio: 0.10,
            ..STRIDE_CONTROL
        },
        StrideTrial {
            id: "long-straight",
            lookahead: Some(0.32),
            extra_threshold: extra,
            ..STRIDE_CONTROL
        },
        StrideTrial {
            id: "long-curve",
            lookahead: Some(0.32),
            extra_threshold: extra,
            curve_ratio: 0.10,
            ..STRIDE_CONTROL
        },
        StrideTrial {
            id: "longer-curve",
            lookahead: Some(0.44),
            extra_threshold: extra,
            curve_ratio: 0.15,
            ..STRIDE_CONTROL
        },
        StrideTrial {
            id: "long-curve-quick",
            lookahead: Some(0.32),
            extra_threshold: extra,
            curve_ratio: 0.10,
            swing_max: Some(quick),
            phase_ticks: 0,
        },
        StrideTrial {
            id: "longer-curve-quick",
            lookahead: Some(0.44),
            extra_threshold: extra,
            curve_ratio: 0.15,
            swing_max: Some(quick),
            phase_ticks: 0,
        },
    ];
    let control = match name {
        "phidippus_regius" => StrideTrial {
            id: "control-h32a",
            ..original_trials[3]
        },
        "trochosa_ruricola" => StrideTrial {
            id: "control-h32a",
            ..original_trials[4]
        },
        "latrodectus_occidentalis" => StrideTrial {
            id: "control-h32a",
            ..original_trials[6]
        },
        _ => return Err("unknown wave species".into()),
    };
    // Isolate inward swing and timing; then explore a wider workspace.
    // Longitudinal lookahead is not a prescribed stride length. Measure it.
    let wave_trials = [
        control,
        StrideTrial {
            id: "inward-control",
            curve_ratio: -0.15,
            ..control
        },
        StrideTrial {
            id: "wave-control",
            phase_ticks: 1,
            ..control
        },
        StrideTrial {
            id: "inward-wave",
            curve_ratio: -0.15,
            phase_ticks: 1,
            ..control
        },
        StrideTrial {
            id: "wide-52",
            lookahead: Some(0.52),
            curve_ratio: -0.18,
            phase_ticks: 1,
            ..control
        },
        StrideTrial {
            id: "wide-68",
            lookahead: Some(0.68),
            curve_ratio: -0.20,
            phase_ticks: 1,
            swing_max: Some(0.20),
            ..control
        },
        StrideTrial {
            id: "wide-85",
            lookahead: Some(0.85),
            extra_threshold: extra + 3.0,
            curve_ratio: -0.22,
            phase_ticks: 1,
            swing_max: Some(0.20),
        },
        StrideTrial {
            id: "wide-100",
            lookahead: Some(1.0),
            extra_threshold: extra + 6.0,
            curve_ratio: -0.25,
            phase_ticks: 2,
            swing_max: Some(0.28),
        },
        StrideTrial {
            id: "wide-120",
            lookahead: Some(1.2),
            extra_threshold: extra + 6.0,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.30),
        },
        // Expanded longitudinal workspace; do not infer actual stride from lookahead.
        StrideTrial {
            id: "wide-140",
            lookahead: Some(1.4),
            extra_threshold: extra,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.38),
        },
        StrideTrial {
            id: "wide-160",
            lookahead: Some(1.6),
            extra_threshold: extra,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.38),
        },
        StrideTrial {
            id: "wide-180",
            lookahead: Some(1.8),
            extra_threshold: extra,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.38),
        },
        StrideTrial {
            id: "wide-200",
            lookahead: Some(2.0),
            extra_threshold: extra,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.38),
        },
        StrideTrial {
            id: "wide-220",
            lookahead: Some(2.2),
            extra_threshold: extra,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.38),
        },
        StrideTrial {
            id: "wide-240",
            lookahead: Some(2.4),
            extra_threshold: extra,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.38),
        },
        StrideTrial {
            id: "wide-240-fit-fast",
            lookahead: Some(2.4),
            extra_threshold: extra - 3.0,
            curve_ratio: -0.15,
            phase_ticks: 1,
            swing_max: Some(0.20),
        },
        StrideTrial {
            id: "wide-240-fit-soft",
            lookahead: Some(2.4),
            extra_threshold: extra - 3.0,
            curve_ratio: -0.10,
            phase_ticks: 1,
            swing_max: Some(0.18),
        },
        StrideTrial {
            id: "wide-52-early",
            lookahead: Some(0.52),
            extra_threshold: extra - 3.0,
            curve_ratio: -0.18,
            phase_ticks: 1,
            swing_max: Some(0.20),
        },
        StrideTrial {
            id: "wide-85-early",
            lookahead: Some(0.85),
            extra_threshold: extra - 3.0,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.20),
        },
        StrideTrial {
            id: "wide-240-early",
            lookahead: Some(2.4),
            extra_threshold: extra - 3.0,
            curve_ratio: -0.25,
            phase_ticks: 1,
            swing_max: Some(0.38),
        },
    ];
    let trials = if wave {
        &wave_trials[..]
    } else {
        &original_trials[..]
    };
    let control_id = if wave { control.id } else { STRIDE_CONTROL.id };
    let mut table = BufWriter::new(File::create(directory.join("summary.tsv"))?);
    writeln!(table, "variant\tlookahead_s\textra_threshold_u\tcurve_ratio\tswing_max_s\tpassed\ttotal\twalk_stride_bl\twalk_peak_bl_s\twalk_min_reach_u\twalk_min_preview_reach_u\tmin_per_leg_peak_curve_bl\tmax_curve_bl\ttarget_bl\tqualified\tphase_ticks")?;
    let mut control_stride = None;
    let mut selected: Option<(&str, f64)> = None;
    for &stride in trials {
        let path = directory.join(stride.id);
        fs::create_dir_all(&path)?;
        let is_control = stride.id == control_id;
        let mut trial = probe.trial;
        if wave || !is_control {
            trial.forecast = true;
        }
        let variant = Probe {
            stride,
            trial,
            body_motion: 0.5,
            ..*probe
        };
        // Pure yaw has a separate, already admissible H3.2a configuration.
        // No runtime fallback: each scenario starts with its declared profile.
        let evidence =
            run_trial_with_turn_control(&variant, &path, scenarios, wave.then_some(control))?;
        let passed = evidence.passed == scenarios.len();
        if is_control && passed {
            control_stride = evidence.walk_stride;
        }
        let target: f64 = if wave {
            control_stride.map_or(target, |base: f64| target.max(1.2 * base))
        } else {
            target
        };
        let qualified = !is_control
            && (if wave {
                stride.curve_ratio < 0.0 && stride.phase_ticks > 0
            } else {
                stride.curve_ratio > 0.0
            })
            && passed
            && evidence.walk_curve_min.is_some_and(|v| v >= 0.003)
            && control_stride
                .zip(evidence.walk_stride)
                .is_some_and(|(base, actual)| actual >= target && actual >= 1.10 * base);
        if let Some(score) = evidence
            .walk_stride
            .filter(|score| qualified && selected.is_none_or(|(_, best)| *score > best))
        {
            selected = Some((stride.id, score));
        }
        let gait = &probe.template.loaded().gait.gait;
        writeln!(
            table,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            stride.id,
            stride.lookahead.unwrap_or(gait.foot_lookahead),
            stride.extra_threshold,
            stride.curve_ratio,
            stride
                .swing_max
                .or(trial.swing_max)
                .unwrap_or(gait.swing_dur_max),
            evidence.passed,
            scenarios.len(),
            opt(evidence.walk_stride),
            opt(evidence.walk_peak),
            opt(evidence.walk_reach),
            opt(evidence.walk_preview_reach),
            opt(evidence.walk_curve_min),
            opt(evidence.walk_curve_max),
            target,
            qualified,
            stride.phase_ticks
        )?;
        table.flush()?;
    }
    let shown = selected.map_or(control_id, |(id, _)| id);
    fs::write(
        directory.join("selected.txt"),
        selected.map_or("NONE", |(id, _)| id),
    )?;
    for entry in fs::read_dir(directory.join(shown))? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), out.join(entry.file_name()))?;
        }
    }
    println!("{name} stride wave={wave} control={control_stride:?} target={target} selected={selected:?}");
    Ok(selected.is_some())
}

#[derive(Default)]
struct TrialEvidence {
    passed: usize,
    walk_stride: Option<f64>,
    walk_peak: Option<f64>,
    walk_reach: Option<f64>,
    walk_l4_reach: Option<f64>,
    walk_preview_reach: Option<f64>,
    walk_bob: Option<f64>,
    walk_pitch: Option<f64>,
    walk_roll: Option<f64>,
    walk_curve_min: Option<f64>,
    walk_curve_max: Option<f64>,
}

fn run_trial(probe: &Probe<'_>, out: &Path, scenarios: &[Scenario]) -> Result<TrialEvidence> {
    run_trial_with_turn_control(probe, out, scenarios, None)
}

fn run_trial_with_turn_control(
    probe: &Probe<'_>,
    out: &Path,
    scenarios: &[Scenario],
    turn_control: Option<StrideTrial>,
) -> Result<TrialEvidence> {
    rig_metadata(out, probe.rig)?;
    fs::write(
        out.join("gait-trial.txt"),
        format!(
            "{}\nthreshold_a={} u\nthreshold_b={} u\nfirst_group={}\nswing_max={:?}\nforecast={}\n",
            probe.trial.id,
            probe.trial.threshold_a,
            probe.trial.threshold_b,
            if probe.trial.first_b { "B" } else { "A" },
            probe.trial.swing_max,
            probe.trial.forecast,
        ),
    )?;
    fs::write(
        out.join("body-motion.txt"),
        format!("gain={}\n", probe.body_motion),
    )?;
    fs::write(
        out.join("stride-trial.txt"),
        format!(
            "{}\nlookahead={:?}\nextra_threshold={}\ncurve_ratio={}\nswing_max={:?}\nphase_ticks={}\n",
            probe.stride.id,
            probe.stride.lookahead,
            probe.stride.extra_threshold,
            probe.stride.curve_ratio,
            probe.stride.swing_max,
            probe.stride.phase_ticks
        ),
    )?;
    if let Some(control) = turn_control {
        fs::write(
            out.join("turn-stride-trial.txt"),
            format!(
                "{}\nlookahead={:?}\nextra_threshold={}\ncurve_ratio={}\nswing_max={:?}\nphase_ticks={}\n",
                control.id,
                control.lookahead,
                control.extra_threshold,
                control.curve_ratio,
                control.swing_max,
                control.phase_ticks
            ),
        )?;
    }
    let mut evidence = TrialEvidence::default();
    for &scenario in scenarios {
        let scenario_probe = Probe {
            stride: turn_control
                .filter(|_| matches!(scenario.intent, MotorIntent::Turn { .. }))
                .unwrap_or(probe.stride),
            ..*probe
        };
        // Retain planned per-leg limits even when an actual dynamic trial fails.
        // The run independently computes the same deterministic plan.
        if matches!(scenario.intent, MotorIntent::Walk { .. }) {
            let preview = scenario_probe
                .simulation()
                .and_then(|(sim, _)| scenario_probe.walk_plan(&sim, scenario.intent));
            match preview {
                Ok(Some(plan)) => {
                    fs::write(
                        out.join(format!("{}-window.tsv", scenario.name)),
                        plan.tsv(),
                    )?;
                }
                Ok(None) => {}
                Err(error) => {
                    fs::write(
                        out.join(format!("{}-window-error.txt", scenario.name)),
                        clean(&error.to_string()),
                    )?;
                }
            }
        }
        let mut trace = BufWriter::new(File::create(out.join(format!("{}.tsv", scenario.name)))?);
        let tail_path = out.join(format!("{}-stop-tail.tsv", scenario.name));
        let swing_path = out.join(format!("{}-swing-tail.tsv", scenario.name));
        let mut tail = BufWriter::new(File::create(&tail_path)?);
        let mut swing = BufWriter::new(File::create(&swing_path)?);
        let result = run(&scenario_probe, scenario, &mut trace, &mut tail, &mut swing);
        tail.flush()?;
        swing.flush()?;
        drop(tail);
        drop(swing);
        for path in [tail_path, swing_path] {
            if fs::metadata(&path)?.len() == 0 {
                fs::remove_file(path)?;
            }
        }
        let (status, reason) = match result {
            Ok(result) => {
                evidence.passed += 1;
                if scenario.name == "walk" {
                    let m = result.motion;
                    let strides: Option<Vec<f64>> =
                        m.legs.iter().map(|l| l.mean_stride_bl).collect();
                    evidence.walk_stride = strides
                        .filter(|s| s.len() == 8)
                        .map(|s| s.iter().sum::<f64>() / 8.0);
                    evidence.walk_peak = Some(m.peak_speed_bl_s);
                    evidence.walk_reach = result.min_reach;
                    evidence.walk_l4_reach = result.min_l4_reach;
                    evidence.walk_preview_reach = result.min_preview_reach;
                    evidence.walk_bob = Some(result.max_bob_u);
                    evidence.walk_pitch = Some(result.max_pitch_deg);
                    evidence.walk_roll = Some(result.max_roll_deg);
                    evidence.walk_curve_min = Some(result.min_curve_bl);
                    evidence.walk_curve_max = Some(result.max_curve_bl);
                    let mut per_leg = BufWriter::new(File::create(out.join("walk-strides.tsv"))?);
                    writeln!(
                        per_leg,
                        "leg\ttouchdowns\tmean_stride_bl\tcadence_hz\tstance_fraction"
                    )?;
                    for leg in &m.legs {
                        writeln!(
                            per_leg,
                            "{}\t{}\t{}\t{}\t{}",
                            leg.name,
                            leg.touchdowns,
                            opt(leg.mean_stride_bl),
                            leg.cadence_hz,
                            leg.stance_fraction
                        )?;
                    }
                    per_leg.flush()?;
                }
                ("PASS", String::new())
            }
            Err(e) => ("FAIL", clean(&e.to_string())),
        };
        writeln!(trace, "S\t{status}\t{reason}")?;
        trace.flush()?;
        println!(
            "{}/{} /{}={status} {reason}",
            probe.rig.scientific_name, probe.trial.id, scenario.name
        );
    }
    Ok(evidence)
}

fn main() -> Result<()> {
    let out = std::env::args_os()
        .nth(1)
        .ok_or("usage: research_motion_probe OUT")?;
    let mode = std::env::args_os().nth(2);
    let h33 = match mode.as_deref().and_then(|arg| arg.to_str()) {
        Some("--h33") => Some(false),
        Some("--h4-audit") => Some(true),
        _ => None,
    };
    let wave = mode.as_ref().is_some_and(|arg| arg == "--h32b");
    let h32 = wave || mode.as_ref().is_some_and(|arg| arg == "--h32");
    let h3 = h33.is_some() || h32 || mode.as_ref().is_some_and(|arg| arg == "--h3");
    let out = Path::new(&out);
    let sprint = std::env::var_os("ARANHAPET_H4_A5_SPRINT");
    let a6_r3 = std::env::var_os("ARANHAPET_H4_A6_R3");
    let isolated = sprint.as_ref().or(a6_r3.as_ref());
    if CLOCK_HZ != 60 && (isolated.is_none() || h33 != Some(true)) {
        return Err("high-rate clock requires isolated A5 sprint or A6 R3 audit".into());
    }
    if let Some(name) = &sprint {
        if !name.to_str().is_some_and(|s| SPECIES.contains(&s))
            || std::env::var_os("ARANHAPET_H4_A5").is_none()
            || std::env::var_os("ARANHAPET_H4_A6").is_some()
            || a6_r3.is_some()
        {
            return Err("invalid isolated sprint species or mode".into());
        }
    }
    if let Some(name) = &a6_r3 {
        if !name.to_str().is_some_and(|s| SPECIES.contains(&s))
            || std::env::var_os("ARANHAPET_H4_A6").is_none()
            || std::env::var_os("ARANHAPET_H4_A5").is_some()
            || CLOCK_HZ == 60
            || h33 != Some(true)
        {
            return Err("invalid isolated A6 R3 species or mode".into());
        }
    }
    fs::create_dir_all(out)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut failed = false;
    let boundary = std::env::var_os("ARANHAPET_H4_BRAKE_BOUNDARY").is_some();
    if boundary && h33 != Some(true) {
        return Err("brake boundary requires --h4-audit".into());
    }
    for name in SPECIES
        .into_iter()
        .take(if boundary { 1 } else { SPECIES.len() })
    {
        if isolated.is_some_and(|target| target.as_os_str() != std::ffi::OsStr::new(name)) {
            continue;
        }
        match species(&root, out, name, h3, h32, wave, h33) {
            Ok(pass) => failed |= !pass,
            Err(e) => {
                failed = true;
                let dir = out.join(name);
                fs::create_dir_all(&dir)?;
                fs::write(dir.join("setup-error.txt"), e.to_string())?;
                eprintln!("{name}: {e}");
            }
        }
    }
    if std::env::var_os("ARANHAPET_H4_A02").is_some() {
        a02_metrics::report(File::create(out.join("a02-throughput.tsv"))?)?;
    }
    if failed {
        return Err("H2.4 dynamic screening requires review".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_frame_and_rejected_ik_keep_real_targets() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let name = SPECIES[0];
        let m = Morphology::load(&root.join(format!("species/morphology/{name}.ron")))?;
        let model = RigModel::load(&root.join(format!("species/rigs/{name}.ron")))?;
        let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?;
        let rig = ResearchRig::build(&m, &model, REFERENCE_L, limits)?;
        let template = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
        let probe = Probe {
            rig: &rig,
            limits,
            template: &template,
            accel: 147.6,
            decel: None,
            yaw: 0.3,
            trial: BASELINE,
            body_motion: 0.0,
            stride: STRIDE_CONTROL,
            window_policy: walk_windows::Policy::default(),
            cadence: None,
            a5: None,
            a5_speed: None,
            world: ContinuousWorld::new(
                Rect::new(Vec2::new(-3000.0, -3000.0), Vec2::new(3000.0, 3000.0))?,
                ScreenEnvelope::new(rig.r_max, rig.body_extent, 10.0)?,
            )?,
        };
        let (mut sim, _) = probe.simulation()?;
        let initial = sim.initial_frame()?;
        let good = probe.sample(&initial, None)?;
        assert!(good.errors.is_empty(), "{:?}", good.errors);
        assert_eq!(good.frame.legs.len(), 8);
        // Independent scheduler exercise: the curved trajectory is the actual
        // foot target, not an offset added by the renderer or the spatial IK.
        let curved = Probe {
            stride: StrideTrial {
                curve_ratio: 0.10,
                ..STRIDE_CONTROL
            },
            trial: TRIALS[3],
            ..probe
        };
        let (mut curve_sim, mut curve_motor) = curved.simulation()?;
        let (mut straight_sim, mut straight_motor) = Probe {
            trial: TRIALS[3],
            ..probe
        }
        .simulation()?;
        let request = MotorIntent::Walk {
            v: 44.28,
            omega: 0.0,
        };
        let mut observed = false;
        for _ in 0..80 {
            let frame = curve_motor.step(&mut curve_sim, request)?;
            let straight = straight_motor.step(&mut straight_sim, request)?;
            assert_eq!(frame.tick, straight.tick);
            for leg in &curve_sim.legs {
                let report = frame
                    .legs
                    .iter()
                    .find(|p| p.name == leg.config.name)
                    .ok_or("missing curved foot")?;
                assert!(report.foot_world.dist(leg.foot_world()) < EPS);
                if let spider_core::LegMode::Swing {
                    start,
                    end,
                    elapsed,
                    duration,
                    ..
                } = leg.mode
                {
                    let chord = end - start;
                    if chord.len() > EPS && elapsed > 0.0 && elapsed < duration {
                        let t = elapsed / duration;
                        let expected = 0.10 * chord.len() * 16.0 * t * t * (1.0 - t) * (1.0 - t);
                        let deviation = chord.cross(report.foot_world - start).abs() / chord.len();
                        assert!((deviation - expected).abs() < EPS);
                        let straight_leg = straight
                            .legs
                            .iter()
                            .find(|p| p.name == leg.config.name)
                            .ok_or("missing straight foot")?;
                        assert!(straight_leg.foot_world.dist(leg.mode.foot_world()) < EPS);
                        observed |= deviation > 0.1;
                    }
                } else {
                    assert!(report.foot_world.dist(leg.mode.foot_world()) < EPS);
                }
            }
            if observed {
                break;
            }
        }
        assert!(observed, "no real curved swing sampled");
        let staggered = Probe {
            stride: StrideTrial {
                curve_ratio: -0.15,
                phase_ticks: 1,
                ..STRIDE_CONTROL
            },
            trial: TRIALS[3],
            ..probe
        };
        let (mut wave_sim, mut wave_motor) = staggered.simulation()?;
        let mut last = wave_sim.initial_frame()?;
        let mut lift = Vec::new();
        let mut pending_seen = false;
        let mut inward_seen = false;
        for _ in 0..80 {
            let frame = wave_motor.step(&mut wave_sim, request)?;
            for (old, leg) in last.legs.iter().zip(&frame.legs) {
                if old.stance {
                    assert!(old.foot_world.dist(leg.foot_world) < EPS);
                    if !leg.stance {
                        lift.push((leg.name.clone(), frame.tick));
                    }
                }
            }
            assert!(frame.legs.iter().filter(|l| l.stance).count() >= 4);
            for (leg, pose) in wave_sim.legs.iter().zip(&frame.legs) {
                assert_eq!(leg.has_contact(), pose.stance);
                if let spider_core::LegMode::Swing { elapsed, .. } = leg.mode {
                    if elapsed < 0.0 {
                        assert!(pose.stance && pose.swing_height.abs() < EPS);
                        pending_seen = true;
                    } else {
                        let outward = Vec2::new(0.0, leg.config.hip_local.y.signum());
                        let deviation = leg.foot_world() - leg.mode.foot_world();
                        inward_seen |= deviation.dot(outward) < -EPS;
                    }
                }
            }
            last = frame;
            if lift.len() >= 4 {
                break;
            }
        }
        assert_eq!(lift.len(), 4);
        assert!(pending_seen && inward_seen);
        let expected = [b'4', b'3', b'1', b'2'];
        for (i, (name, tick)) in lift.iter().enumerate() {
            assert_eq!(name.as_bytes().last(), Some(&expected[i]));
            assert_eq!(*tick, lift[0].1 + i as u64);
        }
        let dynamic = Probe {
            body_motion: 1.0,
            ..probe
        };
        let mut idle_pose = good.frame.clone();
        for _ in 0..1800 {
            idle_pose.body = dynamic.pose(&initial, Some(&idle_pose));
            assert_eq!(idle_pose.body, good.frame.body);
        }
        let mut synthetic = initial.clone();
        synthetic.active_group = Some("A".into());
        for l in synthetic.legs.iter_mut().take(4) {
            l.stance = false;
            l.swing_height = 9.0;
        }
        let active = dynamic.pose(&synthetic, Some(&idle_pose));
        assert!(active.origin.z > rig.height && active.roll > 0.0 && active.pitch > 0.0);
        assert_eq!(active, dynamic.pose(&synthetic, Some(&idle_pose)));
        let transformed = active.transform(Vec3::new(4.0, -7.0, 3.0));
        assert!(inverse_body(active, transformed).dist(Vec3::new(4.0, -7.0, 3.0)) < EPS);
        idle_pose.body = active;
        for _ in 0..240 {
            idle_pose.body = dynamic.pose(&initial, Some(&idle_pose));
        }
        assert!(dynamic.pose_settled(idle_pose.body));
        let mut bad = initial.clone();
        bad.tick += 1;
        bad.legs[0].foot_world = Vec2::new(2000.0, 2000.0);
        let rejected = probe.sample(&bad, Some(&good.frame))?;
        assert!(!rejected.errors.is_empty());
        let leg = rejected
            .diagnostic
            .iter()
            .find(|l| l.name == bad.legs[0].name)
            .ok_or("missing diagnostic leg")?;
        assert!(leg.geometry.is_err());
        assert!(leg.target.xy().dist(bad.legs[0].foot_world) < EPS);
        let mut trace = Vec::new();
        record(
            &mut trace,
            &rig,
            &rejected,
            &bad,
            MotorIntent::Stop,
            MotorPhase::Walking,
        )?;
        let trace = String::from_utf8(trace)?;
        assert!(trace.contains("\trejected\t"));
        assert!(trace.contains("bounded IK"));
        assert_eq!(trace.lines().filter(|l| l.starts_with("L\t")).count(), 8);
        Ok(())
    }

    #[test]
    fn planar_false_positive_is_only_telemetry_but_future_spatial_failure_rejects() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let name = SPECIES[0];
        let m = Morphology::load(&root.join(format!("species/morphology/{name}.ron")))?;
        let model = RigModel::load(&root.join(format!("species/rigs/{name}.ron")))?;
        let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?;
        let rig = ResearchRig::build(&m, &model, REFERENCE_L, limits)?;
        let template = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
        let probe = Probe {
            rig: &rig,
            limits,
            template: &template,
            accel: 147.6,
            decel: None,
            yaw: 0.3,
            trial: BASELINE,
            body_motion: 0.0,
            stride: STRIDE_CONTROL,
            window_policy: walk_windows::Policy::default(),
            cadence: None,
            a5: None,
            a5_speed: None,
            world: ContinuousWorld::new(
                Rect::new(Vec2::new(-3000.0, -3000.0), Vec2::new(3000.0, 3000.0))?,
                ScreenEnvelope::new(rig.r_max, rig.body_extent, 10.0)?,
            )?,
        };
        let (mut sim, mut motor) = probe.simulation()?;
        assert!(sim.neighbor_pairs.is_empty());
        assert!(!template.loaded().gait.neighbor_pairs.is_empty());
        let mut planar = sim.initial_frame()?;
        let mut current = probe.sample(&planar, None)?;
        let request = MotorIntent::Walk {
            v: 44.28,
            omega: 0.0,
        };
        for _ in 0..25 {
            planar = motor.step(&mut sim, request)?;
            current = probe.sample(&planar, Some(&current.frame))?;
            assert!(current.errors.is_empty(), "{:?}", current.errors);
        }
        assert_eq!(planar.tick, 25);
        let original_sim = sim.clone();
        let original_motor = motor.clone();
        let preview = preview_stop(&probe, &sim, &motor, &current.frame);
        // R1 measured 7.964061 u in the virtual chain at tick 60, while the
        // actual 3D gap was > 10 u. Do not require that later ticks pass:
        // this test is a regression for the specific false positive only.
        let (future, sample, _) = preview
            .frames
            .iter()
            .find(|(p, _, _)| p.tick == 60)
            .ok_or_else(|| format!("tail ended before known frame: {:?}", preview.failure))?;
        assert!(sample.errors.is_empty(), "{:?}", sample.errors);
        assert!(sample.frame.min_capsule_clearance.is_some_and(|v| v >= 6.0));
        let mut telemetry = Vec::new();
        record_planar(&mut telemetry, &probe, future)?;
        let telemetry = String::from_utf8(telemetry)?;
        assert!(
            telemetry.contains("G\tR3\t1\tR4\t0\t7.964061"),
            "{telemetry}"
        );
        assert_eq!(sim, original_sim);
        assert_eq!(motor, original_motor);
        // R2 control: forecast full-speed continuation while A is in swing.
        // L4 must fail in the future, not move an anchor or commit a tick.
        let mut walk_sim = sim.clone();
        let mut walk_motor = motor.clone();
        let mut walk_sample = current;
        for _ in 25..33 {
            let f = walk_motor.step(&mut walk_sim, request)?;
            walk_sample = probe.sample(&f, Some(&walk_sample.frame))?;
            assert!(walk_sample.errors.is_empty(), "{:?}", walk_sample.errors);
        }
        assert_eq!(walk_sim.turn_entry().active_group.as_deref(), Some("A"));
        let before_sim = walk_sim.clone();
        let before_motor = walk_motor.clone();
        let forecast = preview_branch(
            &probe,
            &walk_sim,
            &walk_motor,
            &walk_sample.frame,
            PreviewMode::Swing {
                intent: request,
                remaining: 100,
            },
        );
        let (future_tick, reason) = forecast
            .failure
            .as_ref()
            .ok_or("missing L4 forecast rejection")?;
        assert!(
            *future_tick > 33 && *future_tick <= 47,
            "{future_tick}: {reason}"
        );
        assert!(
            reason.contains("L4") && reason.contains("bounded IK"),
            "{reason}"
        );
        assert_eq!(walk_sim, before_sim);
        assert_eq!(walk_motor, before_motor);
        let trial_probe = Probe {
            trial: TRIALS[4],
            ..probe
        };
        let (calibrated, _) = trial_probe.simulation()?;
        assert_eq!(calibrated.gait.groups[0].name, "B");
        assert!(calibrated.legs.iter().all(|leg| {
            let expected = if leg.config.group == "B" {
                12.0_f64
            } else {
                18.0_f64
            };
            leg.config.step_threshold.to_bits() == expected.to_bits()
        }));
        assert_eq!(template.loaded().gait.gait.groups[0].name, "A");
        // Strengthen only the TEST's reach limit: R1 shows the candidate at
        // tick 25 has >17 u, but its real Stop branch drops below 16 u.
        // This ensures checking the candidate alone cannot pass the test.
        let strict = Probe {
            limits: AuditLimits {
                min_reach: 16.0,
                ..limits
            },
            ..probe
        };
        let initial = strict.sample(&planar, None)?;
        assert!(initial.errors.is_empty(), "{:?}", initial.errors);
        let failure = preview_stop(&strict, &sim, &motor, &initial.frame);
        let (tick, error) = failure
            .failure
            .as_ref()
            .ok_or("unsafe future tail accepted")?;
        assert!(*tick > 25 && *tick < 60, "{tick}: {error}");
        assert!(
            error.contains("bounded IK") || error.contains("reach"),
            "{error}"
        );
        assert_eq!(sim, original_sim);
        assert_eq!(motor, original_motor);
        let mut trace = Vec::new();
        record_rejected_preview(
            &strict,
            &mut trace,
            &planar,
            &initial,
            motor.phase(),
            request,
            &failure,
        )?;
        let trace = String::from_utf8(trace)?;
        assert!(trace.starts_with("H\tstop-tail\t25\n"));
        assert!(trace.contains(&format!("F\t{tick}\trejected\t")));
        assert!(trace.contains("S\tPREDICTED_REJECTION\t"));
        Ok(())
    }
}
