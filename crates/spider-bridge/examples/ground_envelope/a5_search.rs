//! H4 A5: deterministic offline (mu+lambda)-ES on distance-phase cycles.
//! The radial/planar search is a ranking heuristic, never a certificate.
//! The unchanged A2b/A4 auditor certifies the shortlisted exact trajectories.
use super::*;
use serde::{Deserialize, Serialize};
#[path = "a6_library.rs"]
mod a6;
use spider_core::brake_reach::{BodyPath, ReachModel};
use spider_core::speed_governor::screen_contacts;
use std::time::Instant;

const N: usize = 27;
const MIN_CYCLES: u64 = 5;
const MAX_TICKS: u64 = 3000;
const PLAN_RESERVE: f64 = 10.0;
const DEFAULT_SEED: u64 = 0xA5_2026_1212;

#[derive(Clone, Copy)]
struct Settings {
    population: usize,
    generations: usize,
    audit: usize,
    threads: usize,
    seed: u64,
}

fn env_usize(name: &str, default: usize, min: usize, max: usize) -> Result<usize> {
    let value = match std::env::var(name) {
        Ok(value) => value.parse()?,
        Err(std::env::VarError::NotPresent) => default,
        Err(error) => return Err(error.into()),
    };
    if !(min..=max).contains(&value) {
        return Err(format!("{name} must be in {min}..={max}").into());
    }
    Ok(value)
}

impl Settings {
    fn load() -> Result<Self> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        Ok(Self {
            population: env_usize("ARANHAPET_H4_A5_POPULATION", 24, 4, 256)?,
            generations: env_usize("ARANHAPET_H4_A5_GENERATIONS", 16, 1, 10000)?,
            audit: env_usize("ARANHAPET_H4_A5_AUDIT", 4, 1, 64)?,
            threads: env_usize("ARANHAPET_H4_A5_THREADS", threads.min(32), 1, 128)?,
            seed: match std::env::var("ARANHAPET_H4_A5_SEED") {
                Ok(value) => value.parse()?,
                Err(std::env::VarError::NotPresent) => DEFAULT_SEED,
                Err(error) => return Err(error.into()),
            },
        })
    }
}

// SplitMix64: no OS randomness, no shared RNG, no scheduling-dependent draws.
struct Random(u64);
impl Random {
    fn uniform(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        ((z >> 12) as f64 + 0.5) / 4503599627370496.0
    }

    fn normal(&mut self) -> f64 {
        (-2.0 * self.uniform().ln()).sqrt() * (std::f64::consts::TAU * self.uniform()).cos()
    }
}

fn stable_seed(seed: u64, label: &str) -> u64 {
    label
        .bytes()
        .fold(seed, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

// Zero is the reference hypothesis; negative and positive directions have
// independent bounds. Decode cannot relax an anatomical or audit limit.
fn around(g: f64, center: f64, lo: f64, hi: f64) -> f64 {
    center
        + if g < 0.0 {
            g * (center - lo)
        } else {
            g * (hi - center)
        }
}

fn decode(genes: &[f64; N], stroke: f64, beta: f64, curve: f64) -> A5Tuning {
    let duty_factor = around(genes[2], beta, 0.50, 0.86);
    A5Tuning {
        stroke_cap_u: stroke * around(genes[0], 1.0, 0.45, 1.35),
        cycle_scale: around(genes[1], 1.0, 0.75, 1.25),
        duty_factor,
        home_x_bl: std::array::from_fn(|i| genes[3 + i] * 0.035),
        home_out_bl: std::array::from_fn(|i| genes[7 + i] * 0.035),
        curve_ratio: std::array::from_fn(|i| around(genes[11 + i], curve, -0.25, 0.25)),
        height_scale: std::array::from_fn(|i| around(genes[15 + i], 1.0, 0.5, 1.0)),
        lift_offsets: std::array::from_fn(|i| genes[19 + i].abs() * (duty_factor - 0.5).min(0.09)),
        duration_scale: std::array::from_fn(|i| around(genes[23 + i], 1.0, 0.75, 1.25)),
    }
}

// Keep the historical wolf search; enable the same anatomical ranking,
// lane seeds and diverse shortlist for all species in the sprint experiment.
fn wolf_spatial(probe: &Probe<'_>, speed: f64) -> bool {
    probe.a5_speed.is_some()
        && (probe.rig.scientific_name.starts_with("Trochosa ")
            || std::env::var_os("ARANHAPET_H4_A5_SPRINT").is_some()
            || std::env::var_os("ARANHAPET_H4_A6_R3").is_some())
        && (speed / probe.rig.body_length_u > 0.1
            || std::env::var_os("ARANHAPET_H4_A6_R3").is_some())
}

fn fast_wolf_sprint(probe: &Probe<'_>, speed: f64) -> bool {
    std::env::var_os("ARANHAPET_H4_A5_SPRINT").is_some()
        && probe.rig.scientific_name.starts_with("Trochosa ")
        && speed / probe.rig.body_length_u > 10.0 + EPS
}

fn decode_trial(
    base: &Probe<'_>,
    genes: &[f64; N],
    stroke: f64,
    beta: f64,
    speed: f64,
) -> A5Tuning {
    let fast_wolf = fast_wolf_sprint(base, speed);
    let curve = if fast_wolf {
        0.0
    } else {
        base.stride.curve_ratio
    };
    let mut tune = decode(genes, stroke, beta, curve);
    if fast_wolf {
        // At the top rung, search shorter as well as longer distance clocks.
        // Keep the existing [0.5, 0.86] duty and non-overlap contract.
        tune.cycle_scale = around(genes[1], 1.0, 0.65, 1.40);
    }
    if wolf_spatial(base, speed) {
        // Adjacent feet need independent lanes. These are neutral contact
        // offsets, NOT changes to roots, segment lengths or capsule radii.
        tune.home_x_bl = std::array::from_fn(|i| genes[3 + i] * 0.07);
        tune.home_out_bl = std::array::from_fn(|i| genes[7 + i] * 0.07);
    }
    tune
}

// Structured probes of shorter cycles, staggered lateral lanes, and
// front/rear separation. The remaining jobs use ordinary ES mutations.
fn wolf_seed(index: usize) -> [f64; N] {
    let mut genes = [0.0; N];
    let pattern = index % 4;
    genes[0] = [-0.55, -0.30, -0.10, -0.45][index / 4 % 4];
    genes[1] = [-0.40, 0.0, 0.20, -0.20][index / 4 % 4];
    genes[2] = -0.25;
    let (longitudinal, lateral) = match pattern {
        0 => ([0.65, 0.10, -0.10, -0.65], [-0.2, 0.8, -0.2, 0.5]),
        1 => ([0.65, 0.30, -0.30, -0.65], [0.5, -0.2, 0.8, -0.2]),
        2 => ([0.75, -0.1, 0.1, -0.75], [-0.3, 0.9, -0.5, 0.4]),
        _ => ([0.3, 0.6, -0.6, -0.3], [0.4, 0.8, -0.4, 0.0]),
    };
    genes[3..7].copy_from_slice(&longitudinal);
    genes[7..11].copy_from_slice(&lateral);
    // For the nominal inward curve (-0.25), +0.5 decodes to straight.
    genes[11..15].fill(0.5);
    genes[15..19].fill(-0.25);
    genes[19..23].copy_from_slice(&[0.0, 0.2, 0.0, 0.15]);
    genes
}

fn tuned<'a>(mut base: Probe<'a>, tune: A5Tuning, speed: f64) -> Probe<'a> {
    if fast_wolf_sprint(&base, speed) {
        // At 13.8 BL/s the extra three-tick lift reserve consumes 28.29 u.
        // Launch synchronously and plan support at touchdown instead.
        base.stride.phase_ticks = 0;
        base.window_policy.steady_touchdown = true;
    }
    let mut variant = paced(
        Probe {
            window_policy: walk_windows::Policy {
                stroke_cap_u: Some(tune.stroke_cap_u),
                steady_touchdown: base.window_policy.steady_touchdown,
            },
            a5: Some(tune),
            ..base
        },
        tune.stroke_cap_u,
        speed,
        true,
    );
    if let Some(cadence) = &mut variant.cadence {
        cadence.planning_reach = Some(PLAN_RESERVE);
    }
    variant
}

fn leg_index(name: &str) -> Result<usize> {
    let bytes = name.as_bytes();
    if bytes.len() != 2 || !matches!(bytes[0], b'L' | b'R') || !(b'1'..=b'4').contains(&bytes[1]) {
        return Err(format!("unknown A5 leg {name}").into());
    }
    Ok(usize::from(bytes[1] - b'1') + if bytes[0] == b'R' { 4 } else { 0 })
}

#[derive(Clone, Copy)]
struct CycleFrame {
    tick: u64,
    body: Vec3,
    tilt: Vec3,
    speed: f64,
    omega: f64,
    stance: [bool; 8],
    feet: [Vec3; 8],
    joints: [[Vec3; 8]; 8],
}

impl CycleFrame {
    fn empty(tick: u64, body: Vec3, yaw: f64, speed: f64, omega: f64) -> Self {
        Self {
            tick,
            body,
            tilt: Vec3::new(0.0, 0.0, yaw),
            speed,
            omega,
            stance: [false; 8],
            feet: [Vec3::ZERO; 8],
            joints: [[Vec3::ZERO; 8]; 8],
        }
    }

