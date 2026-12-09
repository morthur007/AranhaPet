//! Grafo determinístico de navegação e A* (Dijkstra apenas como oráculo).
use std::cmp::Ordering;
use std::collections::BinaryHeap;

use spider_core::Vec2;

use crate::world::{Rail, World};

const EPS: f64 = 1e-8;

#[derive(Debug, Clone, PartialEq)]
pub struct RailPosition {
    pub rail_id: String,
    pub s: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphNode {
    pub id: usize,
    pub point: Vec2,
    pub rail_positions: Vec<RailPosition>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphEdge {
    pub to: usize,
    pub cost: f64,
    pub rail_id: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct NavigationGraph {
    pub nodes: Vec<GraphNode>,
    pub adjacency: Vec<Vec<GraphEdge>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphPath {
    pub node_ids: Vec<usize>,
    /// Trilho escolhido pelo planejador para cada aresta, incluindo ligações de custo zero.
    pub edge_rails: Vec<String>,
    pub points: Vec<Vec2>,
    pub total_cost: f64,
}

#[derive(Debug, Clone, Copy)]
struct QueueItem {
    node: usize,
    f_score: f64,
}

impl PartialEq for QueueItem {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node && self.f_score.to_bits() == other.f_score.to_bits()
    }
}
impl Eq for QueueItem {}
impl PartialOrd for QueueItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for QueueItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .total_cmp(&self.f_score)
            .then_with(|| other.node.cmp(&self.node))
    }
}

impl NavigationGraph {
    pub fn build(world: &World) -> Self {
        let mut graph = Self::default();
        let mut candidates: Vec<(String, f64, Vec2)> = Vec::new();

        for rail in &world.rails {
            let mut values = Vec::new();
            for interval in &rail.visible {
                values.push(interval.start);
                values.push(interval.end);
                for vertex_s in rail.vertex_s() {
                    if vertex_s > interval.start && vertex_s < interval.end {
                        values.push(vertex_s);
                    }
                }
            }
            values.sort_by(f64::total_cmp);
            values.dedup_by(|a, b| scalar_roundoff_equal(*a, *b));
            for s in values {
                candidates.push((rail.id.clone(), s, rail.point_at(s)));
            }
        }

        // Cruzamentos são nós compartilhados. Somente interseções em trechos
        // caminháveis entram no grafo.
        for i in 0..world.rails.len() {
            for j in (i + 1)..world.rails.len() {
                let left = &world.rails[i];
                let right = &world.rails[j];
                add_intersections(left, right, &world.windows, &mut candidates);
            }
        }

        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        for (rail_id, s, point) in candidates {
            if let Some(existing) = graph.nodes.iter_mut().find(|node| {
                points_equal_at_roundoff(node.point, point)
                    && node.rail_positions.iter().all(|position| {
                        position.rail_id != rail_id
                            || scalar_roundoff_equal(position.s, s)
                            || world.rail(&rail_id).is_some_and(|rail| {
                                rail.closed
                                    && scalar_roundoff_equal(position.s.min(s), 0.0)
                                    && scalar_roundoff_equal(position.s.max(s), rail.total_length)
                            })
                    })
            }) {
                if !existing
                    .rail_positions
                    .iter()
                    .any(|r| r.rail_id == rail_id && scalar_roundoff_equal(r.s, s))
                {
                    existing.rail_positions.push(RailPosition { rail_id, s });
                }
            } else {
                let id = graph.nodes.len();
                graph.nodes.push(GraphNode {
                    id,
                    point,
                    rail_positions: vec![RailPosition { rail_id, s }],
                });
            }
        }
        graph.adjacency.resize_with(graph.nodes.len(), Vec::new);

        for rail in &world.rails {
            let mut located: Vec<(f64, usize)> = graph
                .nodes
                .iter()
                .enumerate()
                .flat_map(|(node_id, node)| {
                    node.rail_positions
                        .iter()
                        .filter(move |position| position.rail_id == rail.id)
                        .map(move |position| (position.s, node_id))
                })
                .collect();
            located.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            located.dedup_by(|a, b| scalar_roundoff_equal(a.0, b.0) && a.1 == b.1);
            for pair in located.windows(2) {
                let (s0, n0) = pair[0];
                let (s1, n1) = pair[1];
                if n0 != n1 && arc_is_visible(rail, s0, s1) {
                    let cost = s1 - s0;
                    graph.add_undirected_edge(n0, n1, cost, &rail.id);
                }
            }
            if rail.closed && located.len() >= 2 {
                if let (Some((s0, n0)), Some((s1, n1))) = (located.first(), located.last()) {
                    if n0 != n1 && rail.is_visible(0.0) && rail.is_visible(rail.total_length) {
                        let cost = rail.total_length - *s1 + *s0;
                        if cost > EPS {
                            graph.add_undirected_edge(*n0, *n1, cost, &rail.id);
                        }
                    }
                }
            }
        }
        for edges in &mut graph.adjacency {
            edges.sort_by(|a, b| a.to.cmp(&b.to).then_with(|| a.rail_id.cmp(&b.rail_id)));
        }
        graph
    }

