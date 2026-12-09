//! IK de 2 ossos pela lei dos cossenos (ver SPEC).
use super::IkError;
use crate::Vec2;

/// Folga do clamp de alcance (ver SPEC).
pub const EPS: f64 = 1e-9;

/// Lado do cotovelo olhando da raiz para o alvo (ver SPEC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bend {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoBoneSolution {
    pub joint: Vec2,
    pub foot: Vec2,
    pub reached: bool,
}

/// Resolve a cadeia `root -> joint -> foot` com ossos `l1`, `l2` mirando em `target`.
///
/// # Errors
/// `InvalidLength` se `l1`/`l2` não forem finitos e > 0; `NonFinite` se `root`/`target` não forem finitos.
pub fn two_bone_ik(
    root: Vec2,
    l1: f64,
    l2: f64,
    target: Vec2,
    bend: Bend,
) -> Result<TwoBoneSolution, IkError> {
    if !(l1.is_finite() && l2.is_finite() && l1 > 0.0 && l2 > 0.0) {
        return Err(IkError::InvalidLength);
    }
    if !(root.is_finite() && target.is_finite()) {
        return Err(IkError::NonFinite);
    }

    let to_target = target.sub(root);
    let d_raw = to_target.len();
    let dir_angle = if d_raw > 0.0 { to_target.angle() } else { 0.0 };

    let mut lo = (l1 - l2).abs() + EPS;
    let mut hi = l1 + l2 - EPS;
    if lo > hi {
        // l2 (ou l1) minúsculo: o intervalo inverteria; colapsa em um ponto.
        lo = l1.max(l2);
        hi = lo;
    }
    let d = d_raw.clamp(lo, hi);
    let reached = d_raw >= lo && d_raw <= hi;

    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
    let a = cos_a.acos();
    let shoulder = match bend {
        Bend::Left => dir_angle - a,
        Bend::Right => dir_angle + a,
    };

    let joint = root.add(Vec2::from_angle(shoulder).scale(l1));
    let foot = root.add(Vec2::from_angle(dir_angle).scale(d));
    Ok(TwoBoneSolution {
        joint,
        foot,
        reached,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;
    use crate::invariants::check_two_bone;
    use core::f64::consts::{FRAC_1_SQRT_2, PI, SQRT_2};
    use proptest::prelude::*;

    const O: Vec2 = Vec2::ZERO;

    fn solve(root: Vec2, l1: f64, l2: f64, t: Vec2, b: Bend) -> TwoBoneSolution {
        two_bone_ik(root, l1, l2, t, b).expect("entrada válida")
    }
    fn near(a: Vec2, x: f64, y: f64, tol: f64) -> bool {
        approx_eq(a.x, x, tol) && approx_eq(a.y, y, tol)
    }

    // ---- unitários, valores à mão (l1 = l2 = 1, alvo em (√2, 0)) ----

    #[test]
    fn reachable_left_elbow_goes_up_on_screen() {
        let s = solve(O, 1.0, 1.0, Vec2::new(SQRT_2, 0.0), Bend::Left);
        assert!(s.reached);
        assert!(near(s.joint, FRAC_1_SQRT_2, -FRAC_1_SQRT_2, 1e-12));
        assert!(near(s.foot, SQRT_2, 0.0, 1e-12));
    }

    #[test]
    fn reachable_right_elbow_goes_down_on_screen() {
        let s = solve(O, 1.0, 1.0, Vec2::new(SQRT_2, 0.0), Bend::Right);
        assert!(s.reached);
        assert!(near(s.joint, FRAC_1_SQRT_2, FRAC_1_SQRT_2, 1e-12));
        assert!(near(s.foot, SQRT_2, 0.0, 1e-12));
    }

    #[test]
    fn target_pointing_down_left_bend_is_screen_right() {
        // De frente para baixo na tela, a esquerda é +x.
        let s = solve(O, 1.0, 1.0, Vec2::new(0.0, SQRT_2), Bend::Left);
        assert!(near(s.joint, FRAC_1_SQRT_2, FRAC_1_SQRT_2, 1e-12));
    }

    #[test]
    fn root_translation_invariance() {
        let r = Vec2::new(10.0, -5.0);
        let s = solve(r, 1.0, 1.0, Vec2::new(10.0 + SQRT_2, -5.0), Bend::Left);
        assert!(near(
            s.joint,
            10.0 + FRAC_1_SQRT_2,
            -5.0 - FRAC_1_SQRT_2,
            1e-12
        ));
    }

    #[test]
    fn unequal_lengths_3_4_5() {
        // l1=3, l2=4, alvo (5,0): triângulo 3-4-5, ombro com cos = 3/5, joint = (1.8, ∓2.4).
        let s = solve(O, 3.0, 4.0, Vec2::new(5.0, 0.0), Bend::Right);
        assert!(s.reached);
        assert!(near(s.joint, 1.8, 2.4, 1e-12));
        let s = solve(O, 3.0, 4.0, Vec2::new(5.0, 0.0), Bend::Left);
        assert!(near(s.joint, 1.8, -2.4, 1e-12));
    }

    #[test]
    fn beyond_reach_foot_on_line_toward_target() {
        let s = solve(O, 1.0, 1.0, Vec2::new(3.0, 4.0), Bend::Left);
        assert!(!s.reached);
        assert!(near(s.foot, 1.2, 1.6, 1e-8)); // 2 * (0.6, 0.8)
        assert!(near(s.joint, 0.6, 0.8, 1e-4)); // quase esticado
    }

    #[test]
    fn exactly_at_max_reach_is_reached() {
        let s = solve(O, 1.0, 1.0, Vec2::new(2.0 - 1e-9, 0.0), Bend::Left);
        assert!(s.reached);
    }

    #[test]
    fn inside_minimum_reach_folds_fully() {
        let s = solve(O, 2.0, 1.0, Vec2::new(0.5, 0.0), Bend::Left);
        assert!(!s.reached);
        assert!(near(s.foot, 1.0, 0.0, 1e-8));
        assert!(near(s.joint, 2.0, 0.0, 1e-3));
        let s = solve(O, 2.0, 1.0, Vec2::new(-0.5, 0.0), Bend::Right);
        assert!(near(s.foot, -1.0, 0.0, 1e-8));
        assert!(near(s.joint, -2.0, 0.0, 1e-3));
    }

    #[test]
    fn option_b_links_90_80_have_ten_pixel_minimum_reach() {
        // A geometria aprovada como candidata mantém alcance total de 170 px,
        // mas introduz alcance mínimo geométrico de |90 - 80| = 10 px.
        let at_root = solve(O, 90.0, 80.0, O, Bend::Left);
        assert!(!at_root.reached);
        assert!(approx_eq(at_root.foot.dist(O), 10.0 + EPS, 1e-9));
        assert!(approx_eq(at_root.joint.dist(O), 90.0, 1e-9));
        assert!(approx_eq(at_root.foot.dist(at_root.joint), 80.0, 1e-8));

        let below_minimum = solve(O, 90.0, 80.0, Vec2::new(5.0, 0.0), Bend::Right);
        assert!(!below_minimum.reached);
        assert!(approx_eq(below_minimum.foot.x, 10.0 + EPS, 1e-9));

        let inside_range = solve(O, 90.0, 80.0, Vec2::new(12.0, 0.0), Bend::Left);
        assert!(inside_range.reached);
        assert!(approx_eq(inside_range.foot.x, 12.0, 1e-9));
    }

    #[test]
    fn target_exactly_on_root_has_no_nan() {
        for b in [Bend::Left, Bend::Right] {
            let s = solve(O, 1.0, 1.0, O, b);
            assert!(s.joint.is_finite() && s.foot.is_finite());
            assert!(!s.reached);
            assert!(approx_eq(s.joint.len(), 1.0, 1e-9));
            assert!(approx_eq(s.foot.dist(s.joint), 1.0, 1e-9));
        }
        let s = solve(O, 2.0, 1.0, O, Bend::Left);
        assert!(near(s.foot, 1.0, 0.0, 1e-8));
    }

    #[test]
    fn equal_lengths_and_tiny_l2_do_not_panic() {
        let s = solve(O, 1.0, 1e-12, Vec2::new(0.5, 0.0), Bend::Left);
        assert!(s.joint.is_finite() && s.foot.is_finite());
        assert!(!s.reached);
        let s = solve(O, 1e-12, 1.0, Vec2::new(0.5, 0.3), Bend::Right);
        assert!(s.joint.is_finite() && s.foot.is_finite());
    }

    #[test]
    fn invalid_lengths_return_error() {
        let t = Vec2::new(1.0, 0.0);
        assert_eq!(
            two_bone_ik(O, 0.0, 1.0, t, Bend::Left),
            Err(IkError::InvalidLength)
        );
        assert_eq!(
            two_bone_ik(O, 1.0, 0.0, t, Bend::Left),
            Err(IkError::InvalidLength)
        );
        assert_eq!(
            two_bone_ik(O, -1.0, 1.0, t, Bend::Left),
            Err(IkError::InvalidLength)
        );
        assert_eq!(
            two_bone_ik(O, f64::NAN, 1.0, t, Bend::Left),
            Err(IkError::InvalidLength)
        );
        assert_eq!(
            two_bone_ik(O, 1.0, 1.0, Vec2::new(f64::INFINITY, 0.0), Bend::Left),
            Err(IkError::NonFinite)
        );
    }

    #[test]
    fn orbit_16_angles_keeps_bend_side() {
        // Revela flips de sinal: o cotovelo tem de ficar sempre do mesmo lado do alvo.
        for bend in [Bend::Left, Bend::Right] {
            for k in 0..16 {
                let a = f64::from(k) * 2.0 * PI / 16.0;
                let t = Vec2::from_angle(a).scale(1.5);
                let s = solve(O, 1.0, 1.0, t, bend);
                check_two_bone(O, 1.0, 1.0, t, bend, &s, 1e-9).expect("invariantes");
                let side = s.joint.cross(t);
                // Left => cross(joint, alvo) > 0 (ver SPEC).
                assert!(if bend == Bend::Left {
                    side > 0.0
                } else {
                    side < 0.0
                });
            }
        }
    }

    // ---- propriedades (10.000 casos) ----

    fn bend_strategy() -> impl Strategy<Value = Bend> {
        prop_oneof![Just(Bend::Left), Just(Bend::Right)]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(10_000))]

        /// Props 1, 3, 4 (e 2 quando alcançável) com alvos arbitrários.
        #[test]
        fn invariants_hold_for_any_target(
            l1 in 0.1f64..500.0, l2 in 0.1f64..500.0,
            tx in -1000.0f64..1000.0, ty in -1000.0f64..1000.0,
            rx in -100.0f64..100.0, ry in -100.0f64..100.0,
            bend in bend_strategy(),
        ) {
            let root = Vec2::new(rx, ry);
            let t = Vec2::new(tx, ty);
            let s = two_bone_ik(root, l1, l2, t, bend).expect("entrada válida");
            // 1: comprimentos; 3: finitos; 4: lado; 2: alcance.
            if let Err(v) = check_two_bone(root, l1, l2, t, bend, &s, 1e-9) {
                prop_assert!(false, "{v}");
            }
        }

        /// Prop 2 com alvos alcançáveis garantidos.
        #[test]
        fn reachable_targets_are_hit(
            l1 in 0.1f64..500.0, l2 in 0.1f64..500.0,
            u in 0.0f64..1.0, ang in -PI..PI,
            bend in bend_strategy(),
        ) {
            let lo = (l1 - l2).abs() + 1e-6;
            let hi = l1 + l2 - 1e-6;
            prop_assume!(lo < hi);
            let d = lo + u * (hi - lo);
            let t = Vec2::from_angle(ang).scale(d);
            let s = two_bone_ik(O, l1, l2, t, bend).expect("entrada válida");
            prop_assert!(s.reached);
            prop_assert!(s.foot.dist(t) < 1e-9, "erro {}", s.foot.dist(t));
        }

        /// Além do alcance: pé na reta, a l1+l2 do root (menos eps), nunca NaN.
        #[test]
        fn beyond_reach_foot_on_ray(
            l1 in 0.1f64..100.0, l2 in 0.1f64..100.0,
            k in 1.01f64..10.0, ang in -PI..PI,
            bend in bend_strategy(),
        ) {
            let t = Vec2::from_angle(ang).scale((l1 + l2) * k);
            let s = two_bone_ik(O, l1, l2, t, bend).expect("entrada válida");
            prop_assert!(!s.reached);
            prop_assert!(approx_eq(s.foot.len(), l1 + l2, 1e-8));
            prop_assert!(approx_eq(s.foot.cross(t.normalized_or_zero()), 0.0, 1e-8));
            prop_assert!(s.foot.dot(t) > 0.0);
        }

        /// Entradas extremas (mínimos minúsculos, alvos enormes) nunca geram NaN/inf nem pânico.
        #[test]
        fn extreme_inputs_never_nan(
            l1 in 1e-9f64..1e4, l2 in 1e-9f64..1e4,
            tx in -1e6f64..1e6, ty in -1e6f64..1e6,
            bend in bend_strategy(),
        ) {
            let s = two_bone_ik(O, l1, l2, Vec2::new(tx, ty), bend).expect("entrada válida");
            prop_assert!(s.joint.is_finite() && s.foot.is_finite());
        }
    }
}
