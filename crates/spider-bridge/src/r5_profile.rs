//! Offline R5 adapter for the frozen A5-R3 run presets.
//! Reuses the same longitudinal planner as the research probe.
use crate::{research_rig::ResearchRig, spatial_audit::AuditLimits};
use serde::Deserialize;
use spider_core::{
    brake_reach::ReachModel, walk_phase::WalkPhaseConfig, Body, BodyContour, BodyLimits,
    Simulation, SpeciesConfig, Vec2,
};
use std::path::Path;
#[path = "../examples/walk_windows/mod.rs"]
mod walk_windows;

#[derive(Clone, Copy, Deserialize)]
struct SpeedProfile {
    swing_min_s: f64,
    max_foot_speed_u_s: f64,
    max_segment_rate_deg_s: f64,
}
#[derive(Clone, Copy, Deserialize)]
struct Tuning {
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
#[derive(Clone, Deserialize)]
struct Preset {
    schema: u32,
    source_commit: String,
    species: String,
    pace: String,
    speed_bl_s: f64,
    speed_u_s: f64,
    accel_u_s2: f64,
    decel_u_s2: f64,
    speed_profile: Option<SpeedProfile>,
    tuning: Option<Tuning>,
    requested_stroke_cap_u: Option<f64>,
    planned_stroke_u: f64,
    cycle_u: f64,
    duty_factor: f64,
    lift_offsets: [f64; 8],
    planning_reach_u: f64,
    hard_reach_u: f64,
    hard_gap_u: f64,
    threshold_a: f64,
    threshold_b: f64,
    lookahead: Option<f64>,
    extra_threshold: f64,
    swing_max_s: f64,
    swing_k: f64,
    phase_ticks: u32,
    phase_start: bool,
    first_b: bool,
    steady_touchdown: bool,
    body_motion: f64,
}
#[derive(Deserialize)]
struct Certificate {
    preset: Preset,
    minimum_reach_u: f64,
    minimum_preview_reach_u: f64,
}
#[derive(Clone)]
pub struct RunProfile {
    preset: Preset,
    pub hz: u32,
    pub max_bl: f64,
    pub gain: f64,
    pub limits: AuditLimits,
}
impl RunProfile {
    pub fn load(
        name: &str,
        rig: &ResearchRig,
        limits: AuditLimits,
        path: &Path,
    ) -> Result<Self, String> {
        let (hz, max_bl, rate) = match name {
            "phidippus_regius" => (120, 3.4, 4.0),
            "trochosa_ruricola" => (240, 13.8, 10.0),
            "latrodectus_occidentalis" => (120, 5.22, 4.0),
            _ => return Err("unknown A5 R3 species".into()),
        };
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let c: Certificate = ron::from_str(&raw).map_err(|e| e.to_string())?;
        let p = c.preset;
        let s = p.speed_profile.ok_or("missing speed profile")?;
        let t = p.tuning.ok_or("missing tuning")?;
        let eq = |a: f64, b: f64| a.is_finite() && (a - b).abs() < 1e-6;
        if p.schema != 3
            || p.source_commit != "178702b63f40da702eb035f7e3856a51662b613d"
            || p.species != rig.scientific_name
            || p.pace != "run"
            || !eq(p.speed_bl_s, max_bl)
            || !eq(p.speed_u_s, max_bl * rig.body_length_u)
            || !eq(p.accel_u_s2, p.speed_u_s / 0.2)
            || !eq(p.decel_u_s2, p.speed_u_s * f64::from(hz) / 5.0)
            || !eq(s.max_foot_speed_u_s, 900.0 * rate)
            || !eq(s.max_segment_rate_deg_s, 720.0 * rate)
            || !eq(
                s.swing_min_s,
                if hz == 240 {
                    3.0 / f64::from(hz)
                } else {
                    4.0 / f64::from(hz)
                },
            )
            || !eq(p.hard_reach_u, limits.min_reach)
            || !eq(p.hard_gap_u, limits.min_gap)
            || !eq(p.body_motion, 0.5)
            || !p.planning_reach_u.is_finite()
            || p.planning_reach_u < limits.min_reach
            || !c.minimum_reach_u.is_finite()
            || c.minimum_reach_u < limits.min_reach
            || !c.minimum_preview_reach_u.is_finite()
            || c.minimum_preview_reach_u < limits.min_reach
            || !p
                .requested_stroke_cap_u
                .is_some_and(|x| eq(x, t.stroke_cap_u))
            || t.home_x_bl
                .iter()
                .chain(&t.home_out_bl)
                .any(|x| !x.is_finite() || x.abs() > 0.0700001)
            || t.curve_ratio.iter().any(|x| !(-0.25..=0.25).contains(x))
            || t.height_scale.iter().any(|x| !(0.5..=1.0).contains(x))
            || t.duration_scale.iter().any(|x| !(0.75..=1.25).contains(x))
        {
            return Err("invalid frozen A5 R3 profile".into());
        }
        Ok(Self {
            gain: p.body_motion,
            preset: p,
            hz,
            max_bl,
            limits: AuditLimits {
                max_segment_rate_deg_s: s.max_segment_rate_deg_s,
                ..limits
            },
        })
    }
    pub fn simulation(
        &self,
        rig: &ResearchRig,
        mut config: SpeciesConfig,
        mut body_limits: BodyLimits,
        cap_bl: f64,
    ) -> Result<Simulation, String> {
        let p = &self.preset;
        let s = p.speed_profile.ok_or("missing speed")?;
        let t = p.tuning.ok_or("missing tuning")?;
        if !cap_bl.is_finite() || cap_bl <= 0.0 || cap_bl > self.max_bl + 1e-8 {
            return Err("invalid R5 speed".into());
        }
        config.legs = rig.legs.iter().map(|l| l.planar.clone()).collect();
        config.neighbor_pairs.clear();
        config.body_contour = BodyContour {
            half_length: rig.prosoma.radii.x,
            half_width: rig.prosoma.radii.y,
        };
        config.gait.swing_dur_min = s.swing_min_s;
        config.gait.swing_dur_max = p.swing_max_s;
        config.gait.max_foot_speed = s.max_foot_speed_u_s;
        config.gait.k = p.swing_k;
        if let Some(v) = p.lookahead {
            config.gait.foot_lookahead = v;
        }
        for (leg, r) in config.legs.iter_mut().zip(&rig.legs) {
            leg.home_local = leg.home_local
                + Vec2::new(
                    t.home_x_bl[r.pair],
                    r.home.y.signum() * t.home_out_bl[r.pair],
                ) * rig.body_length_u;
            leg.step_threshold = match leg.group.as_str() {
                "A" => p.threshold_a,
                "B" => p.threshold_b,
                _ => return Err("invalid group".into()),
            } + p.extra_threshold;
        }
        if p.first_b {
            config.gait.groups.sort_by_key(|g| g.name != "B");
        }
        body_limits.max_accel = p.accel_u_s2;
        body_limits.max_decel = Some(p.decel_u_s2);
        let mut sim = Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            body_limits,
            config,
            1.0 / f64::from(self.hz),
        )?;
        sim.enable_sequential_recenter();
        sim.enable_rest_hold();
        let models = rig
            .legs
            .iter()
            .map(|l| {
                let angle = (3.5 * self.gain).to_radians();
                let root_motion = 2.0 * l.root.len() * (angle * 0.5).sin();
                ReachModel::new(
                    l.root,
                    rig.height,
                    l.anatomy,
                    root_motion,
                    self.gain * rig.body_length_u * 0.01,
                )
                .map(|m| (l.name.clone(), m))
            })
            .collect::<Result<Vec<_>, _>>()?;
        sim.enable_brake_reach(models, rig.com, self.limits.min_reach)?;
        for (leg, r) in sim.legs.iter_mut().zip(&rig.legs) {
            leg.configure_swing_curve(t.curve_ratio[r.pair])?;
            leg.configure_walk_swing_scales(t.height_scale[r.pair], t.duration_scale[r.pair])?;
            let rank = match leg.config.name.as_bytes().last() {
                Some(b'4') => 0,
                Some(b'3') => 1,
                Some(b'1') => 2,
                Some(b'2') => 3,
                _ => return Err("invalid pair".into()),
            };
            leg.configure_swing_delay(rank * p.phase_ticks)?;
        }
        let v = cap_bl * rig.body_length_u;
        let mut plan = walk_windows::plan(
            rig,
            &sim,
            v,
            self.gain,
            p.phase_ticks,
            t.curve_ratio.iter().map(|x| x.abs()).fold(0.0, f64::max),
            walk_windows::PlanningLimits {
                min_reach: p.planning_reach_u,
                policy: walk_windows::Policy {
                    stroke_cap_u: p.requested_stroke_cap_u,
                    steady_touchdown: p.steady_touchdown,
                },
            },
        )?;
        if p.phase_start {
            plan.phase_start(&sim, v, p.steady_touchdown)?;
        }
        let phase = WalkPhaseConfig {
            cycle_u: plan.stroke_u() * t.cycle_scale,
            duty_factor: t.duty_factor,
            lift_offsets: std::array::from_fn(|i| t.lift_offsets[rig.legs[i].pair]),
        };
        if (cap_bl - self.max_bl).abs() < 1e-8
            && ((plan.stroke_u() - p.planned_stroke_u).abs() > 1e-6
                || (phase.cycle_u - p.cycle_u).abs() > 1e-6
                || (phase.duty_factor - p.duty_factor).abs() > 1e-6
                || phase
                    .lift_offsets
                    .iter()
                    .zip(p.lift_offsets)
                    .any(|(a, b)| (a - b).abs() > 1e-6))
        {
            return Err("frozen run windows/clock mismatch".into());
        }
        let _diagnostic = plan.tsv();
        plan.apply(&mut sim)?;
        sim.enable_walk_phase(phase)?;
        Ok(sim)
    }
}
