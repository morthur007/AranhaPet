//! Verificações de invariantes. Testes e renderizador usam as mesmas funções.
use crate::ik::two_bone::{Bend, TwoBoneSolution};
use crate::Vec2;

/// Onde a violação aparece no desenho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locus {
    /// Osso `i` (do ponto `i` ao ponto `i+1`).
    Bone(usize),
    /// Ponto `i` da cadeia.
    Point(usize),
    /// A cadeia inteira / alvo.
    Whole,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    pub name: &'static str,
    pub detail: String,
    pub locus: Locus,
}

impl core::fmt::Display for Violation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {}", self.name, self.detail)
    }
}

fn viol(name: &'static str, locus: Locus, detail: String) -> Result<(), Violation> {
    Err(Violation {
        name,
        detail,
        locus,
    })
}

/// Todos os pontos finitos.
pub fn check_finite(points: &[Vec2]) -> Result<(), Violation> {
    for (i, p) in points.iter().enumerate() {
        if !p.is_finite() {
            return viol(
                "finite",
                Locus::Point(i),
                format!("ponto {i} = ({}, {})", p.x, p.y),
            );
        }
    }
    Ok(())
}

/// `|p[i+1] - p[i]| == lengths[i]` dentro de `tol`.
pub fn check_bone_lengths(points: &[Vec2], lengths: &[f64], tol: f64) -> Result<(), Violation> {
    if points.len() != lengths.len() + 1 {
        return viol(
            "bone_count",
            Locus::Whole,
            format!("{} pontos para {} ossos", points.len(), lengths.len()),
        );
    }
    for (i, l) in lengths.iter().enumerate() {
        let got = points[i + 1].dist(points[i]);
        let err = (got - l).abs();
        if err.is_nan() || err > tol {
            return viol(
                "bone_length",
                Locus::Bone(i),
                format!("osso {i}: {got:.4} != {l:.4}"),
            );
        }
    }
    Ok(())
}

pub fn check_root_fixed(root: Vec2, first: Vec2, tol: f64) -> Result<(), Violation> {
    let d = root.dist(first);
    if d.is_nan() || d > tol {
        return viol("root_fixed", Locus::Point(0), format!("raiz moveu {d:.3e}"));
    }
    Ok(())
}

/// Se `reached`, o pé deve estar no alvo.
pub fn check_reached(foot: Vec2, target: Vec2, reached: bool, tol: f64) -> Result<(), Violation> {
    if !reached {
        return Ok(());
    }
    let d = foot.dist(target);
    if d.is_nan() || d > tol {
        return viol(
            "reached_on_target",
            Locus::Whole,
            format!("pé a {d:.3e} do alvo com reached=true"),
        );
    }
    Ok(())
}

/// Lado do cotovelo (ver SPEC): Left => cross > 0, Right => cross < 0.
/// Cadeia colinear (|cross| <= `min_cross`) não é avaliada.
pub fn check_bend_side(
    root: Vec2,
    joint: Vec2,
    foot: Vec2,
    bend: Bend,
    min_cross: f64,
) -> Result<(), Violation> {
    let c = joint.sub(root).cross(foot.sub(root));
    if c.abs() <= min_cross {
        return Ok(());
    }
    let ok = match bend {
        Bend::Left => c > 0.0,
        Bend::Right => c < 0.0,
    };
    if ok {
        Ok(())
    } else {
        viol(
            "bend_side",
            Locus::Point(1),
            format!("cotovelo do lado errado para {bend:?} (cross={c:.3e})"),
        )
    }
}

/// Conjunto completo de checagens de uma solução de 2 ossos.
pub fn check_two_bone(
    root: Vec2,
    l1: f64,
    l2: f64,
    target: Vec2,
    bend: Bend,
    sol: &TwoBoneSolution,
    tol: f64,
) -> Result<(), Violation> {
    let pts = [root, sol.joint, sol.foot];
    check_finite(&pts)?;
    check_bone_lengths(&pts, &[l1, l2], tol)?;
    check_reached(sol.foot, target, sol.reached, tol)?;
    check_bend_side(root, sol.joint, sol.foot, bend, 1e-6)
}

