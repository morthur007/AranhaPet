//! Static-world preflight and target search for J2b. No Runtime mutation.
use crate::{
    compact::constraints,
    envelope::Envelope,
    invariants::check_envelope_frame,
    jump_world::{check_world, preview_landing},
    spatial_audit::AuditLimits,
};
use spider_core::{
    biomechanics::{
        jump::dynamics::{estimate_range, plan_spring_jump, SpringJump, SpringJumpConfig},
        Frame3D,
    },
    Simulation, Vec2,
};
use spider_world::World;

/// Deterministic calibration matrix, not a range guarantee.
pub fn spring_candidates() -> Vec<SpringJumpConfig> {
    let mut result = Vec::new();
    for compression in [4.0, 8.0, 12.0, 16.0, 20.0, 24.0] {
        for angle_deg in [12.0, 18.0, 24.0, 30.0] {
            for stiffness_per_mass in [1200.0, 2400.0, 4800.0, 7200.0] {
                result.push(SpringJumpConfig {
                    compression,
                    angle_deg,
                    stiffness_per_mass,
                    ..SpringJumpConfig::default()
                });
            }
        }
    }
    result
}

// Keep the 192-case calibration matrix unchanged. A finer compression
// grid is used ONLY for a requested range; every candidate still passes
// the same physical, IK and world preflight before being returned.
fn spring_search_candidates() -> Vec<SpringJumpConfig> {
    let mut result = Vec::new();
    for half_units in 8..=48 {
        for angle_deg in [12.0, 18.0, 24.0, 30.0] {
            for stiffness_per_mass in [1200.0, 2400.0, 4800.0, 7200.0] {
                result.push(SpringJumpConfig {
                    compression: f64::from(half_units) * 0.5,
                    angle_deg,
                    stiffness_per_mass,
                    ..SpringJumpConfig::default()
                });
            }
        }
    }
    result
}

pub struct SpringContext<'a> {
    pub sim: &'a Simulation,
    pub pose: &'a Frame3D,
    pub world: &'a World,
    pub rail_id: &'a str,
    pub envelope: &'a Envelope,
    pub limits: AuditLimits,
}

impl SpringContext<'_> {
    pub fn plan(&self, cfg: SpringJumpConfig) -> Result<SpringJump, String> {
        if !self.sim.turn_entry().settled {
            return Err("dynamic jump requires settled motor geometry".into());
        }
        let jump = plan_spring_jump(
            self.pose,
            cfg,
            constraints(self.limits),
            self.limits.min_gap,
            self.sim.gait.max_foot_speed,
        )?;
        check_world(&jump.plan, self.world, self.rail_id)?;
        // Unlike J2a, loading moves the body BACKWARD before takeoff. Require
        // every sampled center, including the crouch, to lie in one visible
        // straight interval of the specified rail.
        let rail = self
            .world
            .rail(self.rail_id)
            .ok_or("dynamic jump rail absent")?;
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for sample in &jump.plan.samples {
            let p = sample.pose.body.origin;
            let projected = self
                .world
                .project_visible(self.rail_id, Vec2::new(p.x, p.y))
                .ok_or("dynamic jump center outside visible rail")?;
            if projected.distance > 1e-7 {
                return Err(format!(
                    "dynamic jump off rail substep {}",
                    sample.pose.tick
                ));
            }
            lo = lo.min(projected.s);
            hi = hi.max(projected.s);
        }
        if !rail.visible.iter().any(|v| lo >= v.start && hi <= v.end)
            || !rail.cumulative.windows(2).any(|s| lo >= s[0] && hi <= s[1])
        {
            return Err("dynamic jump including preload requires one straight visible span".into());
        }
        check_envelope_frame(self.envelope, &preview_landing(self.sim, &jump.plan)?)?;
        Ok(jump)
    }

    /// Rank by predicted range error, then preload energy. Fully validate
    /// each promising candidate; never return an out-of-tolerance substitute.
    /// This is offline calibration, not a realtime controller.
    pub fn search(
        &self,
        distance: f64,
        tolerance: f64,
    ) -> Result<(SpringJumpConfig, SpringJump), String> {
        if !distance.is_finite()
            || distance <= 0.0
            || !tolerance.is_finite()
            || tolerance <= 0.0
            || tolerance >= distance
        {
            return Err("invalid desired spring range or tolerance".into());
        }
        let mut ranked = spring_search_candidates()
            .into_iter()
            .filter_map(|cfg| {
                let error = (estimate_range(cfg).ok()? - distance).abs();
                (error <= tolerance).then_some((
                    error,
                    0.5 * cfg.stiffness_per_mass * cfg.compression.powi(2),
                    cfg,
                ))
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        for (_, _, cfg) in ranked {
            match self.plan(cfg) {
                Ok(jump) if (jump.evidence.range - distance).abs() <= tolerance => {
                    return Ok((cfg, jump))
                }
                _ => {}
            }
        }
        Err(format!(
            "no certified spring candidate within {distance} +/- {tolerance} u"
        ))
    }
}
