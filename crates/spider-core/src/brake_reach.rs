//! Body-only reach prediction and research-only emergency contact planning.
//! Radial reach is necessary, not sufficient for a spatially safe motion.
//! The 3D auditor must still certify every actual and speculative frame.
use crate::{
    biomechanics::Anatomy,
    geometry::{convex_hull, point_in_convex_polygon},
    invariants::check_transition_cooldown,
    vec3::Vec3,
    Body, BodyLimits, Leg, LegMode, Simulation, Vec2,
};

const EPS: f64 = 1e-9;
const MAX_PATH_TICKS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReachModel {
    root: Vec3,
    height: f64,
    root_motion: f64,
    bob: f64,
    proximal: f64,
    distal: f64,
    offset: f64,
    tip: f64,
}

impl ReachModel {
    /// Match the reduced-chain IK, including coxa/trochanter and angled tarsus.
    /// root_motion bounds the norm of the root displacement due to pitch/roll;
    /// bob bounds additional vertical translation. All distances are canonical u.
    pub fn new(
        root: Vec3,
        height: f64,
        anatomy: Anatomy,
        root_motion: f64,
        bob: f64,
    ) -> Result<Self, String> {
        if !root.is_finite()
            || ![height, root_motion, bob].iter().all(|v| v.is_finite())
            || height <= 0.0
            || root_motion < 0.0
            || bob < 0.0
            || !anatomy.validate()
        {
            return Err("invalid reach model".into());
        }
        let l = anatomy.lengths;
        let effective =
            |a: f64, b: f64, bend: f64| (a * a + b * b + 2.0 * a * b * bend.cos()).sqrt();
        let tip = l[6] * std::f64::consts::FRAC_1_SQRT_2;
        Ok(Self {
            root,
            height,
            root_motion,
            bob,
            proximal: effective(l[2], l[3], anatomy.proximal_bend),
            distal: effective(l[4], l[5], anatomy.distal_bend),
            offset: l[0] + l[1] + tip,
            tip,
        })
    }

    fn coordinates(self, body: Body, foot: Vec3) -> (f64, f64) {
        let hip = body.pos + self.root.xy().rotate(body.heading);
        (
            foot.xy().dist(hip),
            self.height + self.root.z - foot.z - self.tip,
        )
    }

    /// Exactly the radial margin of the reduced IK at neutral pitch/roll/bob.
    #[must_use]
    pub fn nominal_margin(self, body: Body, foot: Vec3) -> f64 {
        let (r, z) = self.coordinates(body, foot);
        let d = (r - self.offset).hypot(z);
        (d - (self.proximal - self.distal).abs()).min(self.proximal + self.distal - d)
    }

    /// Lower bound on radial margin across the configured body pose envelope.
    /// Both the inner and outer annular boundaries matter.
    #[must_use]
    pub fn conservative_margin(self, body: Body, foot: Vec3) -> f64 {
        let (r, z) = self.coordinates(body, foot);
        let r0 = (r - self.root_motion).max(0.0) - self.offset;
        let r1 = r + self.root_motion - self.offset;
        let z0 = z - self.root_motion;
        let z1 = z + self.root_motion + self.bob;
        let near = |lo: f64, hi: f64| {
            if lo <= 0.0 && hi >= 0.0 {
                0.0
            } else {
                lo.abs().min(hi.abs())
            }
        };
        let d_min = near(r0, r1).hypot(near(z0, z1));
        let d_max = r0.abs().max(r1.abs()).hypot(z0.abs().max(z1.abs()));
        (d_min - (self.proximal - self.distal).abs()).min(self.proximal + self.distal - d_max)
    }
}

/// Exact arithmetic-series distance (magnitude) of the current discrete
/// Body::update integrator under Stop. Rounding differs by a few ulps from
/// repeated subtraction; BodyPath uses the actual integrator.
pub fn stop_distance(v: f64, accel: f64, dt: f64) -> Result<f64, String> {
    if ![v, accel, dt].iter().all(|x| x.is_finite()) || accel <= 0.0 || dt <= 0.0 {
        return Err("invalid stop distance inputs".into());
    }
    let dv = accel * dt;
    let n = (v.abs() / dv).ceil().max(1.0) - 1.0;
    let distance = dt * (n * v.abs() - dv * n * (n + 1.0) * 0.5);
    if distance.is_finite() && dv.is_finite() && dv > 0.0 {
        Ok(distance.max(0.0))
    } else {
        Err("nonfinite stop distance".into())
    }
}

