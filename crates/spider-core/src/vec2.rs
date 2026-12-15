//! Vetor 2D (x para a direita, y para baixo).
use core::ops::{Add, Mul, Neg, Sub};

#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    // Nome `add` exigido pela spec (os operadores `+`/`-` delegam para estes métodos).
    #[allow(clippy::should_implement_trait)]
    #[must_use]
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
    #[allow(clippy::should_implement_trait)]
    #[must_use]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
    #[must_use]
    pub fn scale(self, k: f64) -> Self {
        Self::new(self.x * k, self.y * k)
    }
    #[must_use]
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y
    }
    /// Produto vetorial escalar 2D: `a.x*b.y - a.y*b.x`.
    /// Positivo quando `o` está horário (na tela) em relação a `self`.
    #[must_use]
    pub fn cross(self, o: Self) -> f64 {
        self.x * o.y - self.y * o.x
    }
    #[must_use]
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    #[must_use]
    pub fn dist(self, o: Self) -> f64 {
        self.sub(o).len()
    }
    /// Vetor unitário, ou zero se o comprimento for 0 / não finito (nunca NaN).
    #[must_use]
    pub fn normalized_or_zero(self) -> Self {
        let l = self.len();
        if l.is_finite() && l > 0.0 {
            Self::new(self.x / l, self.y / l)
        } else {
            Self::ZERO
        }
    }
    /// Rotação por `a` radianos (horário na tela).
    #[must_use]
    pub fn rotate(self, a: f64) -> Self {
        let (s, c) = a.sin_cos();
        Self::new(self.x * c - self.y * s, self.x * s + self.y * c)
    }
    #[must_use]
    pub fn from_angle(a: f64) -> Self {
        let (s, c) = a.sin_cos();
        Self::new(c, s)
    }
    /// Ângulo do vetor, `atan2(y, x)`, em `(-π, π]`.
    #[must_use]
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
    #[must_use]
    pub fn lerp(self, o: Self, t: f64) -> Self {
        self.add(o.sub(self).scale(t))
    }
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::add(self, o)
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::sub(self, o)
    }
}
impl Mul<f64> for Vec2 {
    type Output = Vec2;
    fn mul(self, k: f64) -> Vec2 {
        self.scale(k)
    }
}
impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;
    use core::f64::consts::{FRAC_PI_2, PI};
    use proptest::prelude::*;

    fn veq(a: Vec2, b: Vec2) -> bool {
        approx_eq(a.x, b.x, 1e-12) && approx_eq(a.y, b.y, 1e-12)
    }

    #[test]
    fn basic_ops() {
        let a = Vec2::new(3.0, 4.0);
        let b = Vec2::new(1.0, -2.0);
        assert!(veq(a.add(b), Vec2::new(4.0, 2.0)));
        assert!(veq(a.sub(b), Vec2::new(2.0, 6.0)));
        assert!(veq(a.scale(2.0), Vec2::new(6.0, 8.0)));
        assert!(approx_eq(a.dot(b), -5.0, 1e-12));
        assert!(approx_eq(a.len(), 5.0, 1e-12));
        assert!(veq(a.lerp(b, 0.5), Vec2::new(2.0, 1.0)));
    }

    #[test]
    fn cross_sign_y_down() {
        // (1,0) -> (0,1): na tela, (0,1) aponta para baixo = horário a partir de (1,0).
        assert!(approx_eq(
            Vec2::new(1.0, 0.0).cross(Vec2::new(0.0, 1.0)),
            1.0,
            1e-12
        ));
    }

    #[test]
    fn rotate_is_clockwise_on_screen() {
        assert!(veq(
            Vec2::new(1.0, 0.0).rotate(FRAC_PI_2),
            Vec2::new(0.0, 1.0)
        ));
        assert!(veq(Vec2::new(1.0, 0.0).rotate(PI), Vec2::new(-1.0, 0.0)));
        assert!(veq(Vec2::from_angle(FRAC_PI_2), Vec2::new(0.0, 1.0)));
    }

    #[test]
    fn normalize_zero_is_zero_not_nan() {
        let n = Vec2::ZERO.normalized_or_zero();
        assert!(veq(n, Vec2::ZERO));
        // Subnormal: 1/len estouraria para infinito; dividir por componente evita isso.
        let n = Vec2::new(1e-320, 0.0).normalized_or_zero();
        assert!(n.is_finite() && approx_eq(n.len(), 1.0, 1e-12));
        assert!(veq(
            Vec2::new(f64::NAN, 1.0).normalized_or_zero(),
            Vec2::ZERO
        ));
    }

    proptest! {
        #[test]
        fn normalized_has_unit_or_zero_len(x in -1e6f64..1e6, y in -1e6f64..1e6) {
            let n = Vec2::new(x, y).normalized_or_zero();
            prop_assert!(n.is_finite());
            let l = n.len();
            prop_assert!(approx_eq(l, 1.0, 1e-12) || approx_eq(l, 0.0, 0.0));
        }

        #[test]
        fn rotate_preserves_length(x in -1e3f64..1e3, y in -1e3f64..1e3, a in -10.0f64..10.0) {
            let v = Vec2::new(x, y);
            prop_assert!(approx_eq(v.rotate(a).len(), v.len(), 1e-9));
        }
    }
}
