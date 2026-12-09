//! Invariantes integradas do Estágio 3.
//!
//! Este módulo é deliberadamente separado de `spider-core::invariants`: o
//! núcleo e a mecânica de marcha do Estágio 2 permanecem congelados.
use spider_core::Vec2;

use crate::navigation::{NavState, SupportFrame};
use crate::world::World;

/// Tolerância contratual para transporte e apoio no referencial da superfície.
pub const SUPPORT_FRAME_TOLERANCE: f64 = 1e-9;

/// Guarda a transição observada anterior, inclusive através de ticks sem mudança.
#[derive(Debug, Default)]
pub struct SupportHistory {
    last_transfer: Option<(SupportFrame, u64)>,
}

/// Uma volta A→B→A só é válida após o dwell mínimo, ou com soltura no intervalo.
pub fn check_no_support_flapping(
    history: &mut SupportHistory,
    before: &SupportFrame,
    after: &SupportFrame,
    tick: u64,
    min_dwell_ticks: u64,
    released: bool,
) -> Result<(), String> {
    if released {
        history.last_transfer = None;
        return Ok(());
    }
    if before == after {
        return Ok(());
    }
    let result = match &history.last_transfer {
        Some((previous, last_tick)) if previous == after && tick.saturating_sub(*last_tick) < min_dwell_ticks =>
            Err(format!("support_flapping no tick {tick}: {after:?}→{before:?}→{after:?}, troca anterior no tick {last_tick}")),
        _ => Ok(()),
    };
    history.last_transfer = Some((before.clone(), tick));
    result
}

/// Verifica a âncora de um pé que permaneceu em stance durante o tick.
///
/// A transição stance→swing encerra o contrato de imobilidade naquele tick;
/// a transição swing→stance inicia um novo apoio na posição de aterrissagem.
/// Enquanto ambos os estados forem stance, só `frame_delta` pode deslocar o pé.
#[must_use]
pub fn stance_anchor_is_valid(
    previous_foot: Vec2,
    was_stance: bool,
    current_foot: Vec2,
    is_stance: bool,
    frame_delta: Vec2,
) -> bool {
    !was_stance
        || !is_stance
        || previous_foot.add(frame_delta).dist(current_foot) < SUPPORT_FRAME_TOLERANCE
}

/// Centro do corpo limitado ao retângulo seguro.
#[must_use]
pub fn body_is_in_safe_zone(world: &World, body_pos: Vec2) -> bool {
    world.safe_zone.contains(body_pos)
}

/// Pé limitado à área física da tela (não apenas à zona do centro do corpo).
#[must_use]
pub fn foot_is_on_screen(world: &World, foot: Vec2) -> bool {
    world.screen.contains(foot)
}

/// Distância do pé ao centro do corpo limitada pelo R_max da espécie.
#[must_use]
pub fn foot_is_within_r_max(body_pos: Vec2, foot: Vec2, r_max: f64) -> bool {
    r_max.is_finite() && r_max > 0.0 && foot.dist(body_pos) <= r_max
}

/// Limite de deslocamento do corpo após retirar o transporte da superfície.
#[must_use]
pub fn body_displacement_is_valid(
    previous: Vec2,
    current: Vec2,
    frame_delta: Vec2,
    v_max: f64,
    dt: f64,
) -> bool {
    v_max.is_finite()
        && v_max >= 0.0
        && dt.is_finite()
        && dt > 0.0
        && frame_delta.is_finite()
        && current.dist(previous.add(frame_delta)) <= v_max * dt + SUPPORT_FRAME_TOLERANCE
}

/// Limite de passo do Estágio 2 medido no referencial relativo à superfície.
#[must_use]
pub fn foot_step_is_valid(
    previous: Vec2,
    current: Vec2,
    frame_delta: Vec2,
    max_foot_speed: f64,
    dt: f64,
) -> bool {
    max_foot_speed.is_finite()
        && max_foot_speed > 0.0
        && dt.is_finite()
        && dt > 0.0
        && frame_delta.is_finite()
        && current.dist(previous.add(frame_delta)) <= max_foot_speed * dt + SUPPORT_FRAME_TOLERANCE
}

/// Erro transversal máximo contratado para este cenário.
#[must_use]
pub fn cross_track_is_valid(error: f64, limit: f64) -> bool {
    error.is_finite() && limit.is_finite() && limit >= 0.0 && error <= limit
}

/// Um giro explícito só comanda omega quando a velocidade já está abaixo do limite.
#[must_use]
pub fn turning_is_stationary(state: NavState, omega: f64, velocity: f64, v_giro_max: f64) -> bool {
    state != NavState::Turning
        || (omega.is_finite()
            && (omega.abs() <= 1e-8
                || (velocity.is_finite()
                    && v_giro_max.is_finite()
                    && v_giro_max > 0.0
                    && velocity.abs() < v_giro_max)))
}

/// Retorna o índice da primeira aresta inválida do caminho.
///
/// Quando existe reentrada, apenas a aresta inicial corpo→trilho é um
/// conector livre; todas as arestas seguintes precisam coincidir com trechos
/// visíveis dentro da zona caminhável do mundo.
#[must_use]
pub fn first_invalid_path_edge(
    world: &World,
    path: &[Vec2],
    reentry_connector_len: f64,
) -> Option<usize> {
    path.windows(2).enumerate().find_map(|(index, edge)| {
        let is_reentry_connector = index == 0
            && reentry_connector_len > SUPPORT_FRAME_TOLERANCE
            && (edge[0].dist(edge[1]) - reentry_connector_len).abs() <= SUPPORT_FRAME_TOLERANCE;
        (!is_reentry_connector && !world.segment_is_visible(edge[0], edge[1])).then_some(index)
    })
}