    fn planar(frame: &FrameReport, height: f64) -> Result<Self> {
        let mut result = Self::empty(
            frame.tick,
            Vec3::from_xy(frame.body.pos, height),
            frame.body.heading,
            frame.body.vel,
            frame.body.omega,
        );
        let mut seen = [false; 8];
        for leg in &frame.legs {
            let i = leg_index(&leg.name)?;
            if seen[i] {
                return Err("duplicate planar leg".into());
            }
            seen[i] = true;
            result.stance[i] = leg.stance;
            let foot = Vec3::from_xy(leg.foot_world, leg.swing_height);
            result.feet[i] = foot;
            // Reduced proxy only; the final score uses the eight real joints.
            result.joints[i] = [
                Vec3::from_xy(leg.hip_world, height),
                Vec3::from_xy(leg.joint_world, height * 0.5),
                foot,
                foot,
                foot,
                foot,
                foot,
                foot,
            ];
        }
        if seen.iter().any(|x| !x) {
            return Err("incomplete planar frame".into());
        }
        Ok(result)
    }

    fn group_active(&self, a: bool) -> bool {
        self.stance.iter().enumerate().any(|(i, &stance)| {
            let belongs_a = matches!(i, 0 | 2 | 5 | 7);
            belongs_a == a && !stance
        })
    }
}

#[derive(Clone, Copy)]
struct Endpoint {
    frame: CycleFrame,
    before: CycleFrame,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Metrics {
    steady_ticks: u64,
    min_complete_cycles: u64,
    cycle_bl: f64,
    min_leg_cycle_bl: f64,
    cycle_cv: f64,
    duty_factor: f64,
    all_stance_fraction: f64,
    longest_gap_ticks: u64,
    repeated_groups: u64,
    overlap_ticks: u64,
    half_cycle_imbalance: f64,
    mean_foot_closure_bl: f64,
    mean_joint_closure_bl: f64,
    max_joint_closure_bl: f64,
    mean_joint_velocity_error_bl_tick: f64,
    contact_mismatch_fraction: f64,
    mean_pose_error: f64,
}

struct CycleTracker {
    previous: Option<CycleFrame>,
    touchdown: [Option<Endpoint>; 8],
    counts: [u64; 8],
    travel: [f64; 8],
    travel_sq: f64,
    cycles: u64,
    ticks: u64,
    contact_ticks: u64,
    all_stance: u64,
    gap: u64,
    max_gap: u64,
    previous_group: Option<(bool, u64)>,
    half_sum: [f64; 2],
    half_count: [u64; 2],
    repeated_groups: u64,
    overlap_ticks: u64,
    foot_error: f64,
    joint_error: f64,
    max_joint_error: f64,
    velocity_error: f64,
    contact_error: f64,
    pose_error: f64,
}

impl Default for CycleTracker {
    fn default() -> Self {
        Self {
            previous: None,
            touchdown: [None; 8],
            counts: [0; 8],
            travel: [0.0; 8],
            travel_sq: 0.0,
            cycles: 0,
            ticks: 0,
            contact_ticks: 0,
            all_stance: 0,
            gap: 0,
            max_gap: 0,
            previous_group: None,
            half_sum: [0.0; 2],
            half_count: [0; 2],
            repeated_groups: 0,
            overlap_ticks: 0,
            foot_error: 0.0,
            joint_error: 0.0,
            max_joint_error: 0.0,
            velocity_error: 0.0,
            contact_error: 0.0,
            pose_error: 0.0,
        }
    }
}

impl CycleTracker {
    fn observe(&mut self, frame: CycleFrame, bl: f64) -> Result<()> {
        if !frame.body.is_finite()
            || !frame.tilt.is_finite()
            || !frame.speed.is_finite()
            || !frame.omega.is_finite()
            || frame.feet.iter().any(|v| !v.is_finite())
            || frame.joints.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("nonfinite cycle frame".into());
        }
        self.ticks += 1;
        let contacts = frame.stance.iter().filter(|&&x| x).count() as u64;
        self.contact_ticks += contacts;
        if contacts == 8 {
            self.all_stance += 1;
            self.gap += 1;
            self.max_gap = self.max_gap.max(self.gap);
        } else {
            self.gap = 0;
        }
        self.overlap_ticks += u64::from(frame.group_active(true) && frame.group_active(false));
        if let Some(previous) = self.previous {
            if frame.tick != previous.tick + 1 {
                return Err("non-contiguous steady cycle window".into());
            }
            for group in [true, false] {
                if frame.group_active(group) && !previous.group_active(group) {
                    if let Some((last, tick)) = self.previous_group {
                        if last == group {
                            self.repeated_groups += 1;
                        } else {
                            let index = usize::from(!last);
                            self.half_sum[index] += (frame.tick - tick) as f64;
                            self.half_count[index] += 1;
                        }
                    }
                    self.previous_group = Some((group, frame.tick));
                }
            }
            for i in 0..8 {
                if !previous.stance[i] && frame.stance[i] {
                    let now = Endpoint {
                        frame,
                        before: previous,
                    };
                    if let Some(old) = self.touchdown[i] {
                        self.compare(i, old, now, bl);
                    }
                    self.touchdown[i] = Some(now);
                }
            }
        }
        self.previous = Some(frame);
        Ok(())
    }

    fn compare(&mut self, i: usize, old: Endpoint, new: Endpoint, bl: f64) {
        let a = old.frame;
        let b = new.frame;
        // Only translation is removed: real height, heading, attitude and
        // velocity changes remain errors, as in the A4 diagnostic.
        let dx = Vec3::from_xy(b.body.xy() - a.body.xy(), 0.0);
        let travel = dx.len() / bl;
        self.counts[i] += 1;
        self.travel[i] += travel;
        self.travel_sq += travel * travel;
        self.cycles += 1;
        let mut foot: f64 = 0.0;
        let mut joint: f64 = 0.0;
        let mut velocity: f64 = 0.0;
        let mut mismatch = 0;
        for j in 0..8 {
            mismatch += u64::from(a.stance[j] != b.stance[j]);
            foot = foot.max(a.feet[j].dist(b.feet[j] - dx) / bl);
            for k in 0..8 {
                let p = a.joints[j][k];
                let q = b.joints[j][k];
                joint = joint.max(p.dist(q - dx) / bl);
                let va = p - old.before.joints[j][k];
                let vb = q - new.before.joints[j][k];
                velocity = velocity.max(va.dist(vb) / bl);
            }
        }
        self.foot_error += foot;
        self.joint_error += joint;
        self.max_joint_error = self.max_joint_error.max(joint);
        self.velocity_error += velocity;
        self.contact_error += mismatch as f64 / 8.0;
        let yaw = b.tilt.z - a.tilt.z;
        self.pose_error += (b.body.z - a.body.z).abs() / bl
            + (b.tilt.x - a.tilt.x).abs()
            + (b.tilt.y - a.tilt.y).abs()
            + yaw.sin().atan2(yaw.cos()).abs()
            + (b.speed - a.speed).abs() * DT / bl
            + (b.omega - a.omega).abs() * DT;
    }

    fn finish(&self) -> Option<Metrics> {
        if self.cycles == 0 || self.ticks == 0 || self.counts.contains(&0) {
            return None;
        }
        let cycles = self.cycles as f64;
        let ticks = self.ticks as f64;
        let mean = self.travel.iter().sum::<f64>() / cycles;
        if mean <= EPS {
            return None;
        }
        let min_leg = self
            .travel
            .iter()
            .zip(self.counts)
            .map(|(sum, n)| sum / n as f64)
            .fold(f64::INFINITY, f64::min);
        let imbalance = if self.half_count.contains(&0) {
            1.0
        } else {
            let a = self.half_sum[0] / self.half_count[0] as f64;
            let b = self.half_sum[1] / self.half_count[1] as f64;
            (a - b).abs() / (a + b).max(EPS)
        };
        Some(Metrics {
            steady_ticks: self.ticks,
            min_complete_cycles: self.counts.iter().copied().min().unwrap_or(0),
            cycle_bl: mean,
            min_leg_cycle_bl: min_leg,
            cycle_cv: (self.travel_sq / cycles - mean * mean).max(0.0).sqrt() / mean,
            duty_factor: self.contact_ticks as f64 / (8.0 * ticks),
            all_stance_fraction: self.all_stance as f64 / ticks,
            longest_gap_ticks: self.max_gap,
            repeated_groups: self.repeated_groups,
            overlap_ticks: self.overlap_ticks,
            half_cycle_imbalance: imbalance,
            mean_foot_closure_bl: self.foot_error / cycles,
            mean_joint_closure_bl: self.joint_error / cycles,
            max_joint_closure_bl: self.max_joint_error,
            mean_joint_velocity_error_bl_tick: self.velocity_error / cycles,
            contact_mismatch_fraction: self.contact_error / cycles,
            mean_pose_error: self.pose_error / cycles,
        })
    }
}

// Lower is better. The weights are engineering hypotheses, not biological
// data. Pace is fixed; minimum cycles and the baseline stride floor prevent
// a zero-motion or arbitrarily tiny-step solution from being selected.
fn objective(m: Metrics, speed_bl: f64) -> f64 {
    let gap_cycles = m.longest_gap_ticks as f64 * DT * speed_bl / m.cycle_bl.max(EPS);
    3.0 * m.mean_joint_closure_bl
        + m.max_joint_closure_bl
        + m.mean_foot_closure_bl
        + m.mean_joint_velocity_error_bl_tick
        + m.contact_mismatch_fraction
        + m.mean_pose_error
        + 0.6 * m.all_stance_fraction
        + 0.3 * gap_cycles
        + 0.3 * m.cycle_cv
        + 0.4 * m.half_cycle_imbalance
        - 0.35 * m.cycle_bl
}