/// Checagens de uma cadeia FABRIK: finita, raiz imóvel, comprimentos preservados.
pub fn check_chain(
    root: Vec2,
    points: &[Vec2],
    lengths: &[f64],
    tol: f64,
) -> Result<(), Violation> {
    check_finite(points)?;
    if let Some(first) = points.first() {
        check_root_fixed(root, *first, tol)?;
    }
    check_bone_lengths(points, lengths, tol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_bad_length() {
        let pts = [Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)];
        let v = check_bone_lengths(&pts, &[1.0], 1e-9).expect_err("deve violar");
        assert_eq!(v.locus, Locus::Bone(0));
        assert_eq!(v.name, "bone_length");
    }

    #[test]
    fn detects_nan() {
        let pts = [Vec2::new(0.0, 0.0), Vec2::new(f64::NAN, 0.0)];
        assert_eq!(
            check_finite(&pts).expect_err("deve violar").locus,
            Locus::Point(1)
        );
    }

    #[test]
    fn detects_wrong_bend() {
        // joint acima (cross > 0) => Left. Pedir Right deve violar.
        let r = Vec2::ZERO;
        let j = Vec2::new(0.7, -0.7);
        let f = Vec2::new(1.4, 0.0);
        assert!(check_bend_side(r, j, f, Bend::Left, 1e-6).is_ok());
        assert!(check_bend_side(r, j, f, Bend::Right, 1e-6).is_err());
    }

    #[test]
    fn root_moved() {
        assert!(check_root_fixed(Vec2::ZERO, Vec2::new(0.1, 0.0), 1e-9).is_err());
        assert!(check_root_fixed(Vec2::ZERO, Vec2::ZERO, 1e-9).is_ok());
    }
}

/// Pé que já estava em stance não pode mudar no mundo, inclusive no tick de decolagem.
pub fn check_stance_foot_immobile(
    leg_name: &str,
    previous: Vec2,
    current: Vec2,
    tol: f64,
) -> Result<(), Violation> {
    let d = previous.dist(current);
    if !d.is_finite() || d > tol {
        return viol(
            "stance_no_slip",
            Locus::Whole,
            format!("{leg_name}: pé em stance moveu {d:.3e} px"),
        );
    }
    Ok(())
}

/// Limite de deslocamento do pé por tick (inclui a transição stance -> swing).
pub fn check_step_speed(
    leg_name: &str,
    previous: Vec2,
    current: Vec2,
    max_speed: f64,
    dt: f64,
    tol: f64,
) -> Result<(), Violation> {
    let d = previous.dist(current);
    let limit = max_speed * dt + tol;
    if !d.is_finite() || d > limit {
        return viol(
            "foot_speed",
            Locus::Whole,
            format!("{leg_name}: deslocamento {d:.4} > limite {limit:.4} px/tick"),
        );
    }
    Ok(())
}

/// Centro do corpo dentro do fecho convexo dos pés apoiados e quantidade mínima de apoios.
pub fn check_support_polygon(
    center: Vec2,
    stance_feet: &[Vec2],
    minimum_stance: usize,
    tolerance: f64,
) -> Result<(), Violation> {
    if stance_feet.len() < minimum_stance {
        return viol(
            "stance_count",
            Locus::Whole,
            format!(
                "{} pés em stance; mínimo {minimum_stance}",
                stance_feet.len()
            ),
        );
    }
    let hull = crate::geometry::convex_hull(stance_feet);
    if !crate::geometry::point_in_convex_polygon(center, &hull, tolerance) {
        return viol(
            "support_polygon",
            Locus::Whole,
            format!(
                "centro ({:.3}, {:.3}) fora do fecho convexo dos apoios",
                center.x, center.y
            ),
        );
    }
    Ok(())
}

/// Pé dentro do alcance geométrico da pata.
pub fn check_leg_reach(
    leg_name: &str,
    hip: Vec2,
    foot: Vec2,
    max_reach: f64,
    tolerance: f64,
) -> Result<(), Violation> {
    let d = hip.dist(foot);
    if !d.is_finite() || d > max_reach + tolerance {
        return viol(
            "leg_reach",
            Locus::Whole,
            format!("{leg_name}: alcance {d:.3} > máximo {max_reach:.3} px"),
        );
    }
    Ok(())
}

