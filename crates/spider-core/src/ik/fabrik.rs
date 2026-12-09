//! FABRIK: raiz fixa, comprimentos preservados (ver SPEC).
use super::IkError;
use crate::Vec2;

#[derive(Debug, Clone, PartialEq)]
pub struct FabrikResult {
    pub points: Vec<Vec2>,
    pub iterations: usize,
    pub converged: bool,
}

/// Direção unitária de `v`; `(1, 0)` se `v` for (quase) nulo (ver SPEC).
fn dir_or_x(v: Vec2) -> Vec2 {
    let n = v.normalized_or_zero();
    if n.len() > 0.0 {
        n
    } else {
        Vec2::new(1.0, 0.0)
    }
}

/// Resolve `chain` (raiz = `chain[0]`) até o último ponto chegar a `tolerance` de `target`,
/// com no máximo `max_iters` iterações (uma iteração = passada para trás + passada para frente).
///
/// # Errors
/// `ChainTooShort` com menos de 2 pontos; `NonFinite` se algum valor não for finito.
pub fn fabrik(
    chain: &[Vec2],
    target: Vec2,
    tolerance: f64,
    max_iters: usize,
) -> Result<FabrikResult, IkError> {
    if chain.len() < 2 {
        return Err(IkError::ChainTooShort);
    }
    if !(chain.iter().all(|p| p.is_finite()) && target.is_finite() && tolerance.is_finite()) {
        return Err(IkError::NonFinite);
    }

    let n = chain.len();
    let lengths: Vec<f64> = chain.windows(2).map(|w| w[1].dist(w[0])).collect();
    let total: f64 = lengths.iter().sum();
    let root = chain[0];
    let mut p = chain.to_vec();

    // Além do alcance total: cadeia reta da raiz em direção ao alvo.
    if root.dist(target) > total {
        let dir = dir_or_x(target.sub(root));
        for i in 0..n - 1 {
            p[i + 1] = p[i].add(dir.scale(lengths[i]));
        }
        let converged = p[n - 1].dist(target) <= tolerance;
        return Ok(FabrikResult {
            points: p,
            iterations: 1,
            converged,
        });
    }

    let mut iterations = 0;
    while iterations < max_iters && p[n - 1].dist(target) > tolerance {
        // Passada para trás: extremidade no alvo.
        p[n - 1] = target;
        for i in (0..n - 1).rev() {
            let dir = dir_or_x(p[i].sub(p[i + 1]));
            p[i] = p[i + 1].add(dir.scale(lengths[i]));
        }
        // Passada para frente: raiz de volta ao lugar.
        p[0] = root;
        for i in 0..n - 1 {
            let dir = dir_or_x(p[i + 1].sub(p[i]));
            p[i + 1] = p[i].add(dir.scale(lengths[i]));
        }
        iterations += 1;
    }

    let converged = p[n - 1].dist(target) <= tolerance;
    Ok(FabrikResult {
        points: p,
        iterations,
        converged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;
    use crate::ik::two_bone::{two_bone_ik, Bend};
    use crate::invariants::check_chain;
    use core::f64::consts::PI;
    use proptest::prelude::*;

    const O: Vec2 = Vec2::ZERO;

    fn run(chain: &[Vec2], t: Vec2, tol: f64, it: usize) -> FabrikResult {
        fabrik(chain, t, tol, it).expect("entrada válida")
    }
    fn near(a: Vec2, x: f64, y: f64, tol: f64) -> bool {
        approx_eq(a.x, x, tol) && approx_eq(a.y, y, tol)
    }
    /// Cadeia a partir da raiz com segmentos `lengths` e ângulos absolutos `angles`.
    fn build(root: Vec2, lengths: &[f64], angles: &[f64]) -> Vec<Vec2> {
        let mut pts = vec![root];
        for (l, a) in lengths.iter().zip(angles) {
            let last = pts[pts.len() - 1];
            pts.push(last.add(Vec2::from_angle(*a).scale(*l)));
        }
        pts
    }

    // ---- unitários ----

    #[test]
    fn already_on_target_takes_zero_iterations() {
        let chain = [O, Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)];
        let r = run(&chain, Vec2::new(1.0, 1.0), 1e-9, 100);
        assert_eq!(r.iterations, 0);
        assert!(r.converged);
        assert_eq!(r.points, chain.to_vec());
    }

    #[test]
    fn first_iteration_matches_hand_calculation() {
        // chain (0,0)-(1,0)-(1,1), alvo (0,1), 1 iteração:
        // atrás: p2=(0,1), p1=(0.7071,0.2929), p0=(-0.2168,-0.0898);
        // frente: p0=(0,0), p1=(0.9239,0.3827), p2=(0.0925,0.9383).
        let chain = [O, Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)];
        let r = run(&chain, Vec2::new(0.0, 1.0), 1e-9, 1);
        assert_eq!(r.iterations, 1);
        assert!(!r.converged);
        assert!(near(r.points[0], 0.0, 0.0, 1e-12));
        assert!(near(r.points[1], 0.9239, 0.3827, 1e-4));
        assert!(near(r.points[2], 0.0925, 0.9383, 1e-4));
    }

    #[test]
    fn converges_on_reachable_target() {
        let chain = [O, Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0)];
        let t = Vec2::new(1.0, 1.0);
        let r = run(&chain, t, 1e-9, 200);
        assert!(r.converged);
        assert!(r.points[2].dist(t) <= 1e-9);
        check_chain(O, &r.points, &[1.0, 1.0], 1e-9).expect("invariantes");
    }

    #[test]
    fn unreachable_target_gives_straight_chain_toward_it() {
        let chain = [O, Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0)];
        let r = run(&chain, Vec2::new(0.0, 10.0), 1e-9, 100);
        assert!(!r.converged);
        assert_eq!(r.iterations, 1);
        assert!(near(r.points[1], 0.0, 1.0, 1e-12));
        assert!(near(r.points[2], 0.0, 2.0, 1e-12));
    }

    #[test]
    fn four_bone_chain_converges_and_keeps_lengths() {
        let ls = [3.0, 2.0, 2.0, 1.0];
        let chain = build(Vec2::new(5.0, 5.0), &ls, &[0.3, 1.0, -0.5, 2.0]);
        let t = Vec2::new(8.0, 9.0);
        let r = run(&chain, t, 1e-9, 500);
        assert!(r.converged, "iters={}", r.iterations);
        check_chain(Vec2::new(5.0, 5.0), &r.points, &ls, 1e-9).expect("invariantes");
    }

    #[test]
    fn target_on_root_does_not_nan() {
        let chain = build(O, &[2.0, 1.0], &[0.4, 1.9]);
        let r = run(&chain, O, 1e-9, 300);
        check_chain(O, &r.points, &[2.0, 1.0], 1e-9).expect("invariantes");
    }

    #[test]
    fn zero_max_iters_returns_input() {
        let chain = [O, Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)];
        let r = run(&chain, Vec2::new(0.0, 1.0), 1e-9, 0);
        assert_eq!(r.iterations, 0);
        assert!(!r.converged);
        assert_eq!(r.points, chain.to_vec());
    }

    #[test]
    fn collinear_chain_with_target_on_its_axis_is_stuck() {
        // Limitação conhecida do FABRIK: cadeia exatamente colinear e alvo no mesmo eixo,
        // dentro do alcance. As passadas só deslizam ao longo da reta e o pé volta a 2.0.
        // Documentado em DECISIONS.md; os cenários evitam esse caso degenerado.
        let chain = [O, Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0)];
        let r = run(&chain, Vec2::new(1.4, 0.0), 1e-9, 50);
        assert!(!r.converged);
        check_chain(O, &r.points, &[1.0, 1.0], 1e-9).expect("invariantes");
    }

    #[test]
    fn invalid_inputs_return_error() {
        assert_eq!(fabrik(&[O], O, 1e-9, 10), Err(IkError::ChainTooShort));
        assert_eq!(fabrik(&[], O, 1e-9, 10), Err(IkError::ChainTooShort));
        assert_eq!(
            fabrik(&[O, Vec2::new(f64::NAN, 0.0)], O, 1e-9, 10),
            Err(IkError::NonFinite)
        );
        assert_eq!(
            fabrik(
                &[O, Vec2::new(1.0, 0.0)],
                Vec2::new(f64::INFINITY, 0.0),
                1e-9,
                10
            ),
            Err(IkError::NonFinite)
        );
    }

    // ---- propriedades ----

    /// Cadeia aleatória + alvo alcançável com folga (evita os extremos esticado/dobrado,
    /// onde o FABRIK converge de forma sublinear).
    fn reachable_case() -> impl Strategy<Value = (Vec2, Vec<f64>, Vec<f64>, Vec2)> {
        (
            (-100.0f64..100.0, -100.0f64..100.0),
            prop::collection::vec((0.5f64..100.0, -PI..PI), 2..=6),
            0.1f64..0.9,
            -PI..PI,
        )
            .prop_map(|((rx, ry), segs, u, ang)| {
                let root = Vec2::new(rx, ry);
                let ls: Vec<f64> = segs.iter().map(|s| s.0).collect();
                let angs: Vec<f64> = segs.iter().map(|s| s.1).collect();
                let total: f64 = ls.iter().sum();
                let maxl = ls.iter().cloned().fold(0.0, f64::max);
                let min_reach = (2.0 * maxl - total).max(0.0);
                let d = min_reach + (0.1 + u * 0.8) * (total - min_reach);
                (root, ls, angs, root.add(Vec2::from_angle(ang).scale(d)))
            })
    }

    // The B3 counterexample is reachable, but the original 50k budget is
    // insufficient. This is a test budget only, not a solver default or a
    // relaxation of endpoint/segment tolerances. Keep the original failure
    // observable and require convergence with the larger bounded budget.
    const REACHABLE_TEST_MAX_ITERS: usize = 200_000;

    #[test]
    fn b3_slow_reachable_chain_preserves_lengths_and_converges() {
        let ls = [
            61.95051812665215,
            40.84647926033887,
            7.399480232093187,
            43.027806826703234,
            2.33149596060141,
        ];
        let angs = [-1.0977115872296344, 0.8695931346594973, 0.0, 0.0, 0.0];
        let chain = build(O, &ls, &angs);
        let target = Vec2::new(-21.07222290868885, 23.682635677989182);
        let short = run(&chain, target, 1e-9, 50_000);
        assert_eq!(short.iterations, 50_000);
        assert!(!short.converged);
        check_chain(O, &short.points, &ls, 1e-9).expect("invariantes");
        let long = run(&chain, target, 1e-9, REACHABLE_TEST_MAX_ITERS);
        assert!(
            long.converged,
            "iters={} error={}",
            long.iterations,
            long.points[long.points.len() - 1].dist(target)
        );
        assert!(long.points[long.points.len() - 1].dist(target) <= 1e-9);
        check_chain(O, &long.points, &ls, 1e-9).expect("invariantes");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(10_000))]

        /// Prop 5: comprimentos preservados, raiz imóvel, converge em alvos alcançáveis.
        #[test]
        fn reachable_converges_keeps_lengths_and_root((root, ls, angs, t) in reachable_case()) {
            let chain = build(root, &ls, &angs);
            let r = fabrik(&chain, t, 1e-9, REACHABLE_TEST_MAX_ITERS).expect("entrada válida");
            if let Err(v) = check_chain(root, &r.points, &ls, 1e-9) {
                prop_assert!(false, "{v}");
            }
            prop_assert!(r.converged, "iters={} erro={}", r.iterations,
                r.points[r.points.len() - 1].dist(t));
        }

        /// Alvo além do alcance: cadeia reta na direção do alvo, invariantes mantidos.
        #[test]
        fn unreachable_is_straight_toward_target(
            (root, ls, angs, _t) in reachable_case(), k in 1.05f64..5.0, ang in -PI..PI,
        ) {
            let chain = build(root, &ls, &angs);
            let total: f64 = ls.iter().sum();
            let dir = Vec2::from_angle(ang);
            let t = root.add(dir.scale(total * k));
            let r = fabrik(&chain, t, 1e-9, 100).expect("entrada válida");
            prop_assert!(!r.converged);
            if let Err(v) = check_chain(root, &r.points, &ls, 1e-9) {
                prop_assert!(false, "{v}");
            }
            let end = r.points[r.points.len() - 1];
            prop_assert!(near(end, root.x + dir.x * total, root.y + dir.y * total, 1e-9));
        }

        /// Prop 6: FABRIK e two_bone_ik (algoritmos independentes) concordam no pé,
        /// e o cotovelo do FABRIK é uma das duas soluções analíticas.
        #[test]
        fn fabrik_agrees_with_two_bone(
            l1 in 1.0f64..200.0, l2 in 1.0f64..200.0,
            a1 in -PI..PI, a2 in -PI..PI,
            u in 0.1f64..0.9, ang in -PI..PI,
            rx in -100.0f64..100.0, ry in -100.0f64..100.0,
        ) {
            let root = Vec2::new(rx, ry);
            let lo = (l1 - l2).abs();
            let hi = l1 + l2;
            let d = lo + u * (hi - lo);
            let t = root.add(Vec2::from_angle(ang).scale(d));
            let chain = build(root, &[l1, l2], &[a1, a2]);
            let f = fabrik(&chain, t, 1e-9, 50_000).expect("entrada válida");
            prop_assert!(f.converged);
            let left = two_bone_ik(root, l1, l2, t, Bend::Left).expect("válido");
            let right = two_bone_ik(root, l1, l2, t, Bend::Right).expect("válido");
            prop_assert!(left.reached && right.reached);
            let foot = f.points[2];
            prop_assert!(foot.dist(left.foot) < 3e-9, "pé: {}", foot.dist(left.foot));
            let joint = f.points[1];
            let dj = joint.dist(left.joint).min(joint.dist(right.joint));
            prop_assert!(dj < 1e-6, "cotovelo a {dj} das soluções analíticas");
        }

        /// Prop 6 (fora do alcance): ambos apontam para o mesmo ponto na reta.
        #[test]
        fn fabrik_agrees_with_two_bone_beyond_reach(
            l1 in 1.0f64..200.0, l2 in 1.0f64..200.0,
            a1 in -PI..PI, a2 in -PI..PI, k in 1.05f64..4.0, ang in -PI..PI,
        ) {
            let t = Vec2::from_angle(ang).scale((l1 + l2) * k);
            let f = fabrik(&build(O, &[l1, l2], &[a1, a2]), t, 1e-9, 100).expect("válido");
            let b = two_bone_ik(O, l1, l2, t, Bend::Left).expect("válido");
            prop_assert!(f.points[2].dist(b.foot) < 1e-8);
        }

        /// Entradas arbitrárias (inclusive alvos e cadeias degenerados) nunca geram NaN.
        #[test]
        fn never_nan(
            segs in prop::collection::vec((0.0f64..50.0, -PI..PI), 1..=5),
            tx in -500.0f64..500.0, ty in -500.0f64..500.0,
        ) {
            let ls: Vec<f64> = segs.iter().map(|s| s.0).collect();
            let angs: Vec<f64> = segs.iter().map(|s| s.1).collect();
            let chain = build(O, &ls, &angs);
            let r = fabrik(&chain, Vec2::new(tx, ty), 1e-9, 200).expect("válido");
            prop_assert!(r.points.iter().all(|p| p.is_finite()));
            prop_assert!(near(r.points[0], 0.0, 0.0, 0.0));
        }
    }
}
