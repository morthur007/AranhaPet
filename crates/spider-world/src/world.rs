//! Mundo, janelas e trilhos derivados de bordas axis-aligned.
use spider_core::Vec2;

pub use crate::geometry::Rect;
use crate::geometry::{clip_segment_rect, segment_rect_interior, subtract_interval, Interval};

const GEOM_EPS: f64 = 1e-9;

fn interval_contains_roundoff(value: f64, start: f64, end: f64) -> bool {
    // Somente erro de representação em ULPs, não uma tolerância geométrica.
    // O buffer espacial de oclusão (1e-9 px) é maior que este limite para as
    // escalas do mundo, portanto a consulta não reabre a faixa removida.
    let scale = value.abs().max(start.abs()).max(end.abs()).max(1.0);
    let tolerance = 16.0 * f64::EPSILON * scale;
    value >= start - tolerance && value <= end + tolerance
}

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub id: String,
    pub rect: Rect,
    pub z: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SurfaceRef {
    Screen,
    Window(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorldConfig {
    pub screen: Rect,
    pub windows: Vec<Window>,
    /// Deslocamento normal às bordas; zero significa o centro exatamente na borda.
    pub rail_offset: f64,
    /// Folga adicionada ao teto de R_max para determinar a margem segura.
    pub margin_extra: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VisibleInterval {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rail {
    pub id: String,
    pub surface: SurfaceRef,
    pub points: Vec<Vec2>,
    pub closed: bool,
    pub segment_lengths: Vec<f64>,
    pub cumulative: Vec<f64>,
    pub total_length: f64,
    pub visible: Vec<VisibleInterval>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorldError {
    InvalidConfig(String),
    DuplicateZ(i32),
    DuplicateWindowId(String),
    UnknownWindow(String),
}

impl core::fmt::Display for WorldError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidConfig(message) => write!(f, "configuração inválida: {message}"),
            Self::DuplicateZ(z) => write!(f, "WorldError::DuplicateZ({z})"),
            Self::DuplicateWindowId(id) => write!(f, "id de janela duplicado: {id}"),
            Self::UnknownWindow(id) => write!(f, "janela desconhecida: {id}"),
        }
    }
}

impl std::error::Error for WorldError {}

#[derive(Debug, Clone, PartialEq)]
pub struct World {
    pub screen: Rect,
    pub safe_zone: Rect,
    pub r_max: f64,
    pub screen_margin: f64,
    pub windows: Vec<Window>,
    pub rails: Vec<Rail>,
    pub rail_offset: f64,
}

impl Rail {
    #[must_use]
    pub fn point_at(&self, s: f64) -> Vec2 {
        let value = if self.closed && self.total_length > 0.0 {
            s.rem_euclid(self.total_length)
        } else {
            s.clamp(0.0, self.total_length)
        };
        let mut index = self.segment_lengths.len().saturating_sub(1);
        for i in 0..self.segment_lengths.len() {
            if value <= self.cumulative[i + 1] {
                index = i;
                break;
            }
        }
        let length = self.segment_lengths.get(index).copied().unwrap_or(0.0);
        let local = if length > 0.0 {
            ((value - self.cumulative[index]) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let a = self.points[index];
        let b = self.points[(index + 1) % self.points.len()];
        a.lerp(b, local)
    }

    #[must_use]
    pub fn tangent_at(&self, s: f64) -> Vec2 {
        let value = if self.closed && self.total_length > 0.0 {
            s.rem_euclid(self.total_length)
        } else {
            s.clamp(0.0, self.total_length)
        };
        let mut index = self.segment_lengths.len().saturating_sub(1);
        for i in 0..self.segment_lengths.len() {
            if value <= self.cumulative[i + 1] {
                index = i;
                break;
            }
        }
        (self.points[(index + 1) % self.points.len()] - self.points[index]).normalized_or_zero()
    }

    #[must_use]
    pub fn is_visible(&self, s: f64) -> bool {
        self.visible
            .iter()
            .any(|interval| interval_contains_roundoff(s, interval.start, interval.end))
    }

    #[must_use]
    pub fn visible_at(&self, s: f64) -> Option<&VisibleInterval> {
        self.visible
            .iter()
            .find(|interval| interval_contains_roundoff(s, interval.start, interval.end))
    }

    #[must_use]
    pub fn vertex_s(&self) -> Vec<f64> {
        self.cumulative
            .iter()
            .copied()
            .take(self.points.len())
            .collect()
    }
}

impl World {
    pub fn build(config: WorldConfig, r_max: f64) -> Result<Self, WorldError> {
        if !(r_max.is_finite() && r_max > 0.0) {
            return Err(WorldError::InvalidConfig(
                "R_max precisa ser positivo".into(),
            ));
        }
        if !(config.rail_offset.is_finite()
            && config.rail_offset >= 0.0
            && config.margin_extra.is_finite()
            && config.margin_extra >= 0.0)
        {
            return Err(WorldError::InvalidConfig(
                "rail_offset/folga_margem inválidos".into(),
            ));
        }
        if !rect_is_valid(config.screen) {
            return Err(WorldError::InvalidConfig(
                "screen precisa ser finita e positiva".into(),
            ));
        }
        let screen_margin = r_max.ceil() + config.margin_extra;
        let safe_zone = config
            .screen
            .inset(screen_margin)
            .map_err(WorldError::InvalidConfig)?;
        let mut windows = config.windows;
        if windows
            .iter()
            .any(|window| window.id.trim().is_empty() || !rect_is_valid(window.rect))
        {
            return Err(WorldError::InvalidConfig(
                "id de janela vazio ou retângulo inválido".into(),
            ));
        }
        windows.sort_by(|a, b| a.id.cmp(&b.id));
        for pair in windows.windows(2) {
            if pair[0].id == pair[1].id {
                return Err(WorldError::DuplicateWindowId(pair[0].id.clone()));
            }
        }
        let mut z_values = windows.iter().map(|w| w.z).collect::<Vec<_>>();
        z_values.sort_unstable();
        for pair in z_values.windows(2) {
            if pair[0] == pair[1] {
                return Err(WorldError::DuplicateZ(pair[0]));
            }
        }

        let mut rails = Vec::with_capacity(windows.len() + 1);
        let screen_points = rect_path(safe_zone);
        rails.push(make_rail(
            "screen".into(),
            SurfaceRef::Screen,
            screen_points,
            true,
            // A borda da tela é a superfície fixa de sistema; permanece
            // caminhável mesmo quando uma janela maximizada cobre o desktop.
            &windows,
            Some(i32::MAX),
            safe_zone,
        ));
        for window in &windows {
            let expanded = window
                .rect
                .expanded(config.rail_offset)
                .map_err(WorldError::InvalidConfig)?;
            let points = rect_path(expanded);
            rails.push(make_rail(
                format!("window:{}", window.id),
                SurfaceRef::Window(window.id.clone()),
                points,
                true,
                &windows,
                Some(window.z),
                safe_zone,
            ));
        }
        rails.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Self {
            screen: config.screen,
            safe_zone,
            r_max,
            screen_margin,
            windows,
            rails,
            rail_offset: config.rail_offset,
        })
    }

    #[must_use]
    pub fn rail(&self, id: &str) -> Option<&Rail> {
        self.rails.iter().find(|rail| rail.id == id)
    }

    #[must_use]
    pub fn surface_window(&self, surface: SurfaceRef) -> Option<&Window> {
        match surface {
            SurfaceRef::Screen => None,
            SurfaceRef::Window(id) => self.windows.iter().find(|window| window.id == id),
        }
    }

    #[must_use]
    pub fn window_by_id(&self, id: &str) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id)
    }

    /// Projeta em toda a polilinha, inclusive em intervalos atualmente ocultos.
    /// Usado para detectar que uma superfície móvel ficou coberta.
    #[must_use]
    pub fn project_full(&self, rail_id: &str, point: Vec2) -> Option<RailProjection> {
        let rail = self.rail(rail_id)?;
        project_on_rail(rail, point, None)
    }

    /// Projeta somente nos intervalos que permanecem visíveis e caminháveis.
    #[must_use]
    pub fn project_visible(&self, rail_id: &str, point: Vec2) -> Option<RailProjection> {
        let rail = self.rail(rail_id)?;
        project_on_rail(rail, point, Some(&rail.visible))
    }

    #[must_use]
    pub fn nearest_visible_projection(&self, point: Vec2) -> Option<RailProjection> {
        self.rails
            .iter()
            .filter_map(|rail| project_on_rail(rail, point, Some(&rail.visible)))
            .min_by(|a, b| {
                a.distance
                    .total_cmp(&b.distance)
                    .then_with(|| a.rail_id.cmp(&b.rail_id))
            })
    }

    /// Verdadeiro quando o segmento coincide integralmente com um único
    /// segmento geométrico visível de algum trilho. A conexão de reentrada
    /// corpo→primeiro trecho é validada separadamente pelo cenário.
    #[must_use]
    pub fn segment_is_visible(&self, from: Vec2, to: Vec2) -> bool {
        if !from.is_finite() || !to.is_finite() {
            return false;
        }
        if from == to {
            return true;
        }
        for rail in &self.rails {
            for index in 0..rail.segment_lengths.len() {
                let a = rail.points[index];
                let b = rail.points[(index + 1) % rail.points.len()];
                let delta = b - a;
                let length_sq = delta.dot(delta);
                if length_sq <= GEOM_EPS * GEOM_EPS {
                    continue;
                }
                let t0 = (from - a).dot(delta) / length_sq;
                let t1 = (to - a).dot(delta) / length_sq;
                if t0 < -GEOM_EPS || t0 > 1.0 + GEOM_EPS || t1 < -GEOM_EPS || t1 > 1.0 + GEOM_EPS {
                    continue;
                }
                let p0 = a.lerp(b, t0.clamp(0.0, 1.0));
                let p1 = a.lerp(b, t1.clamp(0.0, 1.0));
                if p0.dist(from) > GEOM_EPS || p1.dist(to) > GEOM_EPS {
                    continue;
                }
                let s0 = rail.cumulative[index] + t0.clamp(0.0, 1.0) * rail.segment_lengths[index];
                let s1 = rail.cumulative[index] + t1.clamp(0.0, 1.0) * rail.segment_lengths[index];
                let lo = s0.min(s1);
                let hi = s0.max(s1);
                if rail.visible.iter().any(|interval| {
                    interval_contains_roundoff(lo, interval.start, interval.end)
                        && interval_contains_roundoff(hi, interval.start, interval.end)
                }) {
                    return true;
                }
            }
        }
        false
    }

    pub fn replace_window(&mut self, replacement: Window) -> Result<WindowChange, WorldError> {
        let index = self
            .windows
            .iter()
            .position(|window| window.id == replacement.id)
            .ok_or_else(|| WorldError::UnknownWindow(replacement.id.clone()))?;
        let previous = self.windows[index].clone();
        let change = if previous.rect.width() == replacement.rect.width()
            && previous.rect.height() == replacement.rect.height()
            && previous.z == replacement.z
        {
            WindowChange::RigidMove {
                id: replacement.id.clone(),
                delta: replacement.rect.min - previous.rect.min,
            }
        } else {
            WindowChange::Resize {
                id: replacement.id.clone(),
            }
        };
        let mut candidate_windows = self.windows.clone();
        candidate_windows[index] = replacement;
        let config = WorldConfig {
            screen: self.screen,
            windows: candidate_windows,
            rail_offset: self.rail_offset,
            margin_extra: self.screen_margin - self.r_max.ceil(),
        };
        let rebuilt = Self::build(config, self.r_max)?;
        *self = rebuilt;
        Ok(change)
    }

    pub fn close_window(&mut self, id: &str) -> Result<WindowChange, WorldError> {
        if !self.windows.iter().any(|window| window.id == id) {
            return Err(WorldError::UnknownWindow(id.into()));
        }
        let candidate_windows = self
            .windows
            .iter()
            .filter(|window| window.id != id)
            .cloned()
            .collect();
        let config = WorldConfig {
            screen: self.screen,
            windows: candidate_windows,
            rail_offset: self.rail_offset,
            margin_extra: self.screen_margin - self.r_max.ceil(),
        };
        *self = Self::build(config, self.r_max)?;
        Ok(WindowChange::Closed { id: id.into() })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RailProjection {
    pub rail_id: String,
    pub s: f64,
    pub point: Vec2,
    pub distance: f64,
}

fn project_on_rail(
    rail: &Rail,
    point: Vec2,
    intervals: Option<&[VisibleInterval]>,
) -> Option<RailProjection> {
    let mut best: Option<RailProjection> = None;
    for index in 0..rail.segment_lengths.len() {
        let a = rail.points[index];
        let b = rail.points[(index + 1) % rail.points.len()];
        let delta = b - a;
        let length = rail.segment_lengths[index];
        if length <= GEOM_EPS {
            continue;
        }
        let raw_t = ((point - a).dot(delta) / (length * length)).clamp(0.0, 1.0);
        let candidate_s = rail.cumulative[index] + raw_t * length;
        let candidate_is_allowed = intervals.is_none_or(|items| {
            items.iter().any(|interval| {
                interval_contains_roundoff(candidate_s, interval.start, interval.end)
            })
        });
        if candidate_is_allowed {
            let projected = a.lerp(b, raw_t);
            let candidate = RailProjection {
                rail_id: rail.id.clone(),
                s: candidate_s,
                point: projected,
                distance: point.dist(projected),
            };
            if best.as_ref().is_none_or(|current| {
                candidate.distance < current.distance - GEOM_EPS
                    || ((candidate.distance - current.distance).abs() <= GEOM_EPS
                        && candidate.s < current.s)
            }) {
                best = Some(candidate);
            }
        }
        if let Some(items) = intervals {
            for interval in items {
                let lo = interval.start.max(rail.cumulative[index]);
                let hi = interval.end.min(rail.cumulative[index + 1]);
                if hi < lo {
                    continue;
                }
                for s in [lo, hi] {
                    let local_t = ((s - rail.cumulative[index]) / length).clamp(0.0, 1.0);
                    let p = a.lerp(b, local_t);
                    let endpoint = RailProjection {
                        rail_id: rail.id.clone(),
                        s,
                        point: p,
                        distance: point.dist(p),
                    };
                    if best.as_ref().is_none_or(|current| {
                        endpoint.distance < current.distance - GEOM_EPS
                            || ((endpoint.distance - current.distance).abs() <= GEOM_EPS
                                && endpoint.s < current.s)
                    }) {
                        best = Some(endpoint);
                    }
                }
            }
        }
    }
    best
}

#[derive(Debug, Clone, PartialEq)]
pub enum WindowChange {
    RigidMove { id: String, delta: Vec2 },
    Resize { id: String },
    Closed { id: String },
}

/// R_max a partir do centro do corpo: max_i(|hip_i| + l1_i + l2_i).
#[must_use]
pub fn calculate_r_max(legs: &[spider_core::LegConfig]) -> f64 {
    legs.iter()
        .map(|leg| leg.hip_local.len() + leg.l1 + leg.l2)
        .fold(0.0, f64::max)
}

fn rect_is_valid(rect: Rect) -> bool {
    rect.min.is_finite()
        && rect.max.is_finite()
        && rect.max.x > rect.min.x
        && rect.max.y > rect.min.y
}

fn rect_path(rect: Rect) -> Vec<Vec2> {
    let c = rect.corners();
    vec![c[0], c[1], c[2], c[3]]
}

fn make_rail(
    id: String,
    surface: SurfaceRef,
    points: Vec<Vec2>,
    closed: bool,
    windows: &[Window],
    own_z: Option<i32>,
    safe_zone: Rect,
) -> Rail {
    let segment_count = if closed {
        points.len()
    } else {
        points.len().saturating_sub(1)
    };
    let mut segment_lengths = Vec::with_capacity(segment_count);
    let mut cumulative = Vec::with_capacity(segment_count + 1);
    cumulative.push(0.0);
    for i in 0..segment_count {
        let length = points[i].dist(points[(i + 1) % points.len()]);
        segment_lengths.push(length);
        cumulative.push(cumulative.last().copied().unwrap_or(0.0) + length);
    }
    let total_length = cumulative.last().copied().unwrap_or(0.0);
    let mut visible = Vec::new();
    for index in 0..segment_count {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        let length = segment_lengths[index];
        let Some(clipped) = clip_segment_rect(a, b, safe_zone) else {
            continue;
        };
        let mut pieces = vec![Interval {
            start: clipped.start,
            end: clipped.end,
        }];
        for window in windows {
            let occludes = match own_z {
                Some(z) => window.z > z,
                None => true,
            };
            if !occludes {
                continue;
            }
            if let Some(cut) = segment_rect_interior(a, b, window.rect) {
                pieces = subtract_interval(&pieces, cut, GEOM_EPS);
            }
        }
        for piece in pieces {
            let start = cumulative[index] + piece.start * length;
            let end = cumulative[index] + piece.end * length;
            if end - start > GEOM_EPS {
                visible.push(VisibleInterval { start, end });
            }
        }
    }
    visible.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<VisibleInterval> = Vec::new();
    for interval in visible {
        if let Some(last) = merged.last_mut() {
            if interval.start <= last.end {
                last.end = last.end.max(interval.end);
                continue;
            }
        }
        merged.push(interval);
    }
    Rail {
        id,
        surface,
        points,
        closed,
        segment_lengths,
        cumulative,
        total_length,
        visible: merged,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
    }

    #[test]
    fn nearly_coincident_higher_z_edge_is_conservatively_occluded() {
        // Regressão do contraexemplo mínimo encontrado pelo Proptest:
        // a linha esquerda da janela inferior ficava 0,026 px dentro da
        // janela superior, mas a conversão s→p arredondava o endpoint da
        // oclusão para 1 ULP dentro do retângulo.
        let screen = rect(0.0, 0.0, 3200.0, 2400.0);
        let windows = vec![
            Window {
                id: "w0".into(),
                rect: rect(
                    1743.4652234533098,
                    787.8000632797364,
                    242.8447436735511,
                    336.79782501489353,
                ),
                z: 0,
            },
            Window {
                id: "w1".into(),
                rect: rect(1743.4389984966654, 867.0681976990815, 120.0, 120.0),
                z: 1,
            },
        ];
        let world = World::build(
            WorldConfig {
                screen,
                windows,
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");

        for rail in &world.rails {
            for interval in &rail.visible {
                for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let sample_s = interval.start + (interval.end - interval.start) * fraction;
                    let point = rail.point_at(sample_s);
                    assert!(
                        world.safe_zone.contains(point),
                        "{}: {point:?} fora da zona segura",
                        rail.id
                    );
                    let occluding = match &rail.surface {
                        SurfaceRef::Screen => false,
                        SurfaceRef::Window(id) => {
                            let own = world.window_by_id(id).expect("janela própria");
                            world
                                .windows
                                .iter()
                                .any(|item| item.z > own.z && item.rect.contains_strict(point))
                        }
                    };
                    assert!(
                        !occluding,
                        "{} s={sample_s:.15} ponto={point:?} ainda ocluído",
                        rail.id
                    );
                }
            }
        }
    }

    #[test]
    fn point_just_after_polyline_vertex_uses_outgoing_segment() {
        let rail = make_rail(
            "l".into(),
            SurfaceRef::Screen,
            vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 10.0),
            ],
            false,
            &[],
            Some(i32::MAX),
            Rect::new(Vec2::new(-1.0, -1.0), Vec2::new(11.0, 11.0)).expect("safe"),
        );
        let s = 10.0 + 5e-10;
        let point = rail.point_at(s);
        assert!(
            point.y > 0.0,
            "point snapped back to incoming segment: {point:?}"
        );
        assert!((point.y - 5e-10).abs() < 1e-14);
        assert_eq!(rail.tangent_at(s), Vec2::new(0.0, 1.0));
    }

    #[test]
    fn duplicate_z_is_rejected_without_implicit_tie_breaking() {
        let config = WorldConfig {
            screen: rect(0.0, 0.0, 1200.0, 900.0),
            windows: vec![
                Window {
                    id: "a".into(),
                    rect: rect(320.0, 300.0, 300.0, 200.0),
                    z: 1,
                },
                Window {
                    id: "b".into(),
                    rect: rect(600.0, 300.0, 300.0, 200.0),
                    z: 1,
                },
            ],
            rail_offset: 0.0,
            margin_extra: 10.0,
        };
        assert_eq!(
            World::build(config, 269.3).unwrap_err(),
            WorldError::DuplicateZ(1)
        );
    }

    #[test]
    fn generic_margin_is_280_pixels_when_rmax_is_269_3() {
        let config = WorldConfig {
            screen: rect(0.0, 0.0, 1600.0, 1200.0),
            windows: vec![],
            rail_offset: 0.0,
            margin_extra: 10.0,
        };
        let world = World::build(config, 269.3).expect("world");
        assert_eq!(world.screen_margin, 280.0);
        assert_eq!(world.safe_zone, rect(280.0, 280.0, 1040.0, 640.0));
    }

    #[test]
    fn maximized_window_has_no_visible_window_rail_inside_safe_zone() {
        let screen = rect(0.0, 0.0, 1600.0, 1200.0);
        let config = WorldConfig {
            screen,
            windows: vec![Window {
                id: "max".into(),
                rect: screen,
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        };
        let world = World::build(config, 269.3).expect("world");
        let rail = world.rail("window:max").expect("rail");
        assert!(rail.visible.is_empty());
        assert!(world.rail("screen").is_some_and(|r| !r.visible.is_empty()));
        assert!(!world
            .rail("screen")
            .expect("screen rail")
            .visible
            .is_empty());
    }

    #[test]
    fn route_segment_query_rejects_occluded_edge_span() {
        let config = WorldConfig {
            screen: rect(0.0, 0.0, 2400.0, 1800.0),
            windows: vec![
                Window {
                    id: "low".into(),
                    rect: rect(700.0, 700.0, 900.0, 400.0),
                    z: 1,
                },
                Window {
                    id: "high".into(),
                    rect: rect(1100.0, 650.0, 250.0, 300.0),
                    z: 2,
                },
            ],
            rail_offset: 0.0,
            margin_extra: 10.0,
        };
        let world = World::build(config, 269.3).expect("world");
        assert!(world.segment_is_visible(Vec2::new(800.0, 700.0), Vec2::new(1000.0, 700.0)));
        assert!(!world.segment_is_visible(Vec2::new(1000.0, 700.0), Vec2::new(1400.0, 700.0)));
    }

    #[test]
    fn higher_z_window_occludes_lower_window_edge() {
        let config = WorldConfig {
            screen: rect(0.0, 0.0, 1600.0, 1200.0),
            windows: vec![
                Window {
                    id: "low".into(),
                    rect: rect(400.0, 400.0, 300.0, 200.0),
                    z: 1,
                },
                Window {
                    id: "high".into(),
                    rect: rect(650.0, 350.0, 300.0, 300.0),
                    z: 2,
                },
            ],
            rail_offset: 0.0,
            margin_extra: 10.0,
        };
        let world = World::build(config, 269.3).expect("world");
        let rail = world.rail("window:low").expect("rail lower");
        assert!(rail.visible.len() >= 2);
        assert!(rail.visible.iter().all(|i| i.end > i.start));
    }

    #[test]
    fn window_changes_distinguish_rigid_translation_resize_and_close() {
        let mut world = World::build(
            WorldConfig {
                screen: rect(0.0, 0.0, 1600.0, 1200.0),
                windows: vec![Window {
                    id: "w".into(),
                    rect: rect(400.0, 400.0, 300.0, 200.0),
                    z: 1,
                }],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let moved = world
            .replace_window(Window {
                id: "w".into(),
                rect: rect(410.0, 420.0, 300.0, 200.0),
                z: 1,
            })
            .expect("move");
        assert_eq!(
            moved,
            WindowChange::RigidMove {
                id: "w".into(),
                delta: Vec2::new(10.0, 20.0)
            }
        );
        let resized = world
            .replace_window(Window {
                id: "w".into(),
                rect: rect(410.0, 420.0, 320.0, 200.0),
                z: 1,
            })
            .expect("resize");
        assert_eq!(resized, WindowChange::Resize { id: "w".into() });
        let closed = world.close_window("w").expect("close");
        assert_eq!(closed, WindowChange::Closed { id: "w".into() });
    }

    #[test]
    fn arc_length_roundtrips_on_an_l_shaped_polyline() {
        let rail = Rail {
            id: "L".into(),
            surface: SurfaceRef::Screen,
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(100.0, 0.0),
                Vec2::new(100.0, 100.0),
            ],
            closed: false,
            segment_lengths: vec![100.0, 100.0],
            cumulative: vec![0.0, 100.0, 200.0],
            total_length: 200.0,
            visible: vec![VisibleInterval {
                start: 0.0,
                end: 200.0,
            }],
        };
        let s = 150.0;
        let point = rail.point_at(s);
        assert!(point.dist(Vec2::new(100.0, 50.0)) < 1e-12);
        let projection = project_on_rail(&rail, point, None).expect("projection");
        assert!((projection.s - s).abs() < 1e-9);
        assert!(projection.distance < 1e-12);
    }

    #[test]
    fn projection_at_polyline_corner_prefers_smaller_arc_parameter() {
        let rail = make_rail(
            "l".into(),
            SurfaceRef::Screen,
            vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 10.0),
            ],
            false,
            &[],
            None,
            Rect::new(Vec2::new(-1.0, -1.0), Vec2::new(11.0, 11.0)).expect("safe"),
        );
        let projection = project_on_rail(&rail, Vec2::new(10.0, 0.0), None).expect("projection");
        assert!((projection.s - 10.0).abs() < 1e-9);
    }

    proptest::proptest! {
        #[test]
        fn arc_length_roundtrips_for_all_positions_on_an_l_polyline(s in 0.0f64..200.0) {
            let rail = Rail {
                id: "L".into(),
                surface: SurfaceRef::Screen,
                points: vec![Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0)],
                closed: false,
                segment_lengths: vec![100.0, 100.0],
                cumulative: vec![0.0, 100.0, 200.0],
                total_length: 200.0,
                visible: vec![VisibleInterval { start: 0.0, end: 200.0 }],
            };
            let point = rail.point_at(s);
            let projection = project_on_rail(&rail, point, None).expect("projection");
            prop_assert!((projection.s - s).abs() < 1e-9);
            prop_assert!(projection.distance < 1e-9);
        }

        #[test]
        fn one_to_six_windows_have_only_safe_unoccluded_visible_midpoints(
            specs in proptest::collection::vec(
                (300.0f64..1900.0, 300.0f64..1300.0, 120.0f64..500.0, 120.0f64..350.0),
                1..7,
            ),
        ) {
            let screen = rect(0.0, 0.0, 3200.0, 2400.0);
            let windows = specs.into_iter().enumerate().map(|(index, (x, y, w, h))| {
                Window { id: format!("w{index}"), rect: rect(x, y, w, h), z: index as i32 }
            }).collect();
            let world = World::build(WorldConfig { screen, windows, rail_offset: 0.0, margin_extra: 10.0 }, 269.3).expect("world");
            prop_assert!((1..=6).contains(&world.windows.len()));
            for rail in &world.rails {
                for interval in &rail.visible {
                    for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
                        let sample_s = interval.start + (interval.end - interval.start) * fraction;
                        let point = rail.point_at(sample_s);
                        prop_assert!(
                            world.safe_zone.contains(point),
                            "rail={} s={sample_s:.15} point={point:?} fora da zona segura",
                            rail.id,
                        );
                        let occluding = match &rail.surface {
                            SurfaceRef::Screen => false,
                            SurfaceRef::Window(id) => {
                                let own = world.window_by_id(id).expect("own window");
                                world.windows.iter().any(|item| item.z > own.z && item.rect.contains_strict(point))
                            }
                        };
                        prop_assert!(
                            !occluding,
                            "rail={} s={sample_s:.15} point={point:?} dentro de janela superior",
                            rail.id,
                        );
                    }
                }
            }
        }
    }
}