/// A ponta calculada pelo IK deve coincidir com a âncora real do pé.
/// Impede que uma solução inalcançável desenhe uma pata desconectada do chão.
pub fn check_ik_foot_matches_anchor(
    leg_name: &str,
    ik_foot: Vec2,
    anchor: Vec2,
    tolerance: f64,
) -> Result<(), Violation> {
    let distance = ik_foot.dist(anchor);
    if !distance.is_finite() || distance > tolerance {
        return viol(
            "ik_anchor_mismatch",
            Locus::Whole,
            format!("{leg_name}: ponta IK está a {distance:.3e}px da âncora"),
        );
    }
    Ok(())
}

/// Par de segmentos que não pode se cruzar.
pub fn check_segments_do_not_cross(
    first_name: &str,
    first_a: Vec2,
    first_b: Vec2,
    second_name: &str,
    second_a: Vec2,
    second_b: Vec2,
    tolerance: f64,
) -> Result<(), Violation> {
    if crate::geometry::segments_intersect(first_a, first_b, second_a, second_b, tolerance) {
        return viol(
            "leg_crossing",
            Locus::Whole,
            format!("segmentos de {first_name} e {second_name} se interceptam"),
        );
    }
    Ok(())
}

/// Uma pata não pode fazer duas transições dentro da janela anti-trepidação.
pub fn check_transition_cooldown(
    leg_name: &str,
    previous_transition: Option<u64>,
    tick: u64,
    cooldown_ticks: u64,
) -> Result<(), Violation> {
    if let Some(last) = previous_transition {
        if tick.saturating_sub(last) < cooldown_ticks {
            return viol(
                "transition_cooldown",
                Locus::Whole,
                format!("{leg_name}: transição em {last} e nova transição em {tick}"),
            );
        }
    }
    Ok(())
}

/// Comprimento total de um passo de pé não pode superar o alcance máximo da pata.
pub fn check_step_length(
    leg_name: &str,
    start: Vec2,
    end: Vec2,
    max_reach: f64,
    tolerance: f64,
) -> Result<(), Violation> {
    let d = start.dist(end);
    if !d.is_finite() || d > max_reach + tolerance {
        return viol(
            "step_length",
            Locus::Whole,
            format!("{leg_name}: passo {d:.3} > alcance máximo {max_reach:.3} px"),
        );
    }
    Ok(())
}

#[cfg(test)]
mod gait_tests {
    use super::*;

    #[test]
    fn detects_stance_slide_and_too_fast_foot() {
        let a = Vec2::new(1.0, 2.0);
        let b = Vec2::new(1.1, 2.0);
        assert!(check_stance_foot_immobile("L1", a, b, 1e-9).is_err());
        assert!(check_step_speed("L1", a, b, 1.0, 1.0 / 60.0, 1e-9).is_err());
    }

    #[test]
    fn ik_endpoint_must_match_the_real_foot_anchor() {
        assert!(check_ik_foot_matches_anchor("L1", Vec2::ZERO, Vec2::ZERO, 1e-9).is_ok());
        assert!(
            check_ik_foot_matches_anchor("L1", Vec2::new(0.0, 0.01), Vec2::ZERO, 1e-9).is_err()
        );
    }

    #[test]
    fn support_polygon_requires_four_points_and_contains_center() {
        let feet = [
            Vec2::new(2.0, 0.0),
            Vec2::new(0.0, 2.0),
            Vec2::new(-2.0, 0.0),
            Vec2::new(0.0, -2.0),
        ];
        assert!(check_support_polygon(Vec2::ZERO, &feet, 4, 1e-9).is_ok());
        assert!(check_support_polygon(Vec2::new(3.0, 0.0), &feet, 4, 1e-9).is_err());
        assert!(check_support_polygon(Vec2::ZERO, &feet[..3], 4, 1e-9).is_err());
    }

    #[test]
    fn step_length_is_bounded_by_reach() {
        assert!(check_step_length("L1", Vec2::ZERO, Vec2::new(5.0, 0.0), 10.0, 1e-9,).is_ok());
        assert!(check_step_length("L1", Vec2::ZERO, Vec2::new(11.0, 0.0), 10.0, 1e-9,).is_err());
    }
}