fn sufficient(m: Metrics) -> bool {
    m.min_complete_cycles >= MIN_CYCLES
        && m.repeated_groups == 0
        && m.overlap_ticks == 0
        && m.cycle_bl > EPS
}

fn windows_and_clock(
    probe: &Probe<'_>,
    speed: f64,
) -> Result<(
    Simulation,
    MotorController,
    f64,
    spider_core::walk_phase::WalkPhaseConfig,
)> {
    let (mut sim, motor) = probe.simulation()?;
    let plan = probe
        .walk_plan(
            &sim,
            MotorIntent::Walk {
                v: speed,
                omega: 0.0,
            },
        )?
        .ok_or("missing A5 walk plan")?;
    let stroke = plan.stroke_u();
    let clock = probe
        .distance_phase(stroke)
        .ok_or("A5 requires A4 distance phase")?;
    plan.apply(&mut sim)?;
    sim.enable_walk_phase(clock)?;
    Ok((sim, motor, stroke, clock))
}

fn horizons(probe: &Probe<'_>, speed: f64, cycle: f64) -> (u64, u64) {
    let acceleration = (speed / (probe.accel * DT)).ceil() as u64;
    let cycle_ticks = (cycle / (speed * DT)).ceil() as u64;
    // Two cycles of warmup, then enough for >=5 measured complete
    // cycles, including the first touchdown used as the origin.
    let warmup = acceleration + 2 * cycle_ticks;
    let clock_scale = u64::from(CLOCK_HZ / 60);
    let measured = warmup + 8 * cycle_ticks + 20 * clock_scale;
    // From rest, a linear ramp loses at most half its ramp duration in
    // commanded travel. Two ramp durations guarantee the existing 75%
    // motion gate without relying on extra travel during braking.
    let minimum = if std::env::var_os("ARANHAPET_H4_A5_SPRINT").is_some() {
        480_u64.max(2 * acceleration + 2)
    } else {
        480
    };
    let ticks = measured.max(minimum).min(MAX_TICKS * clock_scale);
    (warmup, ticks)
}

// The planar closure objective cannot distinguish two motions whose
// contact schedules are identical but whose anatomical capsules collide.
// This sampled screen is a ranking term only. It uses the same spatial
// auditor as certification, on unedited nominal motion and Stop branches.
// A2b can repair an invalid nominal branch, so do not hard-reject on this
// score. Every admitted trajectory still goes through certify().
#[derive(Clone, Copy, Default)]
struct SpatialRank {
    frames: u64,
    bad: u64,
    min_gap: Option<f64>,
    worst_deficit: f64,
    sum_deficit: f64,
}

impl SpatialRank {
    fn observe_values(&mut self, gap: f64, deficit: f64, invalid: bool) {
        self.frames += 1;
        self.bad += u64::from(invalid);
        minimum(&mut self.min_gap, gap);
        self.worst_deficit = self.worst_deficit.max(deficit);
        self.sum_deficit += deficit;
    }

    fn observe(&mut self, sample: &Sample, limits: AuditLimits) {
        let gap = sample
            .frame
            .min_capsule_clearance
            .unwrap_or(-limits.min_gap);
        let reach = sample.frame.min_reach_margin.unwrap_or(0.0);
        let body_gap = sample.body_gap.unwrap_or(-limits.min_gap);
        let deficit = (limits.min_gap - gap).max(0.0)
            + (limits.min_reach - reach).max(0.0)
            + (-body_gap).max(0.0);
        self.observe_values(gap, deficit, !sample.errors.is_empty());
    }

    fn motor_failure(&mut self, limits: AuditLimits) {
        self.observe_values(-limits.min_gap, 2.0 * limits.min_gap, true);
    }

    fn penalty(self, hard_gap: f64) -> f64 {
        if self.frames == 0 {
            return 0.0;
        }
        let n = self.frames as f64;
        // Prefer a 2 u planning buffer; the physical gate remains 6 u.
        12.0 * self.bad as f64 / n
            + 0.8 * self.worst_deficit
            + 0.2 * self.sum_deficit / n
            + 0.12 * (hard_gap + 2.0 - self.min_gap.unwrap_or(-hard_gap)).max(0.0)
    }
}

fn sample_nominal_stop(
    probe: &Probe<'_>,
    sim: &Simulation,
    motor: &MotorController,
    first: &Frame3D,
    rank: &mut SpatialRank,
) -> Result<()> {
    let mut sim = sim.clone();
    let mut motor = motor.clone();
    let mut previous = first.clone();
    // Use the actual independent deceleration. Include touchdown after
    // zero body speed, not just the five braking intervals.
    let brake_ticks = (sim.body.vel.abs() / (sim.body_limits.deceleration() * DT)).ceil();
    let swing_ticks = (sim.gait.swing_dur_max / DT).ceil();
    let clock_scale = f64::from(CLOCK_HZ / 60);
    let horizon = (brake_ticks + 2.0 * swing_ticks + 4.0 * clock_scale)
        .clamp(1.0, 90.0 * clock_scale) as usize;
    for _ in 0..horizon {
        if sim.rest_ready() {
            break;
        }
        let frame = match motor.step(&mut sim, MotorIntent::Stop) {
            Ok(frame) => frame,
            Err(_) => {
                rank.motor_failure(probe.limits);
                break;
            }
        };
        let sample = probe.sample(&frame, Some(&previous))?;
        rank.observe(&sample, probe.limits);
        previous = sample.frame;
        // This is only a rank, not the A2b full repaired Stop certificate.
        if !sample.errors.is_empty() {
            break;
        }
    }
    Ok(())
}

#[derive(Clone)]
struct Screen {
    rank: f64,
    metrics: Option<Metrics>,
    reach: f64,
    stop_reach: f64,
    ticks: u64,
    reason: String,
    spatial: SpatialRank,
    spatial_stop: SpatialRank,
}

impl Screen {
    fn rejected(tick: u64, horizon: u64, reason: String) -> Self {
        Self {
            rank: 1.0e6 + 1.0e4 * (1.0 - tick as f64 / horizon.max(1) as f64),
            metrics: None,
            reach: -1.0e6,
            stop_reach: -1.0e6,
            ticks: tick,
            reason,
            spatial: SpatialRank::default(),
            spatial_stop: SpatialRank::default(),
        }
    }
}