    pub(crate) fn add_undirected_edge(&mut self, a: usize, b: usize, cost: f64, rail_id: &str) {
        if !(cost.is_finite() && cost >= 0.0) {
            return;
        }
        if !self.adjacency[a]
            .iter()
            .any(|edge| edge.to == b && edge.rail_id == rail_id)
        {
            self.adjacency[a].push(GraphEdge {
                to: b,
                cost,
                rail_id: rail_id.into(),
            });
        }
        if !self.adjacency[b]
            .iter()
            .any(|edge| edge.to == a && edge.rail_id == rail_id)
        {
            self.adjacency[b].push(GraphEdge {
                to: a,
                cost,
                rail_id: rail_id.into(),
            });
        }
    }

    #[must_use]
    pub fn shortest_path(&self, start: usize, goal: usize) -> Option<GraphPath> {
        self.search(start, goal, true)
    }

    /// Oráculo de teste. Não é usado pela navegação de produção.
    #[must_use]
    pub fn dijkstra_path(&self, start: usize, goal: usize) -> Option<GraphPath> {
        self.search(start, goal, false)
    }

    fn search(&self, start: usize, goal: usize, use_heuristic: bool) -> Option<GraphPath> {
        if start >= self.nodes.len() || goal >= self.nodes.len() {
            return None;
        }
        let mut open = BinaryHeap::new();
        let mut g_score = vec![f64::INFINITY; self.nodes.len()];
        let mut came_from: Vec<Option<(usize, usize)>> = vec![None; self.nodes.len()];
        g_score[start] = 0.0;
        let h = if use_heuristic {
            self.nodes[start].point.dist(self.nodes[goal].point)
        } else {
            0.0
        };
        open.push(QueueItem {
            node: start,
            f_score: h,
        });
        let mut visited = vec![false; self.nodes.len()];

        while let Some(current) = open.pop() {
            if current.node == goal {
                break;
            }
            if visited[current.node] {
                continue;
            }
            visited[current.node] = true;
            for (index, edge) in self.adjacency[current.node].iter().enumerate() {
                let tentative = g_score[current.node] + edge.cost;
                if tentative + 1e-12 < g_score[edge.to] {
                    g_score[edge.to] = tentative;
                    came_from[edge.to] = Some((current.node, index));
                    let heuristic = if use_heuristic {
                        self.nodes[edge.to].point.dist(self.nodes[goal].point)
                    } else {
                        0.0
                    };
                    open.push(QueueItem {
                        node: edge.to,
                        f_score: tentative + heuristic,
                    });
                }
            }
        }
        if !g_score[goal].is_finite() {
            return None;
        }
        let mut node_ids = vec![goal];
        let mut edge_rails = Vec::new();
        let mut cursor = goal;
        while cursor != start {
            let (parent, edge) = came_from[cursor]?;
            edge_rails.push(self.adjacency[parent][edge].rail_id.clone());
            cursor = parent;
            node_ids.push(cursor);
        }
        node_ids.reverse();
        edge_rails.reverse();
        let points = node_ids.iter().map(|id| self.nodes[*id].point).collect();
        Some(GraphPath {
            node_ids,
            edge_rails,
            points,
            total_cost: g_score[goal],
        })
    }

    #[must_use]
    pub fn nearest_node(&self, point: Vec2) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.point.dist(point).total_cmp(&b.point.dist(point)))
            .map(|(index, _)| index)
    }
}

fn scalar_roundoff_equal(a: f64, b: f64) -> bool {
    let scale = a.abs().max(b.abs()).max(1.0);
    (a - b).abs() <= 32.0 * f64::EPSILON * scale
}

