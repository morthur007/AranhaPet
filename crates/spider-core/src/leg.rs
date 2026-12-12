//! Configuração e estado de uma pata de dois ossos.
use crate::ik::two_bone::{two_bone_ik, Bend, TwoBoneSolution};
use crate::Vec2;

#[derive(Debug, Clone, PartialEq)]
pub struct LegConfig {
    pub name: String,
    /// Quadril relativo ao centro do corpo.
    pub hip_local: Vec2,
    /// Alvo nominal de apoio (`home`) relativo ao centro do corpo.
    pub home_local: Vec2,
    pub l1: f64,
    pub l2: f64,
    /// Bend é relativo à reta quadril -> pé; patas opostas usam sinais contrários.
    pub bend: Bend,
    pub group: String,
    pub step_threshold: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LegMode {
    Stance {
        foot_world: Vec2,
    },
    Swing {
        start: Vec2,
        end: Vec2,
        elapsed: f64,
        duration: f64,
        h_max: f64,
    },
}

impl LegMode {
    #[must_use]
    pub fn foot_world(self) -> Vec2 {
        match self {
            Self::Stance { foot_world } => foot_world,
            Self::Swing {
                start,
                end,
                elapsed,
                duration,
                ..
            } => {
                let t = if duration > 0.0 {
                    (elapsed / duration).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let smooth = t * t * (3.0 - 2.0 * t);
                start.lerp(end, smooth)
            }
        }
    }

    #[must_use]
    pub fn swing_height(self) -> f64 {
        match self {
            Self::Stance { .. } => 0.0,
            Self::Swing {
                elapsed,
                duration,
                h_max,
                ..
            } => {
                if duration <= 0.0 {
                    return 0.0;
                }
                let t = (elapsed / duration).clamp(0.0, 1.0);
                4.0 * h_max * t * (1.0 - t)
            }
        }
    }

    #[must_use]
    pub const fn is_stance(self) -> bool {
        matches!(self, Self::Stance { .. })
    }

    #[must_use]
    pub const fn is_swing(self) -> bool {
        matches!(self, Self::Swing { .. })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Leg {
    pub config: LegConfig,
    pub mode: LegMode,
    pub last_transition_tick: Option<u64>,
    pub transition_count: u64,
    pub last_ik: Option<TwoBoneSolution>,
    // Opt-in research path. Zero is the historical straight swing.
    curve_ratio: f64,
    curve_offset: Vec2,
    swing_delay_ticks: u32,
    // Relative to the neutral home: (PEP, AEP, signed first-cycle lead).
    walk_window: Option<(f64, f64, f64)>,
    first_aep_reduction: f64,
    brake_retarget: Option<BrakeRetarget>,
    // A5 only: applied by the distance-phase forward scheduler.
    walk_swing_scales: Option<(f64, f64)>,
}

/// World-space displacement vectors; translation of the frame leaves them
/// unchanged. The original swing clock and height are retained.
#[derive(Debug, Clone, Copy, PartialEq)]
struct BrakeRetarget {
    elapsed: f64,
    delta: Vec2,
    arc: Vec2,
}

impl Leg {
    #[must_use]
    pub fn new(config: LegConfig, body_pos: Vec2, heading: f64) -> Self {
        let home_world = body_pos.add(config.home_local.rotate(heading));
        Self {
            config,
            mode: LegMode::Stance {
                foot_world: home_world,
            },
            last_transition_tick: None,
            transition_count: 0,
            last_ik: None,
            curve_ratio: 0.0,
            curve_offset: Vec2::ZERO,
            swing_delay_ticks: 0,
            walk_window: None,
            first_aep_reduction: 0.0,
            brake_retarget: None,
            walk_swing_scales: None,
        }
    }

    #[must_use]
    pub fn hip_world(&self, body_pos: Vec2, heading: f64) -> Vec2 {
        body_pos.add(self.config.hip_local.rotate(heading))
    }

    #[must_use]
    pub fn home_world(&self, body_pos: Vec2, heading: f64) -> Vec2 {
        body_pos.add(self.config.home_local.rotate(heading))
    }

    /// Research-only longitudinal foot-placement window in body coordinates.
    /// PEP is the posterior trigger; AEP is the planned anterior target.
    /// The first group may trigger early to establish the alternating phase.
    pub fn configure_walk_window(
        &mut self,
        pep: f64,
        aep: f64,
        startup_lead: f64,
    ) -> Result<(), String> {
        if !self.mode.is_stance()
            || self.transition_count != 0
            || ![pep, aep, startup_lead].iter().all(|v| v.is_finite())
            || pep >= -1e-8
            || aep < 0.0
            || startup_lead.abs() > aep - pep
        {
            return Err("invalid longitudinal walk window".into());
        }
        self.walk_window = Some((pep, aep, startup_lead));
        Ok(())
    }

    /// Shorten only the first forward target; never move an existing anchor.
    pub fn configure_first_aep_reduction(&mut self, reduction: f64) -> Result<(), String> {
        if self.transition_count != 0
            || !self.mode.is_stance()
            || !reduction.is_finite()
            || reduction < 0.0
        {
            return Err("invalid first-cycle AEP reduction".into());
        }
        self.first_aep_reduction = reduction;
        Ok(())
    }

    pub(crate) fn has_walk_window(&self) -> bool {
        self.walk_window.is_some()
    }

    // A foot ahead of home must NOT trigger a new forward step.
    pub(crate) fn walk_needs_step(&self, foot_delta: Vec2, heading: f64) -> Option<bool> {
        self.walk_window.map(|(pep, _, lead)| {
            let trigger = if self.transition_count == 0 {
                (pep + lead).min(-0.5)
            } else {
                pep
            };
            foot_delta.dot(Vec2::from_angle(heading)) < trigger
        })
    }

    pub(crate) fn walk_target(
        &self,
        home: Vec2,
        heading: f64,
        forward_command: bool,
    ) -> Option<Vec2> {
        self.walk_window.map(|(_, aep, _)| {
            let advance = if !forward_command {
                0.0
            } else if self.transition_count == 0 {
                (aep - self.first_aep_reduction).max(0.0)
            } else {
                aep
            };
            home + Vec2::from_angle(heading) * advance
        })
    }

    /// Opt in before walking, with the foot anchored. Ratio is the peak
    /// perpendicular excursion divided by chord length. Negative is inward.
    pub fn configure_swing_curve(&mut self, ratio: f64) -> Result<(), String> {
        if !self.mode.is_stance() || !(-0.25..=0.25).contains(&ratio) {
            return Err("invalid swing curve configuration".into());
        }
        self.curve_ratio = ratio;
        self.curve_offset = Vec2::ZERO;
        Ok(())
    }

    /// A5: configure per-pair lift and nominal duration without changing
    /// any hard speed or reach limit. Existing swings are never retimed.
    pub fn configure_walk_swing_scales(
        &mut self,
        height: f64,
        duration: f64,
    ) -> Result<(), String> {
        if !self.mode.is_stance()
            || self.transition_count != 0
            || !(0.5..=1.0).contains(&height)
            || !(0.75..=1.25).contains(&duration)
        {
            return Err("invalid walk swing scales".into());
        }
        self.walk_swing_scales = Some((height, duration));
        Ok(())
    }

    pub(crate) fn walk_swing_scales(&self) -> Option<(f64, f64)> {
        self.walk_swing_scales
    }

    /// Blend only future placement parameters. Never change an existing
    /// anchor, swing clock, curve offset, IK cache or transition counter.
    pub(crate) fn blend_walk_tuning(&mut self, target: &Self, alpha: f64) -> Result<(), String> {
        if self.config.name != target.config.name
            || self.config.group != target.config.group
            || self.config.hip_local != target.config.hip_local
            || self.config.l1.to_bits() != target.config.l1.to_bits()
            || self.config.l2.to_bits() != target.config.l2.to_bits()
            || self.config.bend != target.config.bend
            || !(0.0..=1.0).contains(&alpha)
        {
            return Err("incompatible walk leg tuning".into());
        }
        let mix = |a: f64, b: f64| if alpha >= 1.0 { b } else { a + (b - a) * alpha };
        let window = match (self.walk_window, target.walk_window) {
            (Some((p, a, l)), Some((q, b, m))) => {
                let result = (mix(p, q), mix(a, b), mix(l, m));
                if result.0 >= -1e-8
                    || result.1 < 0.0
                    || result.2.abs() > result.1 - result.0 + 1e-9
                {
                    return Err("invalid blended longitudinal window".into());
                }
                Some(result)
            }
            (None, None) => None,
            _ => return Err("incompatible walk windows".into()),
        };
        let (h0, d0) = self.walk_swing_scales.unwrap_or((1.0, 1.0));
        let (h1, d1) = target.walk_swing_scales.unwrap_or((1.0, 1.0));
        self.config.home_local = if alpha >= 1.0 {
            target.config.home_local
        } else {
            self.config.home_local.lerp(target.config.home_local, alpha)
        };
        self.config.step_threshold = mix(self.config.step_threshold, target.config.step_threshold);
        self.walk_window = window;
        self.first_aep_reduction = mix(self.first_aep_reduction, target.first_aep_reduction);
        self.curve_ratio = mix(self.curve_ratio, target.curve_ratio);
        // None has special legacy speed-bound semantics: restore it exactly
        // at the endpoint, not Some((1,1)).
        self.walk_swing_scales = if alpha >= 1.0 {
            target.walk_swing_scales
        } else if self.walk_swing_scales.is_none() && target.walk_swing_scales.is_none() {
            None
        } else {
            Some((mix(h0, h1), mix(d0, d1)))
        };
        if alpha >= 1.0 {
            self.swing_delay_ticks = target.swing_delay_ticks;
        }
        Ok(())
    }

    /// Delay lift-off within a reserved group, while the foot remains anchored.
    /// This is opt-in and must be configured before motion.
    pub fn configure_swing_delay(&mut self, ticks: u32) -> Result<(), String> {
        if !self.mode.is_stance() || ticks > 6 {
            return Err("invalid swing delay".into());
        }
        self.swing_delay_ticks = ticks;
        Ok(())
    }

    pub(crate) fn swing_delay(&self, dt: f64) -> f64 {
        f64::from(self.swing_delay_ticks) * dt
    }

    /// A reserved swing with negative elapsed time still bears weight.
    /// The group stays reserved until every scheduled swing has landed.
    #[must_use]
    pub fn has_contact(&self) -> bool {
        self.mode.is_stance()
            || matches!(self.mode, LegMode::Swing { elapsed, .. } if elapsed < 0.0)
    }

    pub(crate) fn planned_curve(&self, start: Vec2, end: Vec2, heading: f64) -> Vec2 {
        if self.curve_ratio.abs() <= 0.0 {
            return Vec2::ZERO;
        }
        let chord = end - start;
        let normal = Vec2::new(-chord.y, chord.x).normalized_or_zero();
        let outward = Vec2::new(0.0, self.config.hip_local.y.signum()).rotate(heading);
        let sign = if normal.dot(outward) < 0.0 { -1.0 } else { 1.0 };
        normal * (sign * chord.len() * self.curve_ratio)
    }

    pub(crate) fn set_swing_offset(&mut self, offset: Vec2) {
        self.curve_offset = offset;
        self.brake_retarget = None;
    }

    /// C1 correction of an airborne swing, without changing its clock,
    /// lift height or contact events. The displacement and velocity
    /// corrections are both zero at the instant of replanning.
    pub(crate) fn retarget_brake_swing(
        &mut self,
        delta: Vec2,
        arc: Vec2,
        dt: f64,
    ) -> Result<(), String> {
        let LegMode::Swing {
            start,
            end,
            elapsed,
            duration,
            h_max,
        } = self.mode
        else {
            return Err("brake retarget requires an airborne foot".into());
        };
        if self.brake_retarget.is_some()
            || elapsed < 0.0
            || duration - elapsed < 2.0 * dt
            || !delta.is_finite()
            || !arc.is_finite()
            || !(end + delta).is_finite()
            || start.dist(end) + 2.0 * self.curve_offset.len() + delta.len() + 2.0 * arc.len()
                > self.max_reach()
        {
            return Err("inadmissible brake retarget".into());
        }
        self.mode = LegMode::Swing {
            start,
            end: end + delta,
            elapsed,
            duration,
            h_max,
        };
        self.brake_retarget = Some(BrakeRetarget {
            elapsed,
            delta,
            arc,
        });
        Ok(())
    }

    #[must_use]
    pub fn foot_world(&self) -> Vec2 {
        let base = self.mode.foot_world();
        match self.mode {
            LegMode::Swing {
                elapsed, duration, ..
            } if self.curve_offset.len() > 0.0 || self.brake_retarget.is_some() => {
                let t = if duration > 0.0 {
                    (elapsed / duration).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                // 16 t²(1-t)²: zero endpoint velocity, unit midpoint.
                let bump = |x: f64| 16.0 * x * x * (1.0 - x) * (1.0 - x);
                let smooth = |x: f64| x * x * (3.0 - 2.0 * x);
                let mut point = base + self.curve_offset * bump(t);
                if let Some(edit) = self.brake_retarget {
                    let u = ((elapsed - edit.elapsed) / (duration - edit.elapsed)).clamp(0.0, 1.0);
                    // The base interpolation uses the new end. Subtract
                    // its premature correction, then apply a fresh blend
                    // over the remaining time, with unchanged touchdown.
                    point = point + edit.delta * (smooth(u) - smooth(t)) + edit.arc * bump(u);
                }
                point
            }
            _ => base,
        }
    }

    #[must_use]
    pub fn max_reach(&self) -> f64 {
        self.config.l1 + self.config.l2 - 1e-9
    }

    /// Resolve IK sem alterar a âncora do pé em stance.
    pub fn solve_ik(&mut self, body_pos: Vec2, heading: f64) -> Result<TwoBoneSolution, String> {
        let root = self.hip_world(body_pos, heading);
        let target = self.foot_world();
        let solution = two_bone_ik(
            root,
            self.config.l1,
            self.config.l2,
            target,
            self.config.bend,
        )
        .map_err(|e| format!("{}: {e}", self.config.name))?;
        self.last_ik = Some(solution);
        Ok(solution)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;
    use crate::ik::two_bone::Bend;
    use core::f64::consts::FRAC_PI_2;

    fn config() -> LegConfig {
        LegConfig {
            name: "L1".to_string(),
            hip_local: Vec2::new(10.0, -5.0),
            home_local: Vec2::new(20.0, -25.0),
            l1: 20.0,
            l2: 20.0,
            bend: Bend::Left,
            group: "A".to_string(),
            step_threshold: 10.0,
        }
    }

    #[test]
    fn brake_retarget_preserves_position_and_velocity_and_new_touchdown() {
        let mut leg = Leg::new(config(), Vec2::ZERO, 0.0);
        let start = Vec2::new(0.0, 0.0);
        let end = Vec2::new(20.0, 0.0);
        let elapsed = 0.2;
        let duration = 0.5;
        leg.mode = LegMode::Swing {
            start,
            end,
            elapsed,
            duration,
            h_max: 8.0,
        };
        leg.set_swing_offset(Vec2::new(0.0, 2.0));
        let old = leg.clone();
        let delta = Vec2::new(1.0, 2.0);
        leg.retarget_brake_swing(delta, Vec2::new(0.0, 1.0), 1.0 / 60.0)
            .expect("retarget");
        assert!(old.foot_world().dist(leg.foot_world()) < 1e-9);
        let at = |mut leg: Leg, time| {
            if let LegMode::Swing { elapsed, .. } = &mut leg.mode {
                *elapsed = time;
            }
            leg.foot_world()
        };
        let epsilon = 1e-6;
        let old_velocity =
            (at(old.clone(), elapsed + epsilon) - at(old.clone(), elapsed)) * (1.0 / epsilon);
        let new_velocity =
            (at(leg.clone(), elapsed + epsilon) - at(leg.clone(), elapsed)) * (1.0 / epsilon);
        assert!(old_velocity.dist(new_velocity) < 1e-3);
        assert!(at(leg, duration).dist(end + delta) < 1e-9);
    }

    #[test]
    fn longitudinal_window_does_not_retrigger_an_advanced_foot() {
        let mut leg = Leg::new(config(), Vec2::ZERO, 0.0);
        leg.configure_walk_window(-12.0, 20.0, 0.0).expect("window");
        assert_eq!(leg.walk_needs_step(Vec2::new(19.0, 0.0), 0.0), Some(false));
        assert_eq!(leg.walk_needs_step(Vec2::new(-13.0, 0.0), 0.0), Some(true));
        assert_eq!(leg.walk_needs_step(Vec2::new(-11.0, 0.0), 0.0), Some(false));
        let home = Vec2::new(20.0, -25.0);
        assert_eq!(
            leg.walk_target(home, 0.0, true),
            Some(Vec2::new(40.0, -25.0))
        );
        assert_eq!(leg.walk_target(home, 0.0, false), Some(home));
    }

    #[test]
    fn signed_startup_phase_and_short_first_target_are_one_shot() {
        let mut leg = Leg::new(config(), Vec2::ZERO, 0.0);
        leg.configure_walk_window(-12.0, 20.0, -8.0)
            .expect("delayed group");
        leg.configure_first_aep_reduction(5.0).expect("first step");
        let home = leg.config.home_local;
        assert_eq!(leg.walk_needs_step(Vec2::new(-15.0, 0.0), 0.0), Some(false));
        assert_eq!(leg.walk_needs_step(Vec2::new(-21.0, 0.0), 0.0), Some(true));
        assert_eq!(
            leg.walk_target(home, 0.0, true),
            Some(home + Vec2::new(15.0, 0.0))
        );
        leg.transition_count = 2;
        assert_eq!(leg.walk_needs_step(Vec2::new(-15.0, 0.0), 0.0), Some(true));
        assert_eq!(
            leg.walk_target(home, 0.0, true),
            Some(home + Vec2::new(20.0, 0.0))
        );
        assert_eq!(leg.walk_target(home, 0.0, false), Some(home));
    }

    #[test]
    fn hip_and_home_rotate_into_world_at_ninety_degrees() {
        let leg = Leg::new(config(), Vec2::ZERO, FRAC_PI_2);
        let hip = leg.hip_world(Vec2::ZERO, FRAC_PI_2);
        let home = leg.home_world(Vec2::ZERO, FRAC_PI_2);
        assert!(approx_eq(hip.x, 5.0, 1e-12));
        assert!(approx_eq(hip.y, 10.0, 1e-12));
        assert!(approx_eq(home.x, 25.0, 1e-12));
        assert!(approx_eq(home.y, 20.0, 1e-12));
    }

    #[test]
    fn stance_foot_does_not_follow_the_body() {
        let leg = Leg::new(config(), Vec2::ZERO, 0.0);
        let foot = leg.foot_world();
        assert!(approx_eq(foot.x, 20.0, 1e-12));
        assert!(approx_eq(foot.y, -25.0, 1e-12));
    }

    #[test]
    fn smoothstep_has_zero_velocity_at_both_ends() {
        let a = Vec2::ZERO;
        let b = Vec2::new(10.0, 0.0);
        let start = LegMode::Swing {
            start: a,
            end: b,
            elapsed: 0.0,
            duration: 1.0,
            h_max: 5.0,
        };
        let end = LegMode::Swing {
            start: a,
            end: b,
            elapsed: 1.0,
            duration: 1.0,
            h_max: 5.0,
        };
        assert!(start.foot_world().dist(a) < 1e-12);
        assert!(end.foot_world().dist(b) < 1e-12);
        assert!(approx_eq(start.swing_height(), 0.0, 1e-12));
        assert!(approx_eq(end.swing_height(), 0.0, 1e-12));
    }
}