fn screen(probe: &Probe<'_>, speed: f64) -> Result<Screen> {
    let (mut sim, mut motor, _, clock) = windows_and_clock(probe, speed)?;
    let (warmup, ticks) = horizons(probe, speed, clock.cycle_u);
    if warmup >= ticks {
        return Ok(Screen::rejected(
            0,
            ticks,
            "not enough cycles in horizon".into(),
        ));
    }
    let angle = (3.5 * probe.body_motion).to_radians();
    let models = sim
        .legs
        .iter()
        .map(|leg| {
            let rig = probe
                .rig
                .legs
                .iter()
                .find(|r| r.name == leg.config.name)
                .ok_or("missing A5 reach model leg")?;
            let root_motion = 2.0 * rig.root.len() * (angle * 0.5).sin();
            let bob = probe.body_motion * probe.rig.body_length_u * 0.01;
            ReachModel::new(rig.root, probe.rig.height, rig.anatomy, root_motion, bob)
                .map_err(Into::into)
        })
        .collect::<Result<Vec<_>>>()?;
    let intent = MotorIntent::Walk {
        v: speed,
        omega: 0.0,
    };
    let mut tracker = CycleTracker::default();
    let mut spatial = SpatialRank::default();
    let mut spatial_stop = SpatialRank::default();
    // Score startup plus three steady cycles. This covers the actual
    // early collision (ticks 49–91), not just a settled limit cycle.
    let sample_end = if wolf_spatial(probe, speed) {
        let period = (clock.cycle_u / (speed * DT)).ceil() as u64;
        ticks.min(warmup + 3 * period + 12)
    } else {
        0
    };
    let spatial_probe = if sample_end > 0 {
        Some(runway(*probe, speed, ticks)?)
    } else {
        None
    };
    let mut previous_spatial = None;
    if let Some(audit) = &spatial_probe {
        let initial = sim.initial_frame()?;
        let sample = audit.sample(&initial, None)?;
        if !sample.errors.is_empty() {
            return Ok(Screen::rejected(
                0,
                ticks,
                format!("invalid initial spatial pose: {:?}", sample.errors),
            ));
        }
        spatial.observe(&sample, audit.limits);
        previous_spatial = Some(sample.frame);
    }
    let mut stop_roots = 0;
    let mut reach = f64::INFINITY;
    let mut stop_reach = f64::INFINITY;
    let mut nominal_support_misses = 0_u64;
    let mut prior_group = None;
    for i in 0..ticks {
        let frame = match motor.step(&mut sim, intent) {
            Ok(frame) => frame,
            Err(error) => return Ok(Screen::rejected(i, ticks, error)),
        };
        if !frame.violations.is_empty() || frame.tick != i + 1 {
            return Ok(Screen::rejected(
                i,
                ticks,
                format!("proxy {:?}", frame.violations),
            ));
        }
        for (leg, model) in sim.legs.iter().zip(&models) {
            let pose = frame
                .legs
                .iter()
                .find(|p| p.name == leg.config.name)
                .ok_or("missing A5 planar pose")?;
            let foot = Vec3::from_xy(pose.foot_world, pose.swing_height);
            reach = reach.min(model.conservative_margin(frame.body, foot));
        }
        if let Some(audit) = spatial_probe.as_ref().filter(|_| frame.tick <= sample_end) {
            let sample = audit.sample(&frame, previous_spatial.as_ref())?;
            spatial.observe(&sample, audit.limits);
            // Bounded additional Stop samples. Early roots with close
            // contacts are particularly informative for this species.
            let close = sample
                .frame
                .min_capsule_clearance
                .is_some_and(|gap| gap < audit.limits.min_gap + 4.0);
            let interval = (sample_end / 12).max(8);
            if stop_roots < 16
                && sample.errors.is_empty()
                && (frame.tick.is_multiple_of(interval) || (close && frame.tick.is_multiple_of(8)))
            {
                sample_nominal_stop(audit, &sim, &motor, &sample.frame, &mut spatial_stop)?;
                stop_roots += 1;
            }
            previous_spatial = Some(sample.frame);
        }
        let nominal_com = frame.body.pos + probe.rig.com.rotate(frame.body.heading);
        if !point_in_convex_polygon(nominal_com, &frame.support_hull, EPS) {
            nominal_support_misses += 1;
        }
        // Event lookahead + inexpensive body-only Stop projection. These
        // are ranking signals: A2b may repair a nominally deficient contact.
        if frame.active_group != prior_group {
            let estimate = screen_contacts(
                &sim,
                &models,
                speed,
                PLAN_RESERVE.max(probe.limits.min_reach),
                probe.limits.min_reach,
            )?;
            if estimate.minimum_conservative_margin.is_finite() {
                reach = reach.min(estimate.minimum_conservative_margin);
            }
            prior_group.clone_from(&frame.active_group);
        }
        if i.is_multiple_of(4) {
            let path = BodyPath::stop(frame.body, sim.body_limits, DT)?;
            for (leg, model) in sim.legs.iter().zip(&models) {
                if leg.has_contact() {
                    let forecast = spider_core::brake_reach::remaining_travel(
                        *model,
                        Vec3::from_xy(leg.foot_world(), 0.0),
                        &path,
                        PLAN_RESERVE,
                        true,
                    );
                    stop_reach = stop_reach.min(forecast.minimum_margin_u);
                }
            }
        }
        if frame.tick > warmup {
            if (frame.body.vel - speed).abs() > 0.05 * speed {
                return Ok(Screen::rejected(
                    i,
                    ticks,
                    "not tracking fixed speed".into(),
                ));
            }
            tracker.observe(
                CycleFrame::planar(&frame, probe.rig.height)?,
                probe.rig.body_length_u,
            )?;
        }
    }
    let Some(metrics) = tracker.finish().filter(|m| sufficient(*m)) else {
        return Ok(Screen::rejected(
            ticks,
            ticks,
            "incomplete/irregular proxy cycles".into(),
        ));
    };
    let deficit = (PLAN_RESERVE - reach).max(0.0);
    let stop_deficit = (PLAN_RESERVE - stop_reach).max(0.0);
    let rank = objective(metrics, speed / probe.rig.body_length_u)
        + 0.08 * deficit
        + 0.04 * stop_deficit
        + 4.0 * nominal_support_misses as f64 / ticks as f64
        + spatial.penalty(probe.limits.min_gap)
        + 0.55 * spatial_stop.penalty(probe.limits.min_gap);
    if !rank.is_finite() || !reach.is_finite() || !stop_reach.is_finite() {
        return Err("nonfinite proxy rank".into());
    }
    Ok(Screen {
        rank,
        metrics: Some(metrics),
        reach,
        stop_reach,
        ticks,
        reason: "SHORTLIST_ELIGIBLE".into(),
        spatial,
        spatial_stop,
    })
}

#[derive(Clone)]
struct Trial {
    id: usize,
    genes: [f64; N],
    tune: A5Tuning,
    screen: Screen,
}

fn evaluate_population(
    base: Probe<'_>,
    speed: f64,
    stroke: f64,
    beta: f64,
    jobs: &[(usize, [f64; N])],
    threads: usize,
) -> Result<Vec<Trial>> {
    let chunk_size = jobs.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in jobs.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                chunk
                    .iter()
                    .map(|&(id, genes)| {
                        let tune = decode_trial(&base, &genes, stroke, beta, speed);
                        let variant = tuned(base, tune, speed);
                        let screen = screen(&variant, speed)
                            .unwrap_or_else(|error| Screen::rejected(0, 1, error.to_string()));
                        Trial {
                            id,
                            genes,
                            tune,
                            screen,
                        }
                    })
                    .collect::<Vec<_>>()
            }));
        }
        let mut evaluated = Vec::with_capacity(jobs.len());
        for handle in handles {
            evaluated.extend(handle.join().map_err(|_| "A5 search worker panicked")?);
        }
        // Scope returns all chunks in submission order, not completion order.
        Ok(evaluated)
    })
}

fn trial_order(a: &Trial, b: &Trial) -> std::cmp::Ordering {
    a.screen
        .rank
        .total_cmp(&b.screen.rank)
        .then(a.id.cmp(&b.id))
}

fn gene_distance(a: &[f64; N], b: &[f64; N]) -> f64 {
    (a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>() / N as f64).sqrt()
}

// Keep different contact geometry in the elite and shortlist. Near ties
// in proxy closure must not spend every 3D certification on one family.
fn diverse(mut trials: Vec<Trial>, count: usize) -> Vec<Trial> {
    trials.sort_by(trial_order);
    let mut selected: Vec<Trial> = Vec::new();
    let mut deferred = Vec::new();
    for trial in trials {
        if selected.len() >= count {
            break;
        }
        if selected
            .iter()
            .all(|old| gene_distance(&old.genes, &trial.genes) >= 0.10)
        {
            selected.push(trial);
        } else {
            deferred.push(trial);
        }
    }
    for trial in deferred {
        if selected.len() >= count {
            break;
        }
        if selected
            .iter()
            .all(|old| gene_distance(&old.genes, &trial.genes) > 1e-9)
        {
            selected.push(trial);
        }
    }
    selected.sort_by(trial_order);
    selected
}

#[allow(clippy::too_many_arguments)] // local search configuration
fn search(
    base: Probe<'_>,
    speed: f64,
    stroke: f64,
    beta: f64,
    settings: Settings,
    seed: u64,
    directory: &Path,
    stride_floor: f64,
) -> Result<Vec<Trial>> {
    let wolf = wolf_spatial(&base, speed);
    let mut rng = Random(seed);
    let mut elite = Vec::<Trial>::new();
    let mut finalists = Vec::<Trial>::new();
    let mut sigma = 0.30_f64;
    let mut next_id = 0_usize;
    let mu = (settings.population / 4).max(2);
    let mut report = BufWriter::new(File::create(directory.join("proxy-search.tsv"))?);
    writeln!(report, "generation\tid\trank\teligible\tproxy_ticks\tmin_cycles\tcycle_bl\tall_stance_fraction\tclosure_bl\tmin_reach_bound_u\tmin_stop_bound_u\tspatial_frames\tspatial_bad_frames\tspatial_min_gap_u\tstop_frames\tstop_bad_frames\tstop_min_gap_u\tsigma\tgenes\treason")?;
    let start = Instant::now();
    for generation in 0..settings.generations {
        let jobs = (0..settings.population)
            .map(|j| {
                let genes = if generation == 0 && j == 0 {
                    [0.0; N]
                } else if wolf && generation == 0 && j <= 16 {
                    let mut genes = wolf_seed(j - 1);
                    if fast_wolf_sprint(&base, speed) {
                        // Preserve the structured contact lanes; vary the
                        // distance clock while probing synchronous low arcs.
                        genes[0] = [-0.35, 0.0, 0.35, 0.65][(j - 1) / 4];
                        genes[1] = [-0.45, -0.15, 0.15, 0.45][(j - 1) % 4];
                        genes[2] = -1.0;
                        genes[11..15].fill(0.0);
                        genes[15..19].fill(-0.75);
                        genes[19..23].fill(0.0);
                        genes[23..27].fill(-0.5);
                    }
                    genes
                } else if generation == 0 && j <= 12 {
                    // Axis probes first: timing, stroke, and bilateral offsets.
                    // Do not begin by disturbing all 27 coordinates at once.
                    let mut genes = [0.0; N];
                    let k = (j - 1) / 2;
                    let value = if j.is_multiple_of(2) { -0.55 } else { 0.55 };
                    if k < 3 {
                        genes[k] = value;
                    } else {
                        let start = 3 + (k - 3) * 4;
                        genes[start..start + 4].fill(value);
                    }
                    genes
                } else if j % 8 == 7 {
                    std::array::from_fn(|_| 2.0 * rng.uniform() - 1.0)
                } else {
                    let parent = elite
                        .get(j % elite.len().max(1))
                        .map_or([0.0; N], |e| e.genes);
                    std::array::from_fn(|k| {
                        if rng.uniform() < 0.40 {
                            (parent[k] + sigma * rng.normal()).clamp(-1.0, 1.0)
                        } else {
                            parent[k]
                        }
                    })
                };
                let id = next_id;
                next_id += 1;
                (id, genes)
            })
            .collect::<Vec<_>>();
        let old_rank = elite.first().map_or(f64::INFINITY, |e| e.screen.rank);
        let mut evaluated =
            evaluate_population(base, speed, stroke, beta, &jobs, settings.threads)?;
        for trial in &mut evaluated {
            if let Some(metrics) = trial.screen.metrics {
                trial.screen.rank += 5.0 * (stride_floor - metrics.min_leg_cycle_bl).max(0.0)
                    / stride_floor.max(0.05);
            }
        }
        for trial in &evaluated {
            let s = &trial.screen;
            writeln!(
                report,
                "{generation}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{sigma}\t{:?}\t{}",
                trial.id,
                s.rank,
                s.metrics.is_some(),
                s.ticks,
                s.metrics.map_or(0, |m| m.min_complete_cycles),
                opt(s.metrics.map(|m| m.cycle_bl)),
                opt(s.metrics.map(|m| m.all_stance_fraction)),
                opt(s.metrics.map(|m| m.mean_joint_closure_bl)),
                s.reach,
                s.stop_reach,
                s.spatial.frames,
                s.spatial.bad,
                opt(s.spatial.min_gap),
                s.spatial_stop.frames,
                s.spatial_stop.bad,
                opt(s.spatial_stop.min_gap),
                trial.genes,
                clean(&s.reason)
            )?;
        }
        finalists.extend(
            evaluated
                .iter()
                .filter(|t| t.screen.metrics.is_some())
                .cloned(),
        );
        finalists.sort_by(trial_order);
        finalists.dedup_by(|a, b| {
            a.genes
                .iter()
                .zip(&b.genes)
                .all(|(x, y)| (x - y).abs() <= 1e-12)
        });
        if wolf {
            finalists = diverse(finalists, settings.audit * 4);
        } else {
            finalists.truncate(settings.audit * 4);
        }
        elite.extend(evaluated);
        if wolf {
            elite = diverse(elite, mu);
        } else {
            elite.sort_by(trial_order);
            elite.truncate(mu);
        }
        if elite
            .first()
            .is_some_and(|best| best.screen.rank + EPS < old_rank)
        {
            sigma = (sigma * 1.04).min(0.65);
        } else {
            sigma = (sigma * 0.91).max(0.06);
        }
        report.flush()?;
        eprintln!(
            "A5 {} {:.4} BL/s gen {}/{} proxy eligible={} best={} elapsed_s={:.2}",
            base.rig.scientific_name,
            speed / base.rig.body_length_u,
            generation + 1,
            settings.generations,
            finalists.len(),
            elite[0].screen.rank,
            start.elapsed().as_secs_f64()
        );
    }
    fs::write(
        directory.join("proxy-throughput.txt"),
        format!(
            "evaluations={next_id}\nelapsed_s={}\nthreads={}\nseed={seed}\n",
            start.elapsed().as_secs_f64(),
            settings.threads,
        ),
    )?;
    if wolf {
        finalists = diverse(finalists, settings.audit);
    } else {
        finalists.truncate(settings.audit);
    }
    Ok(finalists)
}