fn points_equal_at_roundoff(a: Vec2, b: Vec2) -> bool {
    let scale =
        a.x.abs()
            .max(a.y.abs())
            .max(b.x.abs())
            .max(b.y.abs())
            .max(1.0);
    a.dist(b) <= 32.0 * f64::EPSILON * scale
}

fn arc_is_visible(rail: &Rail, start: f64, end: f64) -> bool {
    if end < start {
        return false;
    }
    // Os extremos e o ponto médio isolados não bastam: os três poderiam cair
    // em intervalos distintos separados por uma lacuna ocluída. Uma única
    // janela visível precisa conter o arco inteiro.
    rail.visible.iter().any(|interval| {
        let start_scale = start.abs().max(interval.start.abs()).max(1.0);
        let end_scale = end.abs().max(interval.end.abs()).max(1.0);
        let start_tol = 16.0 * f64::EPSILON * start_scale;
        let end_tol = 16.0 * f64::EPSILON * end_scale;
        start >= interval.start - start_tol && end <= interval.end + end_tol
    })
}

fn add_intersections(
    left: &Rail,
    right: &Rail,
    windows: &[crate::world::Window],
    out: &mut Vec<(String, f64, Vec2)>,
) {
    for i in 0..left.segment_lengths.len() {
        let a = left.points[i];
        let b = left.points[(i + 1) % left.points.len()];
        for j in 0..right.segment_lengths.len() {
            let c = right.points[j];
            let d = right.points[(j + 1) % right.points.len()];
            for (point, t, u) in segment_intersections(a, b, c, d) {
                let raw_s_left = left.cumulative[i] + t * left.segment_lengths[i];
                let raw_s_right = right.cumulative[j] + u * right.segment_lengths[j];
                // Uma interseção exatamente na borda da janela superior é
                // caminhável como nó compartilhado. A faixa conservadora de
                // oclusão pode ter recuado alguns ULPs do endpoint para nunca
                // reabrir o interior coberto; nesse caso, ancora-se o s no
                // endpoint visível mais próximo, sem criar aresta dentro da
                // janela. Lacunas físicas maiores que a tolerância continuam
                // sem conexão.
                if let (Some(s_left), Some(s_right)) = (
                    visible_intersection_s(left, raw_s_left, point, windows),
                    visible_intersection_s(right, raw_s_right, point, windows),
                ) {
                    add_or_update_intersection_candidate(out, &left.id, s_left, point);
                    add_or_update_intersection_candidate(out, &right.id, s_right, point);
                }
            }
        }
    }
}

fn add_or_update_intersection_candidate(
    out: &mut Vec<(String, f64, Vec2)>,
    rail_id: &str,
    s: f64,
    point: Vec2,
) {
    // Se o s foi ancorado ao endpoint de visibilidade recuado, substitui a
    // posição numérica convertida s→p pela interseção geométrica exata. Assim
    // as duas superfícies recebem o mesmo ponto sem ampliar a tolerância global
    // de união de nós nem criar uma aresta de comprimento zero.
    if let Some(index) = out.iter().position(|(id, candidate_s, _)| {
        id.as_str() == rail_id && scalar_roundoff_equal(*candidate_s, s)
    }) {
        out[index].2 = point;
    } else {
        out.push((rail_id.to_string(), s, point));
    }
}

fn visible_intersection_s(
    rail: &Rail,
    raw_s: f64,
    point: Vec2,
    windows: &[crate::world::Window],
) -> Option<f64> {
    if rail.is_visible(raw_s) {
        return Some(raw_s);
    }

    let own_z = match &rail.surface {
        crate::world::SurfaceRef::Screen => None,
        crate::world::SurfaceRef::Window(id) => windows
            .iter()
            .find(|window| window.id == *id)
            .map(|window| window.z),
    };
    let scale = rail.points.iter().fold(
        raw_s.abs().max(point.x.abs()).max(point.y.abs()).max(1.0),
        |value, p| value.max(p.x.abs()).max(p.y.abs()),
    );
    // A borda deve coincidir dentro de erro de representação puro. Já o
    // recuo do intervalo visível inclui o guard espacial mínimo de 1e-9 px;
    // são tolerâncias diferentes e não podem ser confundidas.
    let boundary_tolerance = 256.0 * f64::EPSILON * scale;
    let endpoint_tolerance = 2.0 * (128.0 * f64::EPSILON * scale).max(1e-9);

    let touches_occluding_boundary = windows.iter().any(|window| {
        if own_z.is_some_and(|z| window.z <= z) {
            return false;
        }
        let rect = window.rect;
        let inside = point.x >= rect.min.x - boundary_tolerance
            && point.x <= rect.max.x + boundary_tolerance
            && point.y >= rect.min.y - boundary_tolerance
            && point.y <= rect.max.y + boundary_tolerance;
        let on_boundary = (point.x - rect.min.x).abs() <= boundary_tolerance
            || (point.x - rect.max.x).abs() <= boundary_tolerance
            || (point.y - rect.min.y).abs() <= boundary_tolerance
            || (point.y - rect.max.y).abs() <= boundary_tolerance;
        inside && on_boundary
    });
    if !touches_occluding_boundary {
        return None;
    }

    rail.visible
        .iter()
        .flat_map(|interval| [interval.start, interval.end])
        .map(|endpoint| (endpoint, (endpoint - raw_s).abs()))
        .filter(|(_, distance)| *distance <= endpoint_tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(endpoint, _)| endpoint)
}

