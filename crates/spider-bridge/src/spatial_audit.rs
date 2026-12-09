//! Independent diagnostic gates. None of these checks alters planar gait.
use serde::Deserialize;
use spider_core::biomechanics::{joint_angles, Frame3D, JointBounds};
use std::{io::Write, path::Path};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditLimits {
    pub min_deg: [f64; 6],
    pub max_deg: [f64; 6],
    pub min_reach: f64,
    pub min_gap: f64,
    pub max_segment_rate_deg_s: f64,
}
impl AuditLimits {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let value: Self = ron::from_str(&text).map_err(|e| e.to_string())?;
        if !value.bounds().valid()
            || ![value.min_reach, value.min_gap, value.max_segment_rate_deg_s]
                .iter()
                .all(|x| x.is_finite() && *x >= 0.0)
            || value.max_segment_rate_deg_s <= 0.0
        {
            return Err("invalid spatial audit limits".into());
        }
        Ok(value)
    }
    fn bounds(self) -> JointBounds {
        JointBounds {
            min: self.min_deg.map(f64::to_radians),
            max: self.max_deg.map(f64::to_radians),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Audit {
    pub frames: u64,
    pub shadow_issues: u64,
    pub invalid_legs: u64,
    pub bound_issues: u64,
    pub reach_issues: u64,
    pub gap_issues: u64,
    pub rate_issues: u64,
    pub min_reach: Option<f64>,
    pub min_gap: Option<f64>,
    pub max_speed: f64,
    pub max_rate: f64,
    pub max_roll: f64,
    pub joint_min: [Option<f64>; 6],
    pub joint_max: [Option<f64>; 6],
}
fn minimum(dst: &mut Option<f64>, v: f64) {
    *dst = Some(dst.map_or(v, |x| x.min(v)));
}
fn maximum(dst: &mut Option<f64>, v: f64) {
    *dst = Some(dst.map_or(v, |x| x.max(v)));
}
impl Audit {
    pub fn observe(
        &mut self,
        frame: &Frame3D,
        limits: AuditLimits,
        dt: f64,
        log: &mut impl Write,
    ) -> Result<(), String> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err("invalid audit dt".into());
        }
        self.frames += 1;
        self.shadow_issues += frame.issues.len() as u64;
        for issue in &frame.issues {
            writeln!(log, "{} shadow {issue:?}", frame.tick).map_err(|e| e.to_string())?;
        }
        for leg in &frame.legs {
            let Some(a) = leg.geometry.as_ref().ok().and_then(joint_angles) else {
                self.invalid_legs += 1;
                writeln!(log, "{} invalid {}", frame.tick, leg.name).map_err(|e| e.to_string())?;
                continue;
            };
            let violations = limits.bounds().violations(a);
            for (i, angle) in a.into_iter().enumerate() {
                let deg = angle.to_degrees();
                minimum(&mut self.joint_min[i], deg);
                maximum(&mut self.joint_max[i], deg);
                if violations[i] {
                    self.bound_issues += 1;
                    writeln!(log, "{} joint {} {} {deg:.8}", frame.tick, leg.name, i)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        if let Some(v) = frame.min_reach_margin {
            minimum(&mut self.min_reach, v);
            if v < limits.min_reach {
                self.reach_issues += 1;
                writeln!(log, "{} reach {v:.8}", frame.tick).map_err(|e| e.to_string())?;
            }
        } else {
            self.reach_issues += 1;
        }
        if let Some(v) = frame.min_capsule_clearance {
            minimum(&mut self.min_gap, v);
            if v < limits.min_gap {
                self.gap_issues += 1;
                writeln!(log, "{} gap {v:.8}", frame.tick).map_err(|e| e.to_string())?;
            }
        } else {
            self.gap_issues += 1;
        }
        let rate = frame.max_segment_delta_rad.to_degrees() / dt;
        self.max_rate = self.max_rate.max(rate);
        if rate > limits.max_segment_rate_deg_s {
            self.rate_issues += 1;
            writeln!(log, "{} rate {rate:.8}", frame.tick).map_err(|e| e.to_string())?;
        }
        self.max_speed = self.max_speed.max(frame.max_foot_speed);
        self.max_roll = self.max_roll.max(frame.body.roll.abs().to_degrees());
        Ok(())
    }
    pub fn passed(&self) -> bool {
        self.frames > 0
            && self.shadow_issues == 0
            && self.invalid_legs == 0
            && self.bound_issues == 0
            && self.reach_issues == 0
            && self.gap_issues == 0
            && self.rate_issues == 0
    }
    pub const HEADER: &'static str = "frames,shadow_issues,invalid_legs,joint_issues,reach_issues,gap_issues,rate_issues,min_reach,min_gap,max_speed,max_segment_rate_deg_s,max_roll_deg,passed";
    pub fn csv(&self) -> String {
        let fmt = |x: Option<f64>| x.map_or_else(String::new, |v| format!("{v:.9}"));
        format!(
            "{},{},{},{},{},{},{},{},{},{:.9},{:.9},{:.9},{}",
            self.frames,
            self.shadow_issues,
            self.invalid_legs,
            self.bound_issues,
            self.reach_issues,
            self.gap_issues,
            self.rate_issues,
            fmt(self.min_reach),
            fmt(self.min_gap),
            self.max_speed,
            self.max_rate,
            self.max_roll,
            self.passed()
        )
    }
    pub fn write_joints(&self, mut out: impl Write) -> Result<(), String> {
        writeln!(out, "joint,min_deg,max_deg").map_err(|e| e.to_string())?;
        for (i, name) in spider_core::biomechanics::JOINT_NAMES.iter().enumerate() {
            let fmt = |x: Option<f64>| x.map_or_else(String::new, |v| format!("{v:.9}"));
            writeln!(
                out,
                "{name},{},{}",
                fmt(self.joint_min[i]),
                fmt(self.joint_max[i])
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