// Parse the actual accepted spatial trace, not the planar proxy score.
// F/T/L layout is the existing research_motion_probe replay protocol.
fn parse_vec(fields: &[&str], at: usize) -> Result<Vec3> {
    Ok(Vec3::new(
        fields.get(at).ok_or("missing x")?.parse()?,
        fields.get(at + 1).ok_or("missing y")?.parse()?,
        fields.get(at + 2).ok_or("missing z")?.parse()?,
    ))
}

fn flush_frame(
    pending: &mut Option<CycleFrame>,
    seen: &[bool; 8],
    has_pose: bool,
    tracker: &mut CycleTracker,
    bl: f64,
) -> Result<()> {
    if let Some(frame) = pending.take() {
        if seen.iter().any(|s| !s) || !has_pose {
            return Err("incomplete spatial cycle frame".into());
        }
        tracker.observe(frame, bl)?;
    }
    Ok(())
}

fn spatial_metrics(path: &Path, warmup: u64, ticks: u64, speed: f64, bl: f64) -> Result<Metrics> {
    use std::io::BufRead;
    let mut tracker = CycleTracker::default();
    let mut pending = None;
    let mut seen = [false; 8];
    let mut has_pose = false;
    let mut passed = false;
    for line in std::io::BufReader::new(File::open(path)?).lines() {
        let line = line?;
        if passed && !line.trim().is_empty() {
            return Err("data after terminal spatial status".into());
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("F") => {
                flush_frame(&mut pending, &seen, has_pose, &mut tracker, bl)?;
                seen = [false; 8];
                has_pose = false;
                if fields.len() < 15 || fields[2] != "ok" {
                    return Err("rejected frame in spatial certificate".into());
                }
                let tick: u64 = fields[1].parse()?;
                if tick > warmup && tick <= ticks {
                    let actual: f64 = fields[7].parse()?;
                    if !fields[13].starts_with("Walk") || (actual - speed).abs() > 0.05 * speed {
                        return Err("steady spatial trace not tracking requested speed".into());
                    }
                    pending = Some(CycleFrame::empty(
                        tick,
                        Vec3::new(fields[4].parse()?, fields[5].parse()?, 0.0),
                        fields[6].parse()?,
                        actual,
                        fields[8].parse()?,
                    ));
                }
            }
            Some("T") => {
                if let Some(frame) = &mut pending {
                    if has_pose {
                        return Err("duplicate spatial pose".into());
                    }
                    let pose = parse_vec(&fields, 1)?;
                    frame.body.z = pose.x;
                    frame.tilt.x = pose.y;
                    frame.tilt.y = pose.z;
                    has_pose = true;
                }
            }
            Some("L") => {
                if let Some(frame) = &mut pending {
                    if fields.len() < 34 || fields[3] != "1" {
                        return Err("invalid spatial cycle leg".into());
                    }
                    let i = leg_index(fields[1])?;
                    if seen[i] {
                        return Err("duplicate spatial cycle leg".into());
                    }
                    seen[i] = true;
                    frame.stance[i] = match fields[2] {
                        "0" => false,
                        "1" => true,
                        _ => return Err("invalid contact bit".into()),
                    };
                    frame.feet[i] = parse_vec(&fields, 4)?;
                    for (j, joint) in frame.joints[i].iter_mut().enumerate() {
                        *joint = parse_vec(&fields, 10 + j * 3)?;
                    }
                }
            }
            Some("S") => {
                if passed || fields.get(1) != Some(&"PASS") {
                    return Err("spatial trace has no unique passing terminal status".into());
                }
                flush_frame(&mut pending, &seen, has_pose, &mut tracker, bl)?;
                passed = true;
            }
            _ => {}
        }
    }
    if !passed || tracker.ticks != ticks.saturating_sub(warmup) {
        return Err("incomplete steady spatial trace".into());
    }
    tracker
        .finish()
        .ok_or_else(|| "no complete spatial cycles".into())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Preset {
    schema: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    speed_profile: Option<A5SpeedProfile>,
    source_commit: String,
    species: String,
    pace: String,
    candidate: String,
    seed: u64,
    speed_bl_s: f64,
    speed_u_s: f64,
    accel_u_s2: f64,
    decel_u_s2: f64,
    requested_stroke_cap_u: Option<f64>,
    planned_stroke_u: f64,
    cycle_u: f64,
    duty_factor: f64,
    lift_offsets: [f64; 8],
    tuning: Option<A5Tuning>,
    planning_reach_u: f64,
    hard_reach_u: f64,
    hard_gap_u: f64,
    stride_id: String,
    gait_trial_id: String,
    threshold_a: f64,
    threshold_b: f64,
    lookahead: Option<f64>,
    extra_threshold: f64,
    curve_ratio: f64,
    swing_max_s: f64,
    swing_k: f64,
    phase_ticks: u32,
    phase_start: bool,
    first_b: bool,
    steady_touchdown: bool,
    body_motion: f64,
    warmup_ticks: u64,
    walk_ticks: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Certified {
    preset: Preset,
    metrics: Metrics,
    objective: f64,
    minimum_reach_u: f64,
    minimum_preview_reach_u: f64,
}

fn write_ron<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    fs::write(
        path,
        ron::ser::to_string_pretty(value, ron::ser::PrettyConfig::default())?,
    )?;
    Ok(())
}

fn runway(probe: Probe<'_>, speed: f64, ticks: u64) -> Result<Probe<'_>> {
    let screen = probe.world.screen();
    let envelope = probe.world.envelope();
    let end = speed * DT * (ticks + MAX_STOP_TICKS as u64 + RECOVERY_TICKS) as f64
        + 2.0 * envelope.margin()
        + 100.0;
    let world = ContinuousWorld::new(
        Rect::new(screen.min, Vec2::new(screen.max.x.max(end), screen.max.y))?,
        envelope,
    )?;
    Ok(Probe { world, ..probe })
}

fn certify(
    variant: Probe<'_>,
    directory: &Path,
    pace: &str,
    label: &str,
    speed: f64,
    seed: u64,
) -> Result<Option<Certified>> {
    fs::create_dir_all(directory)?;
    let (sim, _, stroke, phase) = match windows_and_clock(&variant, speed) {
        Ok(result) => result,
        Err(error) => {
            fs::write(directory.join("rejected.txt"), format!("plan: {error}\n"))?;
            return Ok(None);
        }
    };
    let (warmup, ticks) = horizons(&variant, speed, phase.cycle_u);
    if warmup >= ticks {
        fs::write(directory.join("rejected.txt"), "insufficient horizon\n")?;
        return Ok(None);
    }
    let cadence = variant.cadence.ok_or("A5 requires cadence")?;
    let preset = Preset {
        // Schema 3 is isolated from the legacy 60 Hz A6 library.
        // Its clock/rate provenance is recorded by the experiment runner.
        schema: if CLOCK_HZ != 60 {
            3
        } else if variant.a5_speed.is_some() {
            2
        } else {
            1
        },
        speed_profile: variant.a5_speed,
        source_commit: std::env::var("ARANHAPET_H4_A5_REVISION")
            .unwrap_or_else(|_| "UNRECORDED".into()),
        species: variant.rig.scientific_name.clone(),
        pace: pace.into(),
        candidate: label.into(),
        seed,
        speed_bl_s: speed / variant.rig.body_length_u,
        speed_u_s: speed,
        accel_u_s2: sim.body_limits.max_accel,
        decel_u_s2: sim.body_limits.deceleration(),
        requested_stroke_cap_u: variant.window_policy.stroke_cap_u,
        planned_stroke_u: stroke,
        cycle_u: phase.cycle_u,
        duty_factor: phase.duty_factor,
        lift_offsets: phase.lift_offsets,
        tuning: variant.a5,
        planning_reach_u: cadence
            .planning_reach
            .unwrap_or(variant.limits.min_reach)
            .max(variant.limits.min_reach),
        hard_reach_u: variant.limits.min_reach,
        hard_gap_u: variant.limits.min_gap,
        stride_id: variant.stride.id.into(),
        gait_trial_id: variant.trial.id.into(),
        threshold_a: variant.trial.threshold_a,
        threshold_b: variant.trial.threshold_b,
        lookahead: variant.stride.lookahead,
        extra_threshold: variant.stride.extra_threshold,
        curve_ratio: variant.stride.curve_ratio,
        swing_max_s: sim.gait.swing_dur_max,
        swing_k: cadence.swing_k,
        phase_ticks: variant.stride.phase_ticks,
        phase_start: cadence.phase_start,
        first_b: variant.trial.first_b,
        steady_touchdown: variant.window_policy.steady_touchdown,
        body_motion: variant.body_motion,
        warmup_ticks: warmup,
        walk_ticks: ticks,
    };
    write_ron(&directory.join("preset.ron"), &preset)?;
    let variant = runway(variant, speed, ticks)?;
    let scenario = Scenario {
        ticks,
        ..walk("walk", speed)
    };
    let case = run_case(&variant, directory, scenario, None)?;
    let Some(evidence) = case.evidence else {
        fs::write(
            directory.join("rejected.txt"),
            "spatial gate failed; see walk.tsv\n",
        )?;
        return Ok(None);
    };
    if !case.stroke_u.is_some_and(|s| (s - stroke).abs() <= 1e-6) {
        return Err("A5 planned/audited stroke mismatch".into());
    }
    // BodyPath bounds a single allocation to 4096 ticks. Long, low-speed
    // high-rate certifications can exceed that without any physical fault.
    // Integrate consecutive blocks without resetting velocity or position.
    let mut body = sim.body;
    let mut travel_u = 0.0;
    let mut remaining = ticks;
    while remaining > 0 {
        let count = remaining.min(4096);
        let path = BodyPath::command(body, sim.body_limits, DT, speed, 0.0, count as usize)?;
        travel_u += path.travel_u();
        body = path.last();
        remaining -= count;
    }
    let stop_path = BodyPath::stop(body, sim.body_limits, DT)?;
    let expected_bl = (travel_u + stop_path.travel_u()) / variant.rig.body_length_u;
    if (evidence.motion.travel_bl - expected_bl).abs() > 1e-6 {
        fs::write(
            directory.join("rejected.txt"),
            "body travel differs from exact integrator\n",
        )?;
        return Ok(None);
    }
    let metrics = match spatial_metrics(
        &directory.join("walk.tsv"),
        warmup,
        ticks,
        speed,
        variant.rig.body_length_u,
    ) {
        Ok(m) if sufficient(m) => m,
        Ok(m) => {
            write_ron(&directory.join("insufficient-cycles.ron"), &m)?;
            fs::write(
                directory.join("rejected.txt"),
                "insufficient cycles or nonalternating contacts\n",
            )?;
            return Ok(None);
        }
        Err(error) => {
            fs::write(
                directory.join("rejected.txt"),
                format!("cycle measurement: {error}\n"),
            )?;
            return Ok(None);
        }
    };
    let Some(real) = evidence.min_reach else {
        return Err("missing certified real reach".into());
    };
    let Some(preview) = evidence.min_preview_reach else {
        return Err("missing certified preview reach".into());
    };
    if real < variant.limits.min_reach || preview < variant.limits.min_reach {
        return Err("auditor reported PASS below its hard reach gate".into());
    }
    let certified = Certified {
        objective: objective(metrics, preset.speed_bl_s),
        preset,
        metrics,
        minimum_reach_u: real,
        minimum_preview_reach_u: preview,
    };
    write_ron(&directory.join("certified.ron"), &certified)?;
    Ok(Some(certified))
}

fn certify_logged(
    variant: Probe<'_>,
    directory: &Path,
    pace: &str,
    label: &str,
    speed: f64,
    seed: u64,
) -> Result<Option<Certified>> {
    let started = Instant::now();
    eprintln!("A5 audit START {} {label}", directory.display());
    let result = certify(variant, directory, pace, label, speed, seed);
    let elapsed = started.elapsed().as_secs_f64();
    let status = match &result {
        Ok(Some(_)) => "PASS",
        Ok(None) => "FAIL",
        Err(_) => "ERROR",
    };
    eprintln!(
        "A5 audit END {} {label} {status} elapsed_s={elapsed:.3}",
        directory.display()
    );
    fs::write(
        directory.join("audit-time.txt"),
        format!("status={status}\nelapsed_s={elapsed}\n"),
    )?;
    result
}

#[allow(clippy::too_many_arguments)] // immutable coordinates of independent audits
fn certify_shortlist(
    base: Probe<'_>,
    directory: &Path,
    pace: &str,
    speed: f64,
    seed: u64,
    shortlist: &[Trial],
    threads: usize,
) -> Result<Vec<Option<Certified>>> {
    let started = Instant::now();
    let workers = threads.min(shortlist.len()).max(1);
    let chunk_size = shortlist.len().div_ceil(workers).max(1);
    let results = std::thread::scope(|scope| -> Result<Vec<Option<Certified>>> {
        let mut handles = Vec::new();
        for chunk in shortlist.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                chunk
                    .iter()
                    .map(|candidate| {
                        let label = format!("candidate-{:06}", candidate.id);
                        let variant = tuned(base, candidate.tune, speed);
                        certify_logged(variant, &directory.join(&label), pace, &label, speed, seed)
                            .map_err(|error| error.to_string())
                    })
                    .collect::<std::result::Result<Vec<_>, String>>()
            }));
        }
        let mut results = Vec::with_capacity(shortlist.len());
        // Join in submission order; the original deterministic selection
        // loop still resolves ties exactly as before.
        for handle in handles {
            results.extend(handle.join().map_err(|_| "A5 audit worker panicked")??);
        }
        Ok(results)
    })?;
    fs::write(
        directory.join("audit-throughput.txt"),
        format!(
            "candidates={}\nworkers={}\nwall_s={}\n",
            shortlist.len(),
            shortlist.len().div_ceil(chunk_size),
            started.elapsed().as_secs_f64()
        ),
    )?;
    Ok(results)
}