/// Retorna o primeiro ponto do plano fora da zona segura.
#[must_use]
pub fn first_path_point_outside_safe_zone(world: &World, path: &[Vec2]) -> Option<usize> {
    path.iter()
        .position(|point| !world.safe_zone.contains(*point))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;
    use crate::world::{Window, WorldConfig};

    fn test_world() -> World {
        let screen = Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).expect("screen");
        let window = Rect::new(Vec2::new(700.0, 700.0), Vec2::new(1200.0, 1100.0)).expect("window");
        World::build(
            WorldConfig {
                screen,
                windows: vec![Window {
                    id: "w".into(),
                    rect: window,
                    z: 1,
                }],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world")
    }

    #[test]
    fn reversal_before_dwell_requires_a_release() {
        let a = SupportFrame::Surface("a".into());
        let b = SupportFrame::Surface("b".into());
        let mut history = SupportHistory::default();
        assert!(check_no_support_flapping(&mut history, &a, &b, 100, 60, false).is_ok());
        assert!(check_no_support_flapping(&mut history, &b, &b, 158, 60, false).is_ok());
        assert!(check_no_support_flapping(&mut history, &b, &a, 159, 60, false).is_err());
        assert!(check_no_support_flapping(&mut history, &a, &b, 219, 60, false).is_ok());
        assert!(
            check_no_support_flapping(&mut history, &b, &SupportFrame::World, 220, 60, true)
                .is_ok()
        );
        assert!(
            check_no_support_flapping(&mut history, &SupportFrame::World, &a, 220, 60, false)
                .is_ok()
        );
    }

    #[test]
    fn stance_anchor_allows_only_the_frame_delta() {
        let old = Vec2::new(10.0, 20.0);
        let delta = Vec2::new(3.0, -4.0);
        assert!(stance_anchor_is_valid(old, true, old + delta, true, delta));
        assert!(!stance_anchor_is_valid(
            old,
            true,
            old + delta + Vec2::new(0.0, 1e-8),
            true,
            delta,
        ));
    }

    #[test]
    fn stance_to_swing_transition_does_not_count_as_support_slip() {
        let old = Vec2::new(10.0, 20.0);
        let moving_swing_foot = Vec2::new(10.5, 20.0);
        assert!(stance_anchor_is_valid(
            old,
            true,
            moving_swing_foot,
            false,
            Vec2::ZERO,
        ));
    }

    #[test]
    fn reentry_connector_is_the_only_path_edge_exempt_from_rail_visibility() {
        let world = test_world();
        let path = [
            Vec2::new(500.0, 900.0),
            Vec2::new(700.0, 900.0),
            Vec2::new(900.0, 700.0),
        ];
        assert_eq!(first_invalid_path_edge(&world, &path, 200.0), Some(1));
        // A exceção só vale quando o primeiro segmento é o conector medido;
        // não pode liberar uma aresta arbitrária passando outro comprimento.
        assert_eq!(first_invalid_path_edge(&world, &path, 199.0), Some(0));
    }

    #[test]
    fn path_points_must_remain_inside_safe_zone() {
        let world = test_world();
        let path = [Vec2::new(500.0, 500.0), Vec2::new(100.0, 100.0)];
        assert_eq!(first_path_point_outside_safe_zone(&world, &path), Some(1));
    }

    #[test]
    fn integrated_motion_and_foot_invariants_use_relative_frame() {
        let world = test_world();
        let body = Vec2::new(900.0, 900.0);
        let delta = Vec2::new(12.0, -4.0);
        assert!(body_is_in_safe_zone(&world, body));
        assert!(body_displacement_is_valid(
            body,
            body + delta + Vec2::new(0.5, 0.0),
            delta,
            45.0,
            1.0 / 60.0
        ));
        assert!(!body_displacement_is_valid(
            body,
            body + delta + Vec2::new(1.0, 0.0),
            delta,
            45.0,
            1.0 / 60.0
        ));
        let foot = body + Vec2::new(80.0, 0.0);
        assert!(foot_is_on_screen(&world, foot));
        assert!(foot_is_within_r_max(body, foot, 269.3));
        assert!(foot_step_is_valid(
            foot,
            foot + delta + Vec2::new(1.0, 0.0),
            delta,
            900.0,
            1.0 / 60.0
        ));
        assert!(!foot_step_is_valid(
            foot,
            foot + delta + Vec2::new(20.0, 0.0),
            delta,
            900.0,
            1.0 / 60.0
        ));
    }

    #[test]
    fn cross_track_and_turning_invariants_are_strict() {
        assert!(cross_track_is_valid(10.0, 10.0));
        assert!(!cross_track_is_valid(10.0001, 10.0));
        assert!(turning_is_stationary(NavState::Turning, 0.5, 0.99, 1.0));
        assert!(!turning_is_stationary(NavState::Turning, 0.5, 1.0, 1.0));
        assert!(turning_is_stationary(NavState::Following, 0.5, 10.0, 1.0));
        assert!(!turning_is_stationary(
            NavState::Turning,
            f64::NAN,
            0.0,
            1.0
        ));
    }
}
