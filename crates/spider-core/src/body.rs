//! Corpo móvel com cinemática de monociclo.
use crate::angle::normalize;
use crate::Vec2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyLimits {
    /// Aceleração longitudinal máxima, em px/s².
    pub max_accel: f64,
    /// Optional braking limit. None uses the historical symmetric limit.
    pub max_decel: Option<f64>,
    /// Velocidade angular máxima, em rad/s.
    pub max_omega: f64,
}

impl BodyLimits {
    #[must_use]
    pub fn deceleration(self) -> f64 {
        self.max_decel.unwrap_or(self.max_accel)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub pos: Vec2,
    /// Ângulo horário na tela, conforme SPEC.md.
    pub heading: f64,
    /// Velocidade longitudinal assinada, em px/s.
    pub vel: f64,
    /// Velocidade angular, em rad/s.
    pub omega: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyError {
    InvalidDt,
    InvalidLimits,
    NonFiniteInput,
    NonFiniteResult,
}

impl Body {
    #[must_use]
    pub const fn new(pos: Vec2, heading: f64) -> Self {
        Self {
            pos,
            heading,
            vel: 0.0,
            omega: 0.0,
        }
    }

    /// Velocidade translacional no referencial do mundo.
    #[must_use]
    pub fn vel_world(self) -> Vec2 {
        Vec2::from_angle(self.heading).scale(self.vel)
    }

    /// Atualiza um tick. A posição usa o heading do início do tick; depois o heading gira.
    /// A velocidade linear se aproxima do comando respeitando os limites de aceleração e frenagem.
    pub fn update(
        &mut self,
        desired_v: f64,
        desired_omega: f64,
        dt: f64,
        limits: BodyLimits,
    ) -> Result<(), BodyError> {
        if !(dt.is_finite() && dt > 0.0) {
            return Err(BodyError::InvalidDt);
        }
        if !(limits.max_accel.is_finite()
            && limits.max_accel > 0.0
            && limits.deceleration().is_finite()
            && limits.deceleration() > 0.0
            && limits.max_omega.is_finite()
            && limits.max_omega > 0.0)
        {
            return Err(BodyError::InvalidLimits);
        }
        if !(self.pos.is_finite()
            && self.heading.is_finite()
            && self.vel.is_finite()
            && self.omega.is_finite()
            && desired_v.is_finite()
            && desired_omega.is_finite())
        {
            return Err(BodyError::NonFiniteInput);
        }

        // Calcular em variáveis locais torna o tick atômico: uma operação que
        // transborde não deixa metade do estado do corpo atualizada.
        // Preserve the legacy arithmetic for equal limits. With asymmetric
        // limits, a reversal brakes to zero before accelerating backwards.
        let decel = limits.deceleration();
        let reversing = self.vel * desired_v < 0.0;
        let braking = reversing || desired_v.abs() < self.vel.abs();
        let asymmetric = (decel - limits.max_accel).abs() > 0.0;
        let target = if asymmetric && reversing {
            0.0
        } else {
            desired_v
        };
        let rate = if asymmetric && braking {
            decel
        } else {
            limits.max_accel
        };
        let max_dv = rate * dt;
        let dv = (target - self.vel).clamp(-max_dv, max_dv);
        let next_vel = self.vel + dv;
        let next_omega = desired_omega.clamp(-limits.max_omega, limits.max_omega);
        let next_pos = self
            .pos
            .add(Vec2::from_angle(self.heading).scale(next_vel * dt));
        let next_heading = normalize(self.heading + next_omega * dt);
        if !(max_dv.is_finite()
            && next_vel.is_finite()
            && next_omega.is_finite()
            && next_pos.is_finite()
            && next_heading.is_finite())
        {
            return Err(BodyError::NonFiniteResult);
        }

        self.vel = next_vel;
        self.omega = next_omega;
        self.pos = next_pos;
        self.heading = next_heading;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;
    use core::f64::consts::FRAC_PI_2;

    const LIMITS: BodyLimits = BodyLimits {
        max_accel: 10.0,
        max_decel: None,
        max_omega: 1.0,
    };

    #[test]
    fn stopped_body_does_not_move() {
        let mut b = Body::new(Vec2::new(4.0, 7.0), 0.0);
        b.update(0.0, 0.0, 1.0 / 60.0, LIMITS).expect("tick válido");
        assert!(b.pos.dist(Vec2::new(4.0, 7.0)) < 1e-12);
        assert!(approx_eq(b.vel, 0.0, 1e-12));
    }

    #[test]
    fn acceleration_is_limited() {
        let mut b = Body::new(Vec2::ZERO, 0.0);
        b.update(100.0, 0.0, 0.1, LIMITS).expect("tick válido");
        assert!(approx_eq(b.vel, 1.0, 1e-12));
        assert!(approx_eq(b.pos.x, 0.1, 1e-12));
    }

    #[test]
    fn heading_of_ninety_degrees_moves_down_screen() {
        let mut b = Body::new(Vec2::ZERO, FRAC_PI_2);
        b.update(10.0, 0.0, 0.1, LIMITS).expect("tick válido");
        assert!(approx_eq(b.pos.x, 0.0, 1e-12));
        assert!(approx_eq(b.pos.y, 0.1, 1e-12));
    }

    #[test]
    fn omega_is_clamped_and_heading_normalized() {
        let mut b = Body::new(Vec2::ZERO, 3.0);
        b.update(0.0, 10.0, 0.5, LIMITS).expect("tick válido");
        assert!(approx_eq(b.omega, 1.0, 1e-12));
        assert!(approx_eq(b.heading, -2.783_185_307_179_586_2, 1e-12));
    }

    #[test]
    fn independent_brake_reduces_speed_in_both_directions() {
        let limits = BodyLimits {
            max_decel: Some(50.0),
            ..LIMITS
        };
        for sign in [-1.0, 1.0] {
            let mut body = Body::new(Vec2::ZERO, 0.0);
            body.update(100.0 * sign, 0.0, 0.1, limits)
                .expect("acceleration");
            assert!(approx_eq(body.vel, sign, 1e-12));
            body.vel = 9.0 * sign;
            body.update(0.0, 0.0, 0.1, limits).expect("braking");
            assert!(approx_eq(body.vel, 4.0 * sign, 1e-12));
            body.update(-100.0 * sign, 0.0, 0.1, limits)
                .expect("reversal brake");
            assert!(approx_eq(body.vel, 0.0, 1e-12));
            body.update(-100.0 * sign, 0.0, 0.1, limits)
                .expect("reversal acceleration");
            assert!(approx_eq(body.vel, -sign, 1e-12));
        }
    }

    #[test]
    fn omitted_and_equal_brake_limits_replay_identically() {
        let mut implicit = Body::new(Vec2::ZERO, 0.0);
        let mut explicit = implicit;
        let equal = BodyLimits {
            max_decel: Some(LIMITS.max_accel),
            ..LIMITS
        };
        for speed in [8.0, 8.0, -8.0, -8.0, -3.0, 0.0, 8.0] {
            implicit.update(speed, 0.1, 0.15, LIMITS).expect("default");
            explicit.update(speed, 0.1, 0.15, equal).expect("explicit");
            assert_eq!(implicit, explicit);
        }
    }

    #[test]
    fn invalid_dt_is_rejected() {
        let mut b = Body::new(Vec2::ZERO, 0.0);
        assert_eq!(b.update(0.0, 0.0, 0.0, LIMITS), Err(BodyError::InvalidDt));
    }

    #[test]
    fn overflow_does_not_partially_mutate_body() {
        let mut b = Body::new(Vec2::ZERO, 0.0);
        let before = b;
        assert_eq!(
            b.update(f64::MAX, 0.0, f64::MAX, LIMITS),
            Err(BodyError::NonFiniteResult)
        );
        assert_eq!(b, before);
    }
}