fn better(candidate: &Certified, baseline: &Certified, retention: f64) -> bool {
    let c = candidate.metrics;
    let b = baseline.metrics;
    c.min_leg_cycle_bl + EPS >= retention * b.min_leg_cycle_bl
        && c.mean_joint_closure_bl <= b.mean_joint_closure_bl * 1.10 + 0.002
        && c.all_stance_fraction <= b.all_stance_fraction + 0.03
        && candidate.objective + 1e-6 < baseline.objective
}

fn baseline_profile<'a>(
    probe: Probe<'a>,
    name: &str,
    stroke: f64,
    speed: f64,
    short: bool,
    fast: bool,
) -> Probe<'a> {
    let mut base = probe;
    if fast {
        base.window_policy = walk_windows::Policy {
            stroke_cap_u: (name != SPECIES[0]).then_some(stroke),
            steady_touchdown: name == SPECIES[0] || short,
        };
    }
    if short {
        base.stride.phase_ticks = 0;
        base.stride.curve_ratio = 0.0;
        let gait = &base.template.loaded().gait.gait;
        base.stride.swing_max = Some(0.18_f64.clamp(
            base.a5_speed.map_or(gait.swing_dur_min, |p| p.swing_min_s),
            base.stride.swing_max.unwrap_or(gait.swing_dur_max),
        ));
    }
    paced(base, stroke, speed, true)
}

