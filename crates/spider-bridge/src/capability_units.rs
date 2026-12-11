//! H2.2: dimensional normalization and observation, not motor admission.
//! L is the anatomical body reference, never the radius of a leg workspace.
use crate::{research_rig::ResearchRig, Scale};
use serde::Deserialize;
use spider_core::{FrameReport, Vec2};
use std::collections::BTreeMap;

/// Nonnegative linear magnitudes. A domain wrapper specifies their units.
/// Acceleration and braking are magnitudes, not signed vector components.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearMagnitudes {
    pub distance: f64,
    pub speed: f64,
    pub acceleration: f64,
    pub braking: f64,
    pub step_length: f64,
}

fn nonnegative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn checked(input: f64, output: f64) -> Result<f64, String> {
    if nonnegative(input) && nonnegative(output) && (input == 0.0 || output > 0.0) {
        Ok(output)
    } else {
        Err("invalid, overflowing or underflowing linear magnitude".into())
    }
}

impl LinearMagnitudes {
    fn map(self, f: impl Fn(f64) -> f64) -> Result<Self, String> {
        let convert = |v| checked(v, f(v));
        Ok(Self {
            distance: convert(self.distance)?,
            speed: convert(self.speed)?,
            acceleration: convert(self.acceleration)?,
            braking: convert(self.braking)?,
            step_length: convert(self.step_length)?,
        })
    }
}

macro_rules! domain {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
        #[serde(try_from = "LinearMagnitudes")]
        pub struct $name(LinearMagnitudes);

        impl $name {
            pub fn new(values: LinearMagnitudes) -> Result<Self, String> {
                Self::try_from(values)
            }

            pub fn values(self) -> LinearMagnitudes {
                self.0
            }
        }

        impl TryFrom<LinearMagnitudes> for $name {
            type Error = String;

            fn try_from(values: LinearMagnitudes) -> Result<Self, Self::Error> {
                Ok(Self(values.map(|v| v)?))
            }
        }
    };
}

domain!(RelativeMotion); // BL, BL/s, BL/s^2
domain!(CanonicalMotion); // u, u/s, u/s^2
domain!(PixelMotion); // px, px/s, px/s^2

/// The two independent lengths L_u and L_px. No time scaling or screen
/// translation is involved in scalar magnitudes. No reference to R_canon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionUnits {
    body_length_u: f64,
    body_length_px: f64,
    px_per_u: f64,
}

impl MotionUnits {
    pub fn new(body_length_u: f64, px_per_u: f64) -> Result<Self, String> {
        let body_length_px = body_length_u * px_per_u;
        if !positive(body_length_u) || !positive(px_per_u) || !positive(body_length_px) {
            return Err("invalid anatomical or pixel scale".into());
        }
        Ok(Self {
            body_length_u,
            body_length_px,
            px_per_u,
        })
    }

    /// Conversion only. This does not certify screen fit for a new species:
    /// legacy Scale::new uses R_canon; future hosts must use actual rig reach.
    pub fn from_rig(rig: &ResearchRig, scale: Scale) -> Result<Self, String> {
        let length = rig.units.bl_to_u(1.0)?;
        if length.to_bits() != rig.body_length_u.to_bits() {
            return Err("inconsistent rig body-length reference".into());
        }
        Self::new(length, scale.px_per_u())
    }

    pub fn body_length_u(self) -> f64 {
        self.body_length_u
    }

    pub fn body_length_px(self) -> f64 {
        self.body_length_px
    }

    pub fn to_canonical(self, motion: RelativeMotion) -> Result<CanonicalMotion, String> {
        Ok(CanonicalMotion(motion.0.map(|v| v * self.body_length_u)?))
    }

    pub fn to_relative(self, motion: CanonicalMotion) -> Result<RelativeMotion, String> {
        Ok(RelativeMotion(motion.0.map(|v| v / self.body_length_u)?))
    }

    pub fn relative_to_pixels(self, motion: RelativeMotion) -> Result<PixelMotion, String> {
        Ok(PixelMotion(motion.0.map(|v| v * self.body_length_px)?))
    }

