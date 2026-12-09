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

    #[must_use]
    pub fn foot_world(&self) -> Vec2 {
        self.mode.foot_world()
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