#[allow(clippy::too_many_arguments)] // fixed experiment coordinates, not a public API
fn optimize_pace(
    probe: Probe<'_>,
    directory: &Path,
    name: &str,
    pace: &str,
    speed: f64,
    reference_stroke: f64,
    settings: Settings,
    report: &mut impl Write,
) -> Result<Option<Certified>> {
    fs::create_dir_all(directory)?;
    rig_metadata(directory, probe.rig)?;
    let seed = stable_seed(settings.seed, &format!("{name}/{pace}"));
    let fast = pace == "run";
    let nominal = baseline_profile(probe, name, reference_stroke, speed, false, fast);
    let mut base = nominal;
    let mut baseline = None;
    let mut first_plannable = None;
    let mut base_label = "reference";
    // Requalify rather than assume the old A4 sample is valid at Creep,
    // a longer horizon, or a changed braking setting. At the fastest wolf
    // point, try the zero-delay touchdown-aware variant first.
    let variants = if fast_wolf_sprint(&probe, speed) {
        [true, false]
    } else {
        [false, true]
    };
    for short in variants {
        let label = if short {
            "reference-short"
        } else {
            "reference"
        };
        let variant = baseline_profile(probe, name, reference_stroke, speed, short, fast);
        if let Some(certified) =
            certify_logged(variant, &directory.join(label), pace, label, speed, seed)?
        {
            base = variant;
            base_label = label;
            baseline = Some(certified);
            break;
        }
        if first_plannable.is_none() && planned(&variant, speed).is_ok() {
            first_plannable = Some((variant, label));
        }
    }
    let base_reason = if baseline.is_some() {
        "certified"
    } else if let Some((variant, label)) = first_plannable {
        base = variant;
        base_label = label;
        "plannable"
    } else {
        // Keep the nominal search as a last resort when neither can plan.
        "nominal_unplannable"
    };
    fs::write(
        directory.join("search-base.txt"),
        format!(
            "reference={base_label}\nreason={base_reason}\nphase_ticks={}\n",
            base.stride.phase_ticks,
        ),
    )?;
    let stroke = match planned(&base, speed) {
        Ok(plan) => plan.stroke_u(),
        Err(_) => reference_stroke,
    };
    let beta = if fast_wolf_sprint(&base, speed) {
        0.55
    } else if name == SPECIES[2] {
        0.70
    } else {
        0.60
    };
    // Faster cadence can require a shorter stroke. This is a separate
    // speed-calibration experiment, never a changed historical A5 gate.
    let retention = if probe.a5_speed.is_some() && pace != "creep" {
        0.75
    } else {
        0.95
    };
    let stride_floor = baseline
        .as_ref()
        .map_or(0.60 * reference_stroke / probe.rig.body_length_u, |b| {
            retention * b.metrics.min_leg_cycle_bl
        });
    let shortlist = search(
        base,
        speed,
        stroke,
        beta,
        settings,
        seed,
        directory,
        stride_floor,
    )?;
    let mut audit = BufWriter::new(File::create(directory.join("audit.tsv"))?);
    writeln!(
        audit,
        "candidate\tproxy_rank\tspatial_score\tspatial_status\tselection_eligible"
    )?;
    let mut best = baseline.clone();
    let threads = if CLOCK_HZ != 60 { settings.threads } else { 1 };
    let results = certify_shortlist(base, directory, pace, speed, seed, &shortlist, threads)?;
    for (candidate, result) in shortlist.into_iter().zip(results) {
        let label = format!("candidate-{:06}", candidate.id);
        let eligible = result.as_ref().is_some_and(|c| {
            c.metrics.min_leg_cycle_bl + EPS >= stride_floor
                && baseline
                    .as_ref()
                    .is_none_or(|reference| better(c, reference, retention))
        });
        writeln!(
            audit,
            "{label}\t{}\t{}\t{}\t{eligible}",
            candidate.screen.rank,
            opt(result.as_ref().map(|c| c.objective)),
            if result.is_some() { "PASS" } else { "FAIL" }
        )?;
        audit.flush()?;
        if eligible {
            if let Some(certified) = result {
                if best
                    .as_ref()
                    .is_none_or(|old| certified.objective < old.objective)
                {
                    best = Some(certified);
                }
            }
        }
    }
    let status = match (&best, &baseline) {
        (None, _) => "NO_CERTIFIED_POINT",
        (Some(_), None) => "NEW_CERTIFIED_POINT",
        (Some(a), Some(b)) if a.preset.candidate != b.preset.candidate => "IMPROVED",
        _ => "REFERENCE_RETAINED",
    };
    if let Some(selected) = &best {
        write_ron(&directory.join("selected.ron"), selected)?;
        fs::write(directory.join("selected.txt"), &selected.preset.candidate)?;
        // Keep raw evidence of all attempts. This alias enables the usual
        // replay tooling and is never an alternate simulation.
        copy_case(
            &directory.join(&selected.preset.candidate),
            directory,
            "walk",
        )?;
        rig_metadata(directory, probe.rig)?;
    } else {
        fs::write(directory.join("selected.txt"), "REVIEW_REQUIRED")?;
    }
    writeln!(
        report,
        "{pace}\t{}\t{status}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        speed / probe.rig.body_length_u,
        best.as_ref().map_or("-", |b| b.preset.candidate.as_str()),
        opt(baseline.as_ref().map(|b| b.objective)),
        opt(best.as_ref().map(|b| b.objective)),
        opt(best.as_ref().map(|b| b.metrics.cycle_bl)),
        opt(best.as_ref().map(|b| b.metrics.all_stance_fraction)),
        opt(best.as_ref().map(|b| b.metrics.mean_joint_closure_bl)),
        best.as_ref().map_or(0, |b| b.metrics.min_complete_cycles),
        opt(best.as_ref().map(|b| b.minimum_preview_reach_u))
    )?;
    report.flush()?;
    Ok(best)
}

/// Conservative engineering targets, not measured species maxima. Try in
/// strictly descending order; a derated point never certifies the target.
fn speed_ladder(name: &str, pace: &str) -> Result<&'static [f64]> {
    match (name, pace) {
        ("phidippus_regius", "creep") => Ok(&[0.09]),
        ("phidippus_regius", "walk") => Ok(&[0.54, 0.45, 0.36]),
        ("phidippus_regius", "run") => Ok(&[2.40, 1.80, 1.35]),
        ("trochosa_ruricola", "creep") => Ok(&[0.09]),
        ("trochosa_ruricola", "walk") => Ok(&[0.75, 0.60, 0.45]),
        ("trochosa_ruricola", "run") => Ok(&[3.00, 2.44, 1.80, 1.50, 1.35]),
        ("latrodectus_occidentalis", "creep") => Ok(&[0.06]),
        ("latrodectus_occidentalis", "walk") => Ok(&[0.36, 0.30, 0.24]),
        ("latrodectus_occidentalis", "run") => Ok(&[1.50, 1.125, 0.90]),
        _ => Err("unknown speed-calibration species/pace".into()),
    }
}

fn speed_profile(probe: &Probe<'_>) -> Result<Option<A5SpeedProfile>> {
    let factor = match std::env::var("ARANHAPET_H4_A5_SPEED_PROFILE") {
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Ok(value) if value == "strict" => 1.0,
        Ok(value) if value == "expanded" => 2.0,
        _ => return Err("A5 speed profile must be strict or expanded".into()),
    };
    let gait = &probe.template.loaded().gait.gait;
    Ok(Some(A5SpeedProfile {
        rate_factor: factor,
        // Four 60 Hz intervals minimum. Never shrink anatomy, reach, gap,
        // angles or support gates. Rate ceilings are explicit hypotheses.
        swing_min_s: gait.swing_dur_min.min(4.0 * DT),
        max_foot_speed_u_s: gait.max_foot_speed * factor,
        max_segment_rate_deg_s: probe.limits.max_segment_rate_deg_s * factor,
    }))
}

#[allow(clippy::too_many_arguments)]
fn optimize_speed_ladder(
    mut base: Probe<'_>,
    out: &Path,
    name: &str,
    pace: &str,
    stroke: f64,
    settings: Settings,
    profile: A5SpeedProfile,
    decel: f64,
    report: &mut impl Write,
    attempts: &mut impl Write,
) -> Result<Option<Certified>> {
    base.a5_speed = Some(profile);
    base.limits.max_segment_rate_deg_s = profile.max_segment_rate_deg_s;
    base.decel = Some(decel);
    let speeds = speed_ladder(name, pace)?;
    let target = speeds[0];
    let canonical = out.join("stride-calibration").join(pace);
    for (index, &speed_bl) in speeds.iter().enumerate() {
        let relative = format!("speed-attempts/{pace}/speed-{index:02}");
        let path = out.join(&relative);
        let mut row = Vec::new();
        let point = optimize_pace(
            base,
            &path,
            name,
            pace,
            speed_bl * base.rig.body_length_u,
            stroke,
            settings,
            &mut row,
        )?;
        let publish = point.is_some() || index + 1 == speeds.len();
        let published_path = if publish {
            fs::rename(&path, &canonical)?;
            report.write_all(&row)?;
            report.flush()?;
            format!("stride-calibration/{pace}")
        } else {
            relative
        };
        writeln!(
            attempts,
            "{pace}\t{target}\t{speed_bl}\t{}\t{published_path}",
            if point.is_some() {
                "CERTIFIED"
            } else {
                "REJECTED"
            },
        )?;
        attempts.flush()?;
        if publish {
            return Ok(point);
        }
    }
    Err("empty speed ladder".into())
}

#[path = "a5_ascending.rs"]
mod ascending;
#[path = "a5_sprint.rs"]
mod sprint;