/// Body-only trajectory. Tick zero is included, and indexing after Stop
/// returns the final body pose (no extrapolation).
#[derive(Debug, Clone)]
pub struct BodyPath {
    samples: Vec<Body>,
    travel: Vec<f64>,
    dt: f64,
}

impl BodyPath {
    /// Constant command, including arcs, using the exact Body::update order.
    pub fn command(
        initial: Body,
        limits: BodyLimits,
        dt: f64,
        v: f64,
        omega: f64,
        ticks: usize,
    ) -> Result<Self, String> {
        if ticks > MAX_PATH_TICKS
            || !dt.is_finite()
            || dt <= 0.0
            || !initial.pos.is_finite()
            || ![
                initial.vel,
                initial.omega,
                initial.heading,
                v,
                omega,
                limits.max_accel,
                limits.deceleration(),
                limits.max_omega,
            ]
            .iter()
            .all(|x| x.is_finite())
            || limits.max_accel <= 0.0
            || limits.deceleration() <= 0.0
            || limits.max_omega <= 0.0
        {
            return Err("invalid body path horizon".into());
        }
        let mut path = Self {
            samples: vec![initial],
            travel: vec![0.0],
            dt,
        };
        for _ in 0..ticks {
            path.advance(limits, v, omega)?;
        }
        Ok(path)
    }

    pub fn stop(initial: Body, limits: BodyLimits, dt: f64) -> Result<Self, String> {
        stop_distance(initial.vel, limits.deceleration(), dt)?;
        let mut path = Self::command(initial, limits, dt, 0.0, 0.0, 0)?;
        // At least one update if yaw was nonzero. No IK or gait involved.
        while path.last().vel.abs() > 0.0 || path.last().omega.abs() > 0.0 {
            if path.ticks() >= MAX_PATH_TICKS {
                return Err("body stop horizon exceeded".into());
            }
            path.advance(limits, 0.0, 0.0)?;
        }
        Ok(path)
    }

    fn advance(&mut self, limits: BodyLimits, v: f64, omega: f64) -> Result<(), String> {
        let mut body = self.last();
        body.update(v, omega, self.dt, limits)
            .map_err(|e| format!("body path: {e:?}"))?;
        let distance = self.travel[self.ticks()] + body.pos.dist(self.last().pos);
        self.samples.push(body);
        self.travel.push(distance);
        Ok(())
    }

    #[must_use]
    pub fn ticks(&self) -> usize {
        self.samples.len() - 1
    }

    #[must_use]
    pub fn at(&self, tick: usize) -> Body {
        self.samples[tick.min(self.ticks())]
    }

    #[must_use]
    pub fn last(&self) -> Body {
        self.at(self.ticks())
    }