    pub fn pixels_to_relative(self, motion: PixelMotion) -> Result<RelativeMotion, String> {
        Ok(RelativeMotion(motion.0.map(|v| v / self.body_length_px)?))
    }

    pub fn canonical_to_pixels(self, motion: CanonicalMotion) -> Result<PixelMotion, String> {
        Ok(PixelMotion(motion.0.map(|v| v * self.px_per_u)?))
    }

    pub fn pixels_to_canonical(self, motion: PixelMotion) -> Result<CanonicalMotion, String> {
        Ok(CanonicalMotion(motion.0.map(|v| v / self.px_per_u)?))
    }
}

#[derive(Debug, Clone, PartialEq)]
struct LegHistory {
    last_foot: Vec2,
    last_stance: bool,
    last_landing: Vec2,
    touchdowns: u64,
    stance_samples: u64,
    stride_sum_u: f64,
}

/// Per-leg contact measurements. A step counts a swing -> stance transition,
/// not a simulation tick, nor a simultaneous four-leg gait-group transition.
#[derive(Debug, Clone, PartialEq)]
pub struct LegMeasurement {
    pub name: String,
    pub touchdowns: u64,
    pub cadence_hz: f64,
    pub stance_fraction: f64,
    /// Net ground displacement between consecutive anchors of the same leg.
    /// None if no completed step. This is not the length of the swing path.
    pub mean_stride_bl: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MotionMeasurement {
    pub elapsed_s: f64,
    pub ticks: u64,
    pub travel_bl: f64,
    pub mean_speed_bl_s: f64,
    pub peak_speed_bl_s: f64,
    /// Rates of change in scalar speed, not total vector acceleration.
    pub peak_acceleration_bl_s2: f64,
    pub peak_braking_bl_s2: f64,
    pub peak_yaw_rad_s: f64,
    pub legs: Vec<LegMeasurement>,
}

/// Offline read-only observer of committed ground frames. Starts from all
/// eight contacts and requires consecutive ticks. Does not drive the motor,
/// replace any mechanical gate, or support airborne jump phases.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionMeter {
    length_u: f64,
    dt: f64,
    start_tick: u64,
    last_tick: u64,
    last_center: Vec2,
    last_speed: f64,
    travel_u: f64,
    peak_speed: f64,
    peak_acceleration: f64,
    peak_braking: f64,
    peak_yaw: f64,
    legs: BTreeMap<String, LegHistory>,
}

fn validate_frame(frame: &FrameReport) -> Result<(), String> {
    if !frame.violations.is_empty()
        || !frame.body.pos.is_finite()
        || !frame.body.heading.is_finite()
        || !frame.body.vel.is_finite()
        || !frame.body.omega.is_finite()
        || frame.legs.len() != 8
        || frame.legs.iter().filter(|l| l.stance).count() < 4
        || frame.legs.iter().enumerate().any(|(i, l)| {
            l.name.is_empty()
                || !l.foot_world.is_finite()
                || frame.legs[..i].iter().any(|old| old.name == l.name)
        })
    {
        return Err("invalid committed ground frame for motion measurement".into());
    }
    Ok(())
}

impl MotionMeter {
    pub fn new(length_u: f64, dt: f64, frame: &FrameReport) -> Result<Self, String> {
        validate_frame(frame)?;
        if !positive(length_u) || !positive(dt) || frame.legs.iter().any(|l| !l.stance) {
            return Err("motion meter requires positive scale/dt and all contacts".into());
        }
        Ok(Self {
            length_u,
            dt,
            start_tick: frame.tick,
            last_tick: frame.tick,
            last_center: frame.body.pos,
            last_speed: frame.body.vel.abs(),
            travel_u: 0.0,
            peak_speed: frame.body.vel.abs(),
            peak_acceleration: 0.0,
            peak_braking: 0.0,
            peak_yaw: frame.body.omega.abs(),
            legs: frame
                .legs
                .iter()
                .map(|l| {
                    (
                        l.name.clone(),
                        LegHistory {
                            last_foot: l.foot_world,
                            last_stance: true,
                            last_landing: l.foot_world,
                            touchdowns: 0,
                            stance_samples: 0,
                            stride_sum_u: 0.0,
                        },
                    )
                })
                .collect(),
        })
    }

