//! PCG-XSH-RR 64/32 próprio (sem a crate `rand`, cuja sequência pode mudar entre versões).

const MULT: u64 = 6_364_136_223_846_793_005;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Pcg32 {
    state: u64,
    inc: u64,
}

impl Pcg32 {
    /// Seed e stream no estilo do `pcg32_srandom_r` de referência.
    #[must_use]
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut r = Self {
            state: 0,
            inc: (stream << 1) | 1,
        };
        r.next_u32();
        r.state = r.state.wrapping_add(seed);
        r.next_u32();
        r
    }

    #[must_use]
    pub fn from_seed(seed: u64) -> Self {
        Self::new(seed, 54)
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(MULT).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Uniforme em `[0, 1)` com 53 bits de mantissa.
    pub fn next_f64(&mut self) -> f64 {
        let hi = u64::from(self.next_u32() >> 5); // 27 bits
        let lo = u64::from(self.next_u32() >> 6); // 26 bits
        ((hi << 26) | lo) as f64 / (1u64 << 53) as f64
    }

    /// Uniforme em `[a, b)`. Se `a >= b` (ou não finito), devolve `a`.
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        if !a.is_finite() || !b.is_finite() || a >= b {
            return a;
        }
        let v = a + self.next_f64() * (b - a);
        if v >= b {
            a
        } else {
            v
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Vetor de referência oficial do `pcg32-demo` (seed 42, stream 54).
    #[test]
    fn reference_vector() {
        let mut r = Pcg32::new(42, 54);
        let got: Vec<u32> = (0..6).map(|_| r.next_u32()).collect();
        assert_eq!(
            got,
            vec![
                0xa15c_02b7,
                0x7b47_f409,
                0xba1d_3330,
                0x83d2_f293,
                0xbfa4_784b,
                0xcbed_606e
            ]
        );
    }

    #[test]
    fn different_seeds_differ() {
        let mut a = Pcg32::from_seed(1);
        let mut b = Pcg32::from_seed(2);
        assert_ne!(a.next_u32(), b.next_u32());
    }

    #[test]
    fn range_degenerate_does_not_panic() {
        let mut r = Pcg32::from_seed(7);
        assert!(crate::approx_eq(r.range(3.0, 3.0), 3.0, 0.0));
        assert!(crate::approx_eq(r.range(5.0, 1.0), 5.0, 0.0));
    }

    proptest! {
        #[test]
        fn same_seed_same_sequence(seed in any::<u64>(), stream in any::<u64>()) {
            let mut a = Pcg32::new(seed, stream);
            let mut b = Pcg32::new(seed, stream);
            for _ in 0..32 {
                prop_assert_eq!(a.next_u32(), b.next_u32());
            }
        }

        #[test]
        fn range_stays_in_half_open(seed in any::<u64>(), a in -1e6f64..1e6, w in 1e-9f64..1e6) {
            let b = a + w;
            let mut r = Pcg32::from_seed(seed);
            for _ in 0..64 {
                let v = r.range(a, b);
                prop_assert!(v >= a && v < b, "v={v} fora de [{a},{b})");
            }
        }

        #[test]
        fn next_f64_in_unit(seed in any::<u64>()) {
            let mut r = Pcg32::from_seed(seed);
            for _ in 0..64 {
                let v = r.next_f64();
                prop_assert!((0.0..1.0).contains(&v));
            }
        }
    }
}