    #[must_use]
    pub fn travel_u(&self) -> f64 {
        self.travel[self.ticks()]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ReachForecast {
    /// First unsafe sample, relative to path start. None means the entire
    /// requested horizon is safe for this radial check, not infinity.
    pub first_unsafe_tick: Option<usize>,
    /// Last safe lift sample. None means the initial sample is already unsafe.
    pub latest_liftoff_tick: Option<usize>,
    pub remaining_travel_u: f64,
    pub time_to_limit_s: Option<f64>,
    pub minimum_margin_u: f64,
}

/// Scan every body-only sample, including any intermediate inner-hole crossing.
/// This is inexpensive and exact at discrete ticks for the chosen reach model.
#[must_use]
pub fn remaining_travel(
    model: ReachModel,
    anchor: Vec3,
    path: &BodyPath,
    reserve: f64,
    conservative: bool,
) -> ReachForecast {
    let mut first = None;
    let mut minimum = f64::INFINITY;
    for (tick, body) in path.samples.iter().enumerate() {
        let margin = if conservative {
            model.conservative_margin(*body, anchor)
        } else {
            model.nominal_margin(*body, anchor)
        };
        minimum = minimum.min(margin);
        if first.is_none() && (!margin.is_finite() || margin < reserve) {
            first = Some(tick);
        }
    }
    let latest = first.map_or(Some(path.ticks()), |tick| tick.checked_sub(1));
    ReachForecast {
        first_unsafe_tick: first,
        latest_liftoff_tick: latest,
        remaining_travel_u: latest.map_or(0.0, |tick| path.travel[tick]),
        time_to_limit_s: first.map(|tick| tick as f64 * path.dt),
        minimum_margin_u: minimum,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BrakeReach {
    models: Vec<(String, ReachModel)>,
    com: Vec2,
    reserve: f64,
}

impl BrakeReach {
    pub(crate) fn new(
        sim: &Simulation,
        models: Vec<(String, ReachModel)>,
        com: Vec2,
        reserve: f64,
    ) -> Result<Self, String> {
        if !com.is_finite()
            || !reserve.is_finite()
            || reserve < 8.0
            || models.len() != sim.legs.len()
            || sim.legs.iter().any(|leg| {
                models
                    .iter()
                    .filter(|(name, _)| name == &leg.config.name)
                    .count()
                    != 1
            })
        {
            return Err("invalid brake reach configuration".into());
        }
        Ok(Self {
            models,
            com,
            reserve,
        })
    }

    fn model(&self, leg: &Leg) -> ReachModel {
        // Constructor verifies a one-to-one correspondence.
        self.models
            .iter()
            .find(|(name, _)| name == &leg.config.name)
            .expect("validated brake reach leg")
            .1
    }

    fn support_ok(
        &self,
        sim: &Simulation,
        path: &BodyPath,
        index: usize,
        end: Vec2,
        ticks: usize,
    ) -> bool {
        // Include already committed touchdown events, but never assume any
        // additional emergency release will occur. The COM here is nominal;
        // the full 3D audit still checks the tilted body and exact contacts.
        for k in 0..=ticks.max(path.ticks()) {
            let body = path.at(k);
            let mut feet = Vec::with_capacity(sim.legs.len());
            for (i, leg) in sim.legs.iter().enumerate() {
                if i == index {
                    if k >= ticks {
                        feet.push(end);
                    }
                    continue;
                }
                match leg.mode {
                    LegMode::Stance { foot_world } => feet.push(foot_world),
                    LegMode::Swing {
                        end,
                        elapsed,
                        duration,
                        ..
                    } if elapsed + k as f64 * sim.dt + 1e-12 >= duration => {
                        feet.push(end);
                    }
                    _ => {}
                }
            }
            let hull = convex_hull(&feet);
            if feet.len() < 4
                || !point_in_convex_polygon(body.pos, &hull, EPS)
                || !point_in_convex_polygon(body.pos + self.com.rotate(body.heading), &hull, EPS)
            {
                return false;
            }
        }
        true
    }

    fn candidate(
        &self,
        sim: &Simulation,
        path: &BodyPath,
        choice: BrakeChoice,
    ) -> Option<BrakeStep> {
        let index = choice.index;
        let leg = sim.legs.get(index)?;
        if !leg.mode.is_stance() || !choice.valid() {
            return None;
        }
        let start = leg.foot_world();
        let home = leg.home_world(path.last().pos, path.last().heading);
        let end =
            start.lerp(home, choice.fraction) + choice.offset_local.rotate(path.last().heading);
        let curve = choice.curve_local.rotate(path.last().heading);
        let chord = start.dist(end);
        if chord <= EPS || chord + 2.0 * curve.len() > leg.max_reach() {
            return None;
        }
        let height = sim.gait.h_max.min(chord * 0.5) * choice.height_scale;
        // The bump derivative is bounded by 3.1. Unlike the normal
        // perpendicular curve, arbitrary local offsets need the triangle
        // inequality for the horizontal derivative.
        let horizontal = 1.5 * chord + 3.1 * curve.len();
        let duration = sim
            .gait
            .swing_dur_min
            .max(horizontal.hypot(3.1 * height) / sim.gait.max_foot_speed)
            * choice.duration_scale;
        let ticks = (duration / sim.dt).ceil() as usize;
        if duration > sim.gait.swing_dur_max
            || ticks == 0
            || !self.support_ok(sim, path, index, end, ticks)
        {
            return None;
        }
        // Smooth XY and squared-parabolic height match the actual core swing.
        // If the conservative bound is already below reserve, do not pretend
        // an emergency can undo the past: the full 3D check decides this tick.
        let model = self.model(leg);
        let initial = model.conservative_margin(path.at(0), Vec3::from_xy(start, 0.0));
        for k in 0..=ticks.max(path.ticks()) {
            let t = (k as f64 * sim.dt / duration).min(1.0);
            let foot = Vec3::from_xy(
                start.lerp(end, t * t * (3.0 - 2.0 * t))
                    + curve * (16.0 * t * t * (1.0 - t) * (1.0 - t)),
                16.0 * height * t * t * (1.0 - t) * (1.0 - t),
            );
            let body = path.at(k);
            let hip = leg.hip_world(body.pos, body.heading);
            let radial = foot.xy().dist(hip);
            if radial > leg.max_reach()
                || radial < (leg.config.l1 - leg.config.l2).abs() + EPS
                || model.nominal_margin(body, foot) < self.reserve
                || model.conservative_margin(body, foot) + EPS < self.reserve.min(initial)
                || (k >= ticks && model.conservative_margin(body, foot) < self.reserve)
            {
                return None;
            }
        }
        Some(BrakeStep {
            index,
            start,
            end,
            duration,
            height,
            curve,
        })
    }

    /// Select the most urgent eligible anchor. No cooldown bypass, no fifth
    /// unsupported foot, no teleportation. The proposal is not a 3D proof.
    /// An infeasible state is deliberately left to the unchanged audit.
    pub(crate) fn choose(&self, sim: &Simulation, tick: u64) -> Result<Option<BrakeStep>, String> {
        if sim.body.vel.abs() <= 1e-8 {
            return Ok(None);
        }
        let path = BodyPath::stop(sim.body, sim.body_limits, sim.dt)?;
        let mut deadlines = Vec::new();
        for (i, leg) in sim.legs.iter().enumerate() {
            if !leg.mode.is_stance() {
                continue;
            }
            let forecast = remaining_travel(
                self.model(leg),
                Vec3::from_xy(leg.foot_world(), 0.0),
                &path,
                self.reserve,
                true,
            );
            if let Some(deadline) = forecast.first_unsafe_tick {
                deadlines.push((deadline, i));
            }
        }
        deadlines.sort_unstable();
        for (_, i) in deadlines {
            let leg = &sim.legs[i];
            if check_transition_cooldown(
                &leg.config.name,
                leg.last_transition_tick,
                tick,
                sim.gait.cooldown_ticks,
            )
            .is_err()
            {
                continue;
            }
            // Preserve the A2a order and geometry when no spatial
            // intervention is requested.
            for fraction in [0.5, 0.75, 1.0] {
                if let Some(step) = self.candidate(sim, &path, BrakeChoice::new(i, fraction)) {
                    return Ok(Some(step));
                }
            }
        }
        Ok(None)
    }

    /// Explicit alternative proposed by the spatial Stop search. This may
    /// lift a contact with enough radial reserve if it predicts interference.
    /// It is still subject to all radial, support and cooldown constraints.
    pub(crate) fn choose_explicit(
        &self,
        sim: &Simulation,
        tick: u64,
        choice: BrakeChoice,
    ) -> Result<BrakeStep, String> {
        let leg = sim.legs.get(choice.index).ok_or("unknown brake leg")?;
        if sim.body.vel.abs() <= 1e-8 {
            return Err("spatial brake lift requires residual translation".into());
        }
        check_transition_cooldown(
            &leg.config.name,
            leg.last_transition_tick,
            tick,
            sim.gait.cooldown_ticks,
        )
        .map_err(|e| e.to_string())?;
        let path = BodyPath::stop(sim.body, sim.body_limits, sim.dt)?;
        self.candidate(sim, &path, choice)
            .ok_or_else(|| "spatial brake candidate rejected by radial/support filter".into())
    }
}

/// One research-only Stop alternative; local offsets are canonical units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrakeChoice {
    pub index: usize,
    pub fraction: f64,
    pub offset_local: Vec2,
    pub curve_local: Vec2,
    pub height_scale: f64,
    pub duration_scale: f64,
}

impl BrakeChoice {
    #[must_use]
    pub fn new(index: usize, fraction: f64) -> Self {
        Self {
            index,
            fraction,
            offset_local: Vec2::ZERO,
            curve_local: Vec2::ZERO,
            height_scale: 1.0,
            duration_scale: 1.0,
        }
    }

    fn valid(self) -> bool {
        (0.0..=1.0).contains(&self.fraction)
            && self.offset_local.is_finite()
            && self.curve_local.is_finite()
            && (0.25..=1.0).contains(&self.height_scale)
            && (1.0..=2.0).contains(&self.duration_scale)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BrakeStep {
    pub index: usize,
    pub start: Vec2,
    pub end: Vec2,
    pub duration: f64,
    pub height: f64,
    pub curve: Vec2,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biomechanics::solve_leg;
    use proptest::prelude::*;

    fn anatomy() -> Anatomy {
        Anatomy {
            lengths: [8.0, 6.0, 65.0, 20.0, 45.0, 30.0, 10.0],
            radii: [2.0; 7],
            proximal_bend: 0.2,
            distal_bend: -0.2,
        }
    }

    proptest! {
        #[test]
        fn stop_distance_matches_discrete_integrator(
            v in -250.0_f64..250.0, a in 20.0_f64..350.0,
            d in 20.0_f64..2500.0,
            heading in -std::f64::consts::PI..std::f64::consts::PI,
        ) {
            let dt = 1.0 / 60.0;
            let mut body = Body::new(Vec2::ZERO, heading);
            body.vel = v;
            let limits = BodyLimits { max_accel: a, max_decel: Some(d), max_omega: 1.2 };
            let path = BodyPath::stop(body, limits, dt).expect("stop path");
            prop_assert!((stop_distance(v, d, dt).expect("distance") - path.travel_u()).abs() < 1e-6);
            prop_assert!(path.last().vel.abs() <= EPS);
        }

        #[test]
        fn radial_predictor_matches_raw_ik_on_straight_and_arc(
            yaw in -0.3_f64..0.3, speed in 1.0_f64..25.0,
            heading in -0.5_f64..0.5,
        ) {
            let model = ReachModel::new(Vec3::ZERO, 32.0, anatomy(), 0.0, 0.0).expect("model");
            let mut body = Body::new(Vec2::ZERO, heading);
            body.vel = speed;
            let path = BodyPath::command(body, BodyLimits { max_accel: 100.0, max_decel: None, max_omega: 1.2 },
                1.0 / 60.0, speed, yaw, 60).expect("path");
            let foot = Vec3::new(120.0, 20.0, 0.0);
            let mut first = None;
            for tick in 0..=path.ticks() {
                let pose = path.at(tick);
                let hip = Vec3::from_xy(pose.pos, 32.0);
                let outward = Vec3::from_xy(foot.xy() - hip.xy(), 0.0);
                let margin = model.nominal_margin(pose, foot);
                if let Ok(g) = solve_leg(hip, foot, outward, Vec3::UP, anatomy()) {
                    prop_assert!((margin - g.reach_margin).abs() < 1e-6);
                } else {
                    prop_assert!(margin < 8.0);
                }
                if margin < 8.0 && first.is_none() {
                    first = Some(tick);
                }
            }
            prop_assert_eq!(remaining_travel(model, foot, &path, 8.0, false).first_unsafe_tick, first);
        }
    }

    proptest! {
        #[test]
        fn pose_envelope_does_not_overstate_radial_margin(
            x in -200.0_f64..200.0,
            y in -200.0_f64..200.0,
            z in 0.0_f64..30.0,
            heading in -std::f64::consts::PI..std::f64::consts::PI,
            azimuth in -std::f64::consts::PI..std::f64::consts::PI,
            vertical in -2.0_f64..=2.0,
            horizontal_fraction in 0.0_f64..=1.0,
            bob in 0.0_f64..=1.0,
        ) {
            let root = Vec3::new(10.0, -4.0, 2.0);
            let body = Body::new(Vec2::ZERO, heading);
            let foot = Vec3::new(x, y, z);
            let horizontal = (4.0 - vertical * vertical).max(0.0).sqrt() * horizontal_fraction;
            let displacement = Vec3::from_xy(Vec2::from_angle(azimuth) * horizontal, vertical);
            let envelope = ReachModel::new(root, 32.0, anatomy(), 2.0, 1.0).expect("envelope");
            let actual = ReachModel::new(root + displacement, 32.0 + bob, anatomy(), 0.0, 0.0)
                .expect("perturbed pose");
            prop_assert!(envelope.conservative_margin(body, foot) <= actual.nominal_margin(body, foot) + EPS);
        }
    }

    #[test]
    #[ignore = "manual single-core throughput benchmark"]
    fn benchmark_body_reach() {
        use std::{hint::black_box, time::Instant};
        let model = ReachModel::new(Vec3::ZERO, 32.0, anatomy(), 2.0, 1.0).expect("model");
        let mut body = Body::new(Vec2::ZERO, 0.0);
        body.vel = 147.6;
        let limits = BodyLimits {
            max_accel: 147.6,
            max_decel: None,
            max_omega: 1.2,
        };
        let iterations = 20_000;
        let start = Instant::now();
        for _ in 0..iterations {
            let path = BodyPath::stop(black_box(body), limits, 1.0 / 60.0).expect("path");
            for i in 0..8 {
                black_box(remaining_travel(
                    model,
                    Vec3::new(120.0, f64::from(i) * 10.0 - 35.0, 0.0),
                    &path,
                    8.0,
                    true,
                ));
            }
        }
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "body_path_plus_8_reach_forecasts_per_s={:.1}",
            f64::from(iterations) / seconds
        );
    }
}
