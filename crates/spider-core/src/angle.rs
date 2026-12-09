//! Ângulos em radianos, positivo = horário na tela (y para baixo).
use core::f64::consts::{PI, TAU};

/// Normaliza para `(-π, π]`.
#[must_use]
pub fn normalize(a: f64) -> f64 {
    if !a.is_finite() {
        return 0.0;
    }
    let mut r = a % TAU;
    if r > PI {
        r -= TAU;
    } else if r <= -PI {
        r += TAU;
    }
    r
}

#[must_use]
pub fn deg_to_rad(d: f64) -> f64 {
    d.to_radians()
}

#[must_use]
pub fn rad_to_deg(r: f64) -> f64 {
    r.to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;

    #[test]
    fn normalize_range() {
        assert!(approx_eq(normalize(3.0 * PI), PI, 1e-12));
        assert!(approx_eq(normalize(-PI), PI, 1e-12));
        assert!(approx_eq(normalize(TAU + 0.5), 0.5, 1e-12));
        assert!(approx_eq(normalize(f64::NAN), 0.0, 0.0));
    }
}