/// Quadril deve ficar dentro do envelope retangular local do corpo.
pub fn check_hip_inside_body_contour(
    leg_name: &str,
    hip_local: Vec2,
    half_length: f64,
    half_width: f64,
    tolerance: f64,
) -> Result<(), Violation> {
    if !hip_local.is_finite()
        || !half_length.is_finite()
        || !half_width.is_finite()
        || half_length <= 0.0
        || half_width <= 0.0
        || hip_local.x.abs() > half_length + tolerance
        || hip_local.y.abs() > half_width + tolerance
    {
        return viol(
            "hip_outside_body",
            Locus::Whole,
            format!(
                "{leg_name}: quadril ({:.3}, {:.3}) fora do contorno ±{half_length:.3}×±{half_width:.3}px",
                hip_local.x, hip_local.y
            ),
        );
    }
    Ok(())
}

/// Alcance geométrico do home deve ocupar a fração configurada do comprimento total.
pub fn check_home_reach_ratio(
    leg_name: &str,
    hip: Vec2,
    home: Vec2,
    total_reach: f64,
    minimum_ratio: f64,
    maximum_ratio: f64,
    tolerance: f64,
) -> Result<(), Violation> {
    if !(total_reach.is_finite()
        && total_reach > 0.0
        && minimum_ratio.is_finite()
        && maximum_ratio.is_finite()
        && minimum_ratio >= 0.0
        && minimum_ratio <= maximum_ratio)
    {
        return viol(
            "home_reach_config",
            Locus::Whole,
            "limites da razão home/alcance inválidos".into(),
        );
    }
    let ratio = hip.dist(home) / total_reach;
    if !ratio.is_finite() || ratio < minimum_ratio - tolerance || ratio > maximum_ratio + tolerance
    {
        return viol(
            "home_reach_ratio",
            Locus::Whole,
            format!(
                "{leg_name}: home ocupa {:.1}% do alcance; esperado {:.0}%–{:.0}%",
                ratio * 100.0,
                minimum_ratio * 100.0,
                maximum_ratio * 100.0
            ),
        );
    }
    Ok(())
}

/// Mantém uma folga mínima entre quaisquer segmentos de duas patas vizinhas.
pub fn check_min_segment_clearance(
    first_name: &str,
    first_segment: (Vec2, Vec2),
    second_name: &str,
    second_segment: (Vec2, Vec2),
    minimum_gap: f64,
    tolerance: f64,
) -> Result<(), Violation> {
    let gap = crate::geometry::segment_distance(
        first_segment.0,
        first_segment.1,
        second_segment.0,
        second_segment.1,
    );
    if !gap.is_finite()
        || !minimum_gap.is_finite()
        || minimum_gap < 0.0
        || gap + tolerance < minimum_gap
    {
        return viol(
            "leg_clearance",
            Locus::Whole,
            format!("{first_name}/{second_name}: folga {gap:.3}px < mínimo {minimum_gap:.3}px"),
        );
    }
    Ok(())
}

#[cfg(test)]
mod gait_invariant_tests {
    use super::*;

    #[test]
    fn hip_must_be_inside_body_contour() {
        assert!(
            check_hip_inside_body_contour("L1", Vec2::new(90.0, -42.0), 110.0, 50.0, 1e-9).is_ok()
        );
        assert!(
            check_hip_inside_body_contour("L4", Vec2::new(-135.0, -42.0), 110.0, 50.0, 1e-9)
                .is_err()
        );
    }

    #[test]
    fn home_reach_ratio_must_be_between_seventy_and_eighty_five_percent() {
        assert!(check_home_reach_ratio(
            "L1",
            Vec2::new(90.0, -42.0),
            Vec2::new(185.0, -145.0),
            170.0,
            0.70,
            0.85,
            1e-9
        )
        .is_ok());
        assert!(check_home_reach_ratio(
            "L2",
            Vec2::new(30.0, -42.0),
            Vec2::new(60.0, -125.0),
            170.0,
            0.70,
            0.85,
            1e-9
        )
        .is_err());
    }

    #[test]
    fn neighbor_segments_need_six_pixels_clearance() {
        assert!(check_min_segment_clearance(
            "L1",
            (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)),
            "L2",
            (Vec2::new(0.0, 6.0), Vec2::new(10.0, 6.0)),
            6.0,
            1e-9,
        )
        .is_ok());
        assert!(check_min_segment_clearance(
            "L1",
            (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)),
            "L2",
            (Vec2::new(0.0, 5.9), Vec2::new(10.0, 5.9)),
            6.0,
            1e-9,
        )
        .is_err());
    }
}