fn segment_intersections(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Vec<(Vec2, f64, f64)> {
    let r = b - a;
    let s = d - c;
    let denominator = r.cross(s);
    let q = c - a;
    if denominator.abs() <= EPS {
        // Segmentos paralelos e colineares podem compartilhar uma borda.
        // Seus extremos de sobreposição são nós de conexão do grafo.
        if q.cross(r).abs() > EPS || r.dot(r) <= EPS || s.dot(s) <= EPS {
            return Vec::new();
        }
        let t0 = q.dot(r) / r.dot(r);
        let t1 = (d - a).dot(r) / r.dot(r);
        let lo = t0.min(t1).max(0.0);
        let hi = t0.max(t1).min(1.0);
        if hi < lo - EPS {
            return Vec::new();
        }
        let mut result: Vec<(Vec2, f64, f64)> = Vec::new();
        for t in [lo, hi] {
            let point = a.lerp(b, t.clamp(0.0, 1.0));
            let u = ((point - c).dot(s) / s.dot(s)).clamp(0.0, 1.0);
            if result
                .last()
                .is_none_or(|(old_point, _, _)| old_point.dist(point) > EPS)
            {
                result.push((point, t.clamp(0.0, 1.0), u));
            }
        }
        return result;
    }
    let t = q.cross(s) / denominator;
    let u = q.cross(r) / denominator;
    if (-EPS..=1.0 + EPS).contains(&t) && (-EPS..=1.0 + EPS).contains(&u) {
        vec![(
            a.lerp(b, t.clamp(0.0, 1.0)),
            t.clamp(0.0, 1.0),
            u.clamp(0.0, 1.0),
        )]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn graph() -> NavigationGraph {
        let points = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(20.0, 10.0),
            Vec2::new(20.0, 0.0),
        ];
        let mut result = NavigationGraph::default();
        for (id, point) in points.iter().enumerate() {
            result.nodes.push(GraphNode {
                id,
                point: *point,
                rail_positions: Vec::new(),
            });
            result.adjacency.push(Vec::new());
        }
        let edges = [
            (0, 1, 10.0),
            (1, 2, 10.0),
            (2, 3, 10.0),
            (3, 4, 10.0),
            (0, 4, 50.0),
        ];
        for (a, b, cost) in edges {
            result.adjacency[a].push(GraphEdge {
                to: b,
                cost,
                rail_id: "t".into(),
            });
            result.adjacency[b].push(GraphEdge {
                to: a,
                cost,
                rail_id: "t".into(),
            });
        }
        result
    }

    #[test]
    fn astar_matches_dijkstra_on_five_node_graph() {
        let g = graph();
        let a = g.shortest_path(0, 4).expect("A*");
        let d = g.dijkstra_path(0, 4).expect("Dijkstra");
        assert!((a.total_cost - d.total_cost).abs() < 1e-12);
        assert_eq!(a.node_ids, vec![0, 1, 2, 3, 4]);
        assert!((a.total_cost - 40.0).abs() < 1e-12);
    }

    #[test]
    fn segment_intersection_finds_crossing_and_collinear_shared_edge() {
        let crossing = segment_intersections(
            Vec2::new(0.0, 5.0),
            Vec2::new(10.0, 5.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(5.0, 10.0),
        );
        assert_eq!(crossing.len(), 1);
        assert!(crossing[0].0.dist(Vec2::new(5.0, 5.0)) < 1e-9);
        let shared = segment_intersections(
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(30.0, 0.0),
        );
        assert_eq!(shared.len(), 2);
        assert!(shared[0].0.dist(Vec2::new(10.0, 0.0)) < 1e-9);
        assert!(shared[1].0.dist(Vec2::new(20.0, 0.0)) < 1e-9);
    }

    #[test]
    fn visible_arc_must_fit_inside_one_interval_without_crossing_an_occlusion_gap() {
        let rail = Rail {
            id: "test".into(),
            surface: crate::world::SurfaceRef::Screen,
            points: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)],
            closed: false,
            segment_lengths: vec![10.0],
            cumulative: vec![0.0, 10.0],
            total_length: 10.0,
            visible: vec![
                crate::world::VisibleInterval {
                    start: 0.0,
                    end: 4.0,
                },
                crate::world::VisibleInterval {
                    start: 6.0,
                    end: 10.0,
                },
            ],
        };
        assert!(arc_is_visible(&rail, 1.0, 3.0));
        assert!(!arc_is_visible(&rail, 2.0, 8.0));
    }

    #[test]
    fn graph_does_not_merge_nodes_across_a_sub_epsilon_occlusion_gap() {
        use crate::geometry::Rect;
        use crate::world::{SurfaceRef, VisibleInterval, World};
        let rail = Rail {
            id: "screen".into(),
            surface: SurfaceRef::Screen,
            points: vec![Vec2::new(2400.0, 0.0), Vec2::new(2410.0, 0.0)],
            closed: false,
            segment_lengths: vec![10.0],
            cumulative: vec![0.0, 10.0],
            total_length: 10.0,
            visible: vec![
                VisibleInterval {
                    start: 0.0,
                    end: 5.0,
                },
                VisibleInterval {
                    start: 5.0 + 5e-10,
                    end: 10.0,
                },
            ],
        };
        let screen = Rect::new(Vec2::new(2399.0, -1.0), Vec2::new(2411.0, 1.0)).expect("screen");
        let world = World {
            screen,
            safe_zone: screen,
            r_max: 1.0,
            screen_margin: 0.0,
            windows: Vec::new(),
            rails: vec![rail],
            rail_offset: 0.0,
        };
        let graph = NavigationGraph::build(&world);
        let before = graph
            .nodes
            .iter()
            .find(|node| {
                node.rail_positions
                    .iter()
                    .any(|position| position.rail_id == "screen" && position.s == 5.0)
            })
            .expect("nó antes do vão")
            .id;
        let after_s = 5.0 + 5e-10;
        let after = graph
            .nodes
            .iter()
            .find(|node| {
                node.rail_positions
                    .iter()
                    .any(|position| position.rail_id == "screen" && position.s == after_s)
            })
            .expect("nó depois do vão")
            .id;
        assert_ne!(
            before, after,
            "extremos de uma lacuna positiva não podem ser o mesmo nó"
        );
        assert!(
            !graph.adjacency[before].iter().any(|edge| edge.to == after),
            "o grafo não pode criar uma aresta através do intervalo ocluído"
        );
    }

    #[test]
    fn graph_merges_two_rails_at_a_shared_t_junction() {
        use crate::geometry::Rect;
        use crate::world::{Window, WorldConfig};
        let rect = |x: f64, y: f64, w: f64, h: f64| {
            Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
        };
        let world = World::build(
            WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: vec![
                    Window {
                        id: "left".into(),
                        rect: rect(600.0, 600.0, 600.0, 400.0),
                        z: 1,
                    },
                    Window {
                        id: "right".into(),
                        rect: rect(1200.0, 800.0, 400.0, 400.0),
                        z: 2,
                    },
                ],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let graph = NavigationGraph::build(&world);
        assert!(graph.nodes.iter().any(|node| {
            node.rail_positions
                .iter()
                .any(|position| position.rail_id == "window:left")
                && node
                    .rail_positions
                    .iter()
                    .any(|position| position.rail_id == "window:right")
        }));
    }

    #[test]
    fn graph_creates_four_shared_nodes_for_crossing_window_edges() {
        use crate::geometry::Rect;
        use crate::world::{Window, WorldConfig};
        let rect = |x: f64, y: f64, w: f64, h: f64| {
            Rect::new(Vec2::new(x, y), Vec2::new(x + w, y + h)).expect("rect")
        };
        // A janela vertical de z=2 oculta o trecho interno das duas bordas
        // horizontais da janela z=1. Seus quatro encontros com as bordas
        // verticais ficam como nós compartilhados entre os dois trilhos.
        let world = World::build(
            WorldConfig {
                screen: rect(0.0, 0.0, 2400.0, 1800.0),
                windows: vec![
                    Window {
                        id: "horizontal".into(),
                        rect: rect(600.0, 900.0, 1200.0, 40.0),
                        z: 1,
                    },
                    Window {
                        id: "vertical".into(),
                        rect: rect(1180.0, 600.0, 40.0, 640.0),
                        z: 2,
                    },
                ],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            269.3,
        )
        .expect("world");
        let graph = NavigationGraph::build(&world);
        let intersections = graph
            .nodes
            .iter()
            .filter(|node| {
                node.rail_positions
                    .iter()
                    .any(|position| position.rail_id == "window:horizontal")
                    && node
                        .rail_positions
                        .iter()
                        .any(|position| position.rail_id == "window:vertical")
            })
            .collect::<Vec<_>>();
        assert_eq!(
            intersections.len(),
            4,
            "cada encontro visível precisa ser um nó compartilhado"
        );
        assert!(intersections
            .iter()
            .all(|node| graph.adjacency[node.id].len() >= 3));
    }

    #[test]
    fn intersection_at_occlusion_boundary_is_shared_but_hidden_interior_is_not() {
        use crate::geometry::Rect;
        use crate::world::{SurfaceRef, VisibleInterval, Window};
        let lower = Rail {
            id: "lower".into(),
            surface: SurfaceRef::Window("lower".into()),
            points: vec![Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0)],
            closed: false,
            segment_lengths: vec![100.0],
            cumulative: vec![0.0, 100.0],
            total_length: 100.0,
            visible: vec![VisibleInterval {
                start: 0.0,
                end: 49.999999999,
            }],
        };
        let upper = Window {
            id: "upper".into(),
            rect: Rect::new(Vec2::new(50.0, -10.0), Vec2::new(80.0, 10.0)).expect("rect"),
            z: 2,
        };
        let lower_window = Window {
            id: "lower".into(),
            rect: Rect::new(Vec2::new(0.0, -5.0), Vec2::new(100.0, 5.0)).expect("rect"),
            z: 1,
        };
        let windows = [lower_window, upper];
        let snapped = visible_intersection_s(&lower, 50.0, Vec2::new(50.0, 0.0), &windows);
        assert_eq!(snapped, Some(49.999999999));
        let hidden = visible_intersection_s(&lower, 60.0, Vec2::new(60.0, 0.0), &windows);
        assert_eq!(hidden, None, "interior oculto não pode virar nó caminhável");
    }

    #[test]
    fn disconnected_graph_returns_no_path() {
        let mut g = graph();
        g.adjacency[0].clear();
        g.adjacency[1].retain(|e| e.to != 0);
        assert!(g.shortest_path(0, 4).is_none());
    }

    proptest::proptest! {
        #[test]
        fn astar_cost_matches_dijkstra_on_generated_connected_graphs(
            count in 2usize..24,
            seed in any::<u64>(),
        ) {
            let mut generated = NavigationGraph::default();
            for id in 0..count {
                generated.nodes.push(GraphNode {
                    id,
                    point: Vec2::new(id as f64 * 10.0, (seed.rotate_left(id as u32) % 101) as f64),
                    rail_positions: Vec::new(),
                });
                generated.adjacency.push(Vec::new());
            }
            // A connected chain plus deterministic extra edges.
            for id in 0..count - 1 {
                let cost = generated.nodes[id].point.dist(generated.nodes[id + 1].point);
                generated.add_undirected_edge(id, id + 1, cost.max(1e-6), "chain");
            }
            for a in 0..count {
                for b in (a + 2)..count {
                    let mix = seed.wrapping_add((a as u64 + 1) * 0x9e37_79b9).rotate_left((b % 63) as u32);
                    if mix & 3 == 0 {
                        let cost = generated.nodes[a].point.dist(generated.nodes[b].point) + (mix % 19) as f64;
                        generated.add_undirected_edge(a, b, cost.max(1e-6), "extra");
                    }
                }
            }
            let astar = generated.shortest_path(0, count - 1).expect("connected A*");
            let dijkstra = generated.dijkstra_path(0, count - 1).expect("connected Dijkstra");
            prop_assert!((astar.total_cost - dijkstra.total_cost).abs() < 1e-8);
        }
    }
}