pub(super) fn advance(
    probe: &Probe<'_>,
    out: &Path,
    name: &str,
    scenarios: &[Scenario],
    run_speed: f64,
) -> Result<bool> {
    if std::env::var_os("ARANHAPET_H4_A4").is_none()
        || std::env::var_os("ARANHAPET_H4_A2B").is_none()
        || std::env::var_os("ARANHAPET_H4_A02").is_none()
    {
        return Err("A5 requires A02, A2B and A4".into());
    }
    if std::env::var_os("ARANHAPET_H4_A5_SPRINT").is_some() {
        return sprint::run(probe, out, name, scenarios);
    }
    if std::env::var_os("ARANHAPET_H4_A5_ASCENDING").is_some() {
        if name != SPECIES[0] {
            return Ok(true);
        }
        return ascending::ascending_run(probe, out, name, scenarios);
    }
    // The targeted runner copies and verifies previous certificates for
    // the other two species; no optimizer or changed profile runs there.
    if std::env::var_os("ARANHAPET_H4_A5_WOLF_ONLY").is_some() && name != SPECIES[1] {
        return Ok(true);
    }
    let settings = Settings::load()?;
    let (low, high, _) = endpoints(probe, name)?;
    let MotorIntent::Walk { v: creep, .. } = scenarios[1].intent else {
        return Err("missing Creep speed".into());
    };
    let MotorIntent::Walk { v: walk_speed, .. } = scenarios[2].intent else {
        return Err("missing Walk speed".into());
    };
    let low_stroke = planned(&low, creep)?.stroke_u();
    let high_stroke = planned(&high, walk_speed)?.stroke_u();
    let directory = out.join("stride-calibration");
    fs::create_dir_all(&directory)?;
    let mut report = BufWriter::new(File::create(out.join("a5-points.tsv"))?);
    writeln!(report, "pace\trequested_bl_s\tstatus\tselected\tbaseline_score\tselected_score\tcycle_bl\tall_stance_fraction\tmean_joint_closure_bl\tmin_complete_cycles\tmin_preview_reach_u")?;
    let speed_calibration = speed_profile(probe)?;
    let mut study = if let Some(profile) = speed_calibration {
        let brake_ticks = env_usize("ARANHAPET_H4_BRAKE_TICKS", 5, 1, 60)?;
        let target_run = speed_ladder(name, "run")?[0] * probe.rig.body_length_u;
        let decel = target_run / (brake_ticks as f64 * DT);
        fs::write(
            out.join("a5-speed-profile.txt"),
            format!(
                "rate_factor={}\nswing_min_s={}\nmax_foot_speed_u_s={}\nmax_segment_rate_deg_s={}\nbrake_ticks={brake_ticks}\ndecel_u_s2={decel}\n",
                profile.rate_factor, profile.swing_min_s, profile.max_foot_speed_u_s,
                profile.max_segment_rate_deg_s,
            ),
        )?;
        let mut file = BufWriter::new(File::create(out.join("a5-speed-attempts.tsv"))?);
        writeln!(file, "pace\ttarget_bl_s\tattempt_bl_s\tstatus\tpath")?;
        Some((profile, decel, file))
    } else {
        None
    };
    let mut selected = Vec::new();
    for (pace, speed, base, stroke) in [
        ("creep", creep, low, low_stroke),
        ("walk", walk_speed, high, high_stroke),
        ("run", run_speed, high, high_stroke),
    ] {
        let point = if let Some((profile, decel, attempts)) = &mut study {
            optimize_speed_ladder(
                base,
                out,
                name,
                pace,
                stroke,
                settings,
                *profile,
                *decel,
                &mut report,
                attempts,
            )?
        } else {
            optimize_pace(
                base,
                &directory.join(pace),
                name,
                pace,
                speed,
                stroke,
                settings,
                &mut report,
            )?
        };
        if let Some(point) = point {
            selected.push(point);
        }
    }
    // These are offline sampled points, not a production library or a
    // proof of interpolation. A6 must independently certify transitions.
    write_ron(&out.join("a5-selected.ron"), &selected)?;
    let mut legacy_summary = BufWriter::new(File::create(directory.join("summary.tsv"))?);
    writeln!(legacy_summary, "case\tstatus\tspeed_bl_s\tplanned_stroke_u\tmean_stride_bl\tmin_reach_u\tpreview_reach_u\ttarget_yaw_deg\tactual_yaw_deg")?;
    for point in &selected {
        writeln!(
            legacy_summary,
            "{}\tPASS\t{}\t{}\t{}\t{}\t{}\t-\t-",
            point.preset.pace,
            point.preset.speed_bl_s,
            point.preset.planned_stroke_u,
            point.metrics.cycle_bl,
            point.minimum_reach_u,
            point.minimum_preview_reach_u
        )?;
    }
    legacy_summary.flush()?;
    let preferred = selected
        .iter()
        .rev()
        .find(|p| p.preset.pace == "run")
        .or_else(|| selected.last());
    if let Some(point) = preferred {
        copy_case(&directory.join(&point.preset.pace), out, "walk")?;
        fs::write(directory.join("selected.txt"), &point.preset.pace)?;
    } else {
        fs::write(directory.join("selected.txt"), "REVIEW_REQUIRED")?;
    }
    fs::write(out.join("a5-summary.txt"), format!(
        "species={name}\ncertified_points={}\nrequired_points=3\nseed={}\nalgorithm=mu_plus_lambda_es\ninterpolation_certified=false\nproduction_admitted=false\n",
        selected.len(), settings.seed,
    ))?;
    Ok(selected.len() == 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a5_wolf_spatial_rank_penalizes_overlap_and_close_contacts() {
        let mut safe = SpatialRank::default();
        safe.observe_values(10.0, 0.0, false);
        let mut close = SpatialRank::default();
        close.observe_values(5.8, 0.2, true);
        let mut overlap = SpatialRank::default();
        overlap.observe_values(-2.183, 8.183, true);
        assert!(safe.penalty(6.0) < close.penalty(6.0));
        assert!(close.penalty(6.0) < overlap.penalty(6.0));
    }

    #[test]
    fn a5_wolf_seed_lanes_are_bounded_and_diverse() {
        for i in 0..16 {
            let genes = wolf_seed(i);
            assert!(genes.iter().all(|v| (-1.0..=1.0).contains(v)));
            assert!(gene_distance(&genes, &wolf_seed((i + 1) % 16)) > 0.1);
        }
    }

    #[test]
    fn a5_speed_ladders_are_strict_and_keep_improvement_floor() {
        for (name, walk_old, run_old) in [
            ("phidippus_regius", 0.27, 0.90),
            ("trochosa_ruricola", 0.27, 1.22),
            ("latrodectus_occidentalis", 0.18, 0.45),
        ] {
            let walk = speed_ladder(name, "walk").expect("walk ladder");
            let run = speed_ladder(name, "run").expect("run ladder");
            assert!(walk.windows(2).all(|p| p[0] > p[1]));
            assert!(run.windows(2).all(|p| p[0] > p[1]));
            assert!(walk.iter().all(|&v| v > walk_old));
            assert!(run.iter().all(|&v| v > run_old && v > walk[0]));
        }
    }

    #[test]
    fn a5_decode_respects_phase_and_shape_bounds() {
        let mut rng = Random(23);
        for _ in 0..1000 {
            let genes = std::array::from_fn(|_| 2.0 * rng.uniform() - 1.0);
            let t = decode(&genes, 40.0, 0.6, -0.25);
            assert!((0.5..=0.86).contains(&t.duty_factor));
            assert!(t
                .lift_offsets
                .iter()
                .all(|&x| x >= 0.0 && x <= t.duty_factor - 0.5));
            assert!(t.curve_ratio.iter().all(|x| (-0.25..=0.25).contains(x)));
            assert!(t.height_scale.iter().all(|x| (0.5..=1.0).contains(x)));
            assert!(t.duration_scale.iter().all(|x| (0.75..=1.25).contains(x)));
            assert!(t.stroke_cap_u > 0.0);
        }
    }

    #[test]
    fn a5_seed_and_candidates_are_repeatable() {
        let mut a = Random(stable_seed(5, "species/run"));
        let mut b = Random(stable_seed(5, "species/run"));
        for _ in 0..128 {
            assert_eq!(a.normal().to_bits(), b.normal().to_bits());
        }
    }

    #[test]
    fn a5_cycle_closure_removes_only_xy_translation() {
        let mut tracker = CycleTracker::default();
        let before = CycleFrame::empty(0, Vec3::ZERO, 0.0, 60.0, 0.0);
        let mut a = before;
        a.tick = 1;
        let mut b = a;
        b.tick = 11;
        b.body.x = 10.0;
        b.feet.fill(Vec3::new(10.0, 0.0, 0.0));
        b.joints.fill([Vec3::new(10.0, 0.0, 0.0); 8]);
        let mut previous = b;
        previous.tick = 10;
        tracker.compare(
            0,
            Endpoint { frame: a, before },
            Endpoint {
                frame: b,
                before: previous,
            },
            100.0,
        );
        assert!(tracker.joint_error.abs() < EPS);
        assert!(tracker.velocity_error.abs() < EPS);
        assert!((tracker.travel[0] - 0.1).abs() < EPS);
        b.body.z = 3.0;
        b.joints[0][0].z = 2.0;
        tracker.compare(
            0,
            Endpoint { frame: a, before },
            Endpoint {
                frame: b,
                before: previous,
            },
            100.0,
        );
        assert!((tracker.max_joint_error - 0.02).abs() < EPS);
        assert!(tracker.pose_error > 0.0);
    }

    #[test]
    fn a5_cycle_gate_rejects_missing_legs_and_short_trace() {
        let mut tracker = CycleTracker {
            cycles: 1,
            ticks: 20,
            ..CycleTracker::default()
        };
        tracker.counts[0] = 1;
        tracker.travel[0] = 0.2;
        assert!(tracker.finish().is_none());
    }
}

/// A6 deliberately loads the frozen A5 winners instead of running evolution again.
pub(super) fn advance_library(probe: &Probe<'_>, out: &Path, name: &str) -> Result<bool> {
    a6::advance(probe, out, name)
}