    /// Transactional measurement. Malformed or nonsequential input changes
    /// no counters. Ground anchors cannot move during consecutive stance.
    pub fn observe(&mut self, frame: &FrameReport) -> Result<(), String> {
        validate_frame(frame)?;
        if self.last_tick.checked_add(1) != Some(frame.tick) {
            return Err("nonconsecutive measurement tick".into());
        }
        let mut next = self.clone();
        let speed = frame.body.vel.abs();
        let acceleration = (speed - self.last_speed) / self.dt;
        next.travel_u += frame.body.pos.dist(self.last_center);
        if !nonnegative(next.travel_u) || !acceleration.is_finite() {
            return Err("measurement arithmetic overflow".into());
        }
        next.peak_speed = self.peak_speed.max(speed);
        next.peak_acceleration = self.peak_acceleration.max(acceleration);
        next.peak_braking = self.peak_braking.max(-acceleration);
        next.peak_yaw = self.peak_yaw.max(frame.body.omega.abs());
        for l in &frame.legs {
            let leg = next
                .legs
                .get_mut(&l.name)
                .ok_or("unknown measurement leg")?;
            if l.stance {
                leg.stance_samples += 1;
                if leg.last_stance {
                    // Measurement of the fixed-world contract, not a new
                    // dimensionless mechanical tolerance or a transport mode.
                    if l.foot_world.dist(leg.last_foot) > 1e-9 {
                        return Err(format!("stance anchor moved: {}", l.name));
                    }
                } else {
                    leg.touchdowns += 1;
                    leg.stride_sum_u += l.foot_world.dist(leg.last_landing);
                    if !nonnegative(leg.stride_sum_u) {
                        return Err("stride arithmetic overflow".into());
                    }
                    leg.last_landing = l.foot_world;
                }
            }
            leg.last_foot = l.foot_world;
            leg.last_stance = l.stance;
        }
        next.last_tick = frame.tick;
        next.last_center = frame.body.pos;
        next.last_speed = speed;
        // Reject an unrepresentable summary before committing counters.
        next.measurement()?;
        *self = next;
        Ok(())
    }

    pub fn measurement(&self) -> Result<MotionMeasurement, String> {
        let ticks = self.last_tick - self.start_tick;
        let elapsed = ticks as f64 * self.dt;
        if ticks == 0 || !positive(elapsed) {
            return Err("measurement requires a finite nonzero observation interval".into());
        }
        let units = MotionUnits::new(self.length_u, 1.0)?;
        let relative = units
            .to_relative(CanonicalMotion::new(LinearMagnitudes {
                distance: self.travel_u,
                speed: self.peak_speed,
                acceleration: self.peak_acceleration,
                braking: self.peak_braking,
                step_length: 0.0,
            })?)?
            .values();
        let mean_speed = checked(relative.distance, relative.distance / elapsed)?;
        let legs = self
            .legs
            .iter()
            .map(|(name, leg)| {
                let stride = if leg.touchdowns == 0 {
                    None
                } else {
                    let bl = checked(leg.stride_sum_u, leg.stride_sum_u / self.length_u)?;
                    Some(checked(bl, bl / leg.touchdowns as f64)?)
                };
                Ok(LegMeasurement {
                    name: name.clone(),
                    touchdowns: leg.touchdowns,
                    cadence_hz: checked(leg.touchdowns as f64, leg.touchdowns as f64 / elapsed)?,
                    // End-of-tick contact samples, not interpolated substep duty.
                    stance_fraction: leg.stance_samples as f64 / ticks as f64,
                    mean_stride_bl: stride,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(MotionMeasurement {
            elapsed_s: elapsed,
            ticks,
            travel_bl: relative.distance,
            mean_speed_bl_s: mean_speed,
            peak_speed_bl_s: relative.speed,
            peak_acceleration_bl_s2: relative.acceleration,
            peak_braking_bl_s2: relative.braking,
            peak_yaw_rad_s: self.peak_yaw,
            legs,
        })
    }
}
