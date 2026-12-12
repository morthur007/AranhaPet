//! Controlador motor persistente, sem alterar o scheduler legado do core.
use serde::Deserialize;
use spider_core::{FrameReport, Simulation};

const STOP_EPS: f64 = 1e-8;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MotorConfig {
    pub cw: String,
    pub ccw: String,
    pub max_prepare_ticks: u64,
    pub max_recover_ticks: u64,
    pub prepare_home_tolerance: f64,
    pub max_stationary_omega: f64,
    pub alignment_tolerance_rad: f64,
}

impl MotorConfig {
    pub fn validate(&self, max_omega: f64) -> Result<(), String> {
        if self.cw.is_empty()
            || self.ccw.is_empty()
            || self.cw == self.ccw
            || self.max_prepare_ticks == 0
            || self.max_recover_ticks == 0
            || !(self.prepare_home_tolerance.is_finite()
                && self.prepare_home_tolerance > 0.0
                && self.prepare_home_tolerance <= 1e-9
                && self.max_stationary_omega.is_finite()
                && self.max_stationary_omega > STOP_EPS
                && self.max_stationary_omega <= max_omega
                && self.max_stationary_omega <= 0.30
                && self.alignment_tolerance_rad.is_finite()
                && self.alignment_tolerance_rad > STOP_EPS
                && self.alignment_tolerance_rad <= 1e-6)
        {
            return Err("configuração candidata do motor inválida".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotorIntent {
    Walk { v: f64, omega: f64 },
    Turn { omega: f64 },
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotorPhase {
    Walking,
    Braking,
    PrepareTurn,
    Turning,
    Recover,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MotorController {
    config: MotorConfig,
    phase: MotorPhase,
    phase_ticks: u64,
    clockwise: Option<bool>,
    first_swing_started: bool,
}

impl MotorController {
    pub fn new(config: MotorConfig, sim: &Simulation) -> Result<Self, String> {
        config.validate(sim.body_limits.max_omega)?;
        if config.prepare_home_tolerance > sim.gait.settle_threshold
            || [&config.cw, &config.ccw]
                .iter()
                .any(|name| !sim.gait.groups.iter().any(|g| &g.name == *name))
        {
            return Err("configuração do motor incompatível com a espécie".into());
        }
        Ok(Self {
            config,
            phase: MotorPhase::Walking,
            phase_ticks: 0,
            clockwise: None,
            first_swing_started: false,
        })
    }

    #[must_use]
    pub const fn phase(&self) -> MotorPhase {
        self.phase
    }

    fn enter(&mut self, phase: MotorPhase) {
        if self.phase != phase {
            self.phase = phase;
            self.phase_ticks = 0;
        }
    }

    fn ready(&self, sim: &Simulation) -> bool {
        let entry = sim.turn_entry();
        entry.settled && entry.max_home_error <= self.config.prepare_home_tolerance
    }

    // No commit of an invalid rotational frame. The ordinary walking path
    // retains its legacy error/report contract and avoids a simulation clone.
    fn checked(
        sim: &mut Simulation,
        step: impl FnOnce(&mut Simulation) -> Result<FrameReport, String>,
    ) -> Result<FrameReport, String> {
        let mut candidate = sim.clone();
        let frame = step(&mut candidate)?;
        if !frame.violations.is_empty() {
            return Err(format!(
                "motor tick {} rejected: {:?}",
                frame.tick, frame.violations
            ));
        }
        *sim = candidate;
        Ok(frame)
    }

    fn recenter(
        &mut self,
        sim: &mut Simulation,
        phase: MotorPhase,
        limit: u64,
    ) -> Result<FrameReport, String> {
        self.enter(phase);
        if self.phase_ticks >= limit {
            return Err(format!("motor {phase:?} timeout at tick {}", sim.tick));
        }
        let tolerance = self.config.prepare_home_tolerance;
        Self::checked(sim, |s| s.step_precise_turn_prepare(tolerance))
    }

    /// Exactly one simulation tick on success. Reversal or cancellation
    /// completes recovery before accepting a new yaw or translation request.
    /// A failed rotational tick preserves both controller and simulation.
    pub fn step(
        &mut self,
        sim: &mut Simulation,
        intent: MotorIntent,
    ) -> Result<FrameReport, String> {
        let mut next = self.clone();
        let frame = next.step_inner(sim, intent)?;
        next.phase_ticks += 1;
        *self = next;
        Ok(frame)
    }

    fn step_inner(
        &mut self,
        sim: &mut Simulation,
        intent: MotorIntent,
    ) -> Result<FrameReport, String> {
        let requested = match intent {
            MotorIntent::Turn { omega } if omega.is_finite() => Some(omega.clamp(
                -self.config.max_stationary_omega,
                self.config.max_stationary_omega,
            )),
            MotorIntent::Walk { v, omega } if v.is_finite() && omega.is_finite() => None,
            MotorIntent::Stop => None,
            _ => return Err("comando motor não finito".into()),
        };
        let direction = requested.filter(|w| w.abs() > STOP_EPS).map(|w| w > 0.0);
        if (self.phase == MotorPhase::Turning && direction != self.clockwise)
            || (self.phase == MotorPhase::PrepareTurn && direction.is_none())
        {
            self.enter(MotorPhase::Recover);
        }
        if self.phase == MotorPhase::Recover {
            if !self.ready(sim) {
                return self.recenter(sim, MotorPhase::Recover, self.config.max_recover_ticks);
            }
            self.enter(MotorPhase::Walking);
            self.clockwise = None;
            self.first_swing_started = false;
        }
        if let Some(omega) = requested {
            if sim.body.vel.abs() > STOP_EPS || direction.is_none() {
                self.enter(MotorPhase::Braking);
                return Self::checked(sim, |s| s.step(0.0, 0.0));
            }
            if self.phase != MotorPhase::Turning {
                if !self.ready(sim) {
                    return self.recenter(
                        sim,
                        MotorPhase::PrepareTurn,
                        self.config.max_prepare_ticks,
                    );
                }
                self.enter(MotorPhase::Turning);
                self.clockwise = direction;
                self.first_swing_started = false;
            }
            let frame = if self.first_swing_started {
                Self::checked(sim, |s| s.step(0.0, omega))?
            } else {
                let group = if omega > 0.0 {
                    &self.config.cw
                } else {
                    &self.config.ccw
                };
                sim.step_with_strict_turn_group(omega, group)?
            };
            self.first_swing_started |= frame.active_group.is_some();
            return Ok(frame);
        }
        self.enter(MotorPhase::Walking);
        self.clockwise = None;
        self.first_swing_started = false;
        match intent {
            MotorIntent::Walk { v, omega } => sim.step(v, omega),
            MotorIntent::Stop => sim.step(0.0, 0.0),
            MotorIntent::Turn { .. } => Err("comando motor inconsistente".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_species;
    use spider_core::{Body, BodyLimits, Vec2};
    use std::path::Path;

    fn setup() -> (MotorController, Simulation) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let species = load_species(&root.join("species/generic.ron")).expect("species");
        let sim = Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: species.nav.max_accel,
                max_decel: species.nav.max_decel,
                max_omega: species.nav.max_omega,
            },
            species.gait,
            1.0 / 60.0,
        )
        .expect("sim");
        let cfg = ron::from_str(include_str!("../../../species/motor/generic.ron"))
            .expect("motor config");
        (MotorController::new(cfg, &sim).expect("motor"), sim)
    }

    #[test]
    fn motor_walk_is_exactly_the_legacy_trajectory() {
        let (mut motor, mut sim) = setup();
        let mut legacy = sim.clone();
        for _ in 0..180 {
            let frame = motor
                .step(
                    &mut sim,
                    MotorIntent::Walk {
                        v: 45.0,
                        omega: 0.0,
                    },
                )
                .expect("walk");
            assert_eq!(frame, legacy.step(45.0, 0.0).expect("legacy"));
        }
        assert_eq!(sim, legacy);
    }

    #[test]
    fn residual_entries_brake_prepare_turn_and_recover() {
        for (v, ticks) in [(35.0, 60), (45.0, 120)] {
            for sign in [-1.0, 1.0] {
                let (mut motor, mut sim) = setup();
                for _ in 0..ticks {
                    sim.step(v, 0.0).expect("walk");
                }
                let mut first = None;
                let mut angle = 0.0;
                let mut stopped_at = None;
                for _ in 0..1200 {
                    let dt = sim.dt;
                    let rate = 0.3_f64.min((std::f64::consts::PI - angle) / dt);
                    if rate <= STOP_EPS {
                        break;
                    }
                    let frame = motor
                        .step(&mut sim, MotorIntent::Turn { omega: sign * rate })
                        .expect("turn");
                    assert!(frame.violations.is_empty());
                    if motor.phase() == MotorPhase::Turning {
                        let start = *stopped_at.get_or_insert(frame.body.pos);
                        assert!(frame.body.pos.dist(start) < 1e-9);
                        if first.is_none() {
                            first = frame.active_group.clone();
                        }
                        angle += frame.body.omega.abs() * dt;
                    }
                }
                assert!((angle - std::f64::consts::PI).abs() < 1e-8);
                assert_eq!(first.as_deref(), Some(if sign > 0.0 { "A" } else { "B" }));
                for _ in 0..300 {
                    let frame = motor.step(&mut sim, MotorIntent::Stop).expect("recover");
                    assert!(frame.violations.is_empty());
                    if motor.phase() == MotorPhase::Walking {
                        break;
                    }
                }
                assert_eq!(motor.phase(), MotorPhase::Walking);
                assert!(sim.turn_entry().max_home_error <= 1e-9);
            }
        }
    }

    #[test]
    fn reversal_does_not_apply_opposite_yaw_during_active_swing() {
        let (mut motor, mut sim) = setup();
        for _ in 0..300 {
            let frame = motor
                .step(&mut sim, MotorIntent::Turn { omega: 0.3 })
                .expect("turn");
            if frame.active_group.is_some() {
                break;
            }
        }
        assert!(sim.turn_entry().active_group.is_some());
        let frame = motor
            .step(&mut sim, MotorIntent::Turn { omega: -0.3 })
            .expect("reverse");
        assert_eq!(motor.phase(), MotorPhase::Recover);
        assert!(frame.body.omega.abs() <= STOP_EPS);
        let mut reversed = false;
        for _ in 0..400 {
            let frame = motor
                .step(&mut sim, MotorIntent::Turn { omega: -0.3 })
                .expect("reverse");
            if frame.body.omega < -STOP_EPS {
                reversed = true;
                break;
            }
        }
        assert!(reversed);
    }

    #[test]
    fn rejected_command_preserves_state() {
        let (mut motor, mut sim) = setup();
        let before = (motor.clone(), sim.clone());
        assert!(motor
            .step(&mut sim, MotorIntent::Turn { omega: f64::NAN })
            .is_err());
        assert_eq!((motor, sim), before);
    }
}
