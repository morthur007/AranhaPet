//! SVGs determinísticos para revisão dos mapas e da navegação.
use spider_core::{Body, Vec2};

use crate::graph::NavigationGraph;
use crate::navigation::{NavSample, NavState, RoutePlan};
use crate::world::{Rail, World};

const FONT: &str = "DejaVu Sans, sans-serif";
type NavPanel = (&'static str, fn(&NavSample) -> f64);

#[derive(Debug, Clone, Copy)]
pub struct ScenarioRender<'a> {
    pub name: &'a str,
    pub world_map_svg: &'a str,
    pub path_overlay_svg: &'a str,
    pub nav_plots_svg: &'a str,
    pub frame_strip_svg: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegVisual {
    pub hip: Vec2,
    pub joint: Vec2,
    pub foot: Vec2,
    pub stance: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameVisual {
    pub tick: u64,
    pub body: Body,
    pub legs: Vec<LegVisual>,
    pub surface_switch: bool,
    pub violation: bool,
}

#[must_use]
pub fn render_world_map(
    world: &World,
    graph: Option<&NavigationGraph>,
    body: Option<Vec2>,
) -> String {
    let width = world.screen.width();
    let height = world.screen.height();
    let to_svg = |point: Vec2| point - world.screen.min;
    let mut svg = header(width, height);
    svg.push_str(&format!(
        r##"<rect x="0" y="0" width="{width:.2}" height="{height:.2}" fill="#f7f8fa"/>"##
    ));
    for window in &world.windows {
        let min = to_svg(window.rect.min);
        svg.push_str(&format!(
            r##"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="#dce4ef" stroke="#53657a" stroke-width="2"/><text x="{:.2}" y="{:.2}" font-family="{}" font-size="15" fill="#233243">{} (z={})</text>"##,
            min.x, min.y, window.rect.width(), window.rect.height(),
            min.x + 8.0, min.y + 20.0, FONT, escape_xml(&window.id), window.z,
        ));
    }
    let safe_min = to_svg(world.safe_zone.min);
    svg.push_str(&format!(
        r##"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="none" stroke="#64748b" stroke-width="2" stroke-dasharray="9 5"/><text x="{:.2}" y="{:.2}" font-family="{}" font-size="13" fill="#475569">zona segura · margem {:.0}px · R_max {:.1}px</text>"##,
        safe_min.x, safe_min.y, world.safe_zone.width(), world.safe_zone.height(),
        safe_min.x + 8.0, safe_min.y - 8.0, FONT, world.screen_margin, world.r_max,
    ));
    for rail in &world.rails {
        render_rail(&mut svg, rail, world.screen.min);
    }
    if let Some(graph) = graph {
        for (from, edges) in graph.adjacency.iter().enumerate() {
            for edge in edges.iter().filter(|edge| edge.to > from) {
                let a = to_svg(graph.nodes[from].point);
                let b = to_svg(graph.nodes[edge.to].point);
                svg.push_str(&format!(
                    r##"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="#384b63" stroke-width="3" opacity="0.6"/><text x="{:.2}" y="{:.2}" font-family="{}" font-size="10" fill="#24364a">{:.1}</text>"##,
                    a.x, a.y, b.x, b.y, (a.x+b.x)*0.5+3.0, (a.y+b.y)*0.5-3.0, FONT, edge.cost,
                ));
            }
        }
        for node in &graph.nodes {
            let point = to_svg(node.point);
            svg.push_str(&format!(
                r##"<circle cx="{:.2}" cy="{:.2}" r="5" fill="#fff" stroke="#1d3557" stroke-width="2"/><text x="{:.2}" y="{:.2}" font-family="{}" font-size="11" fill="#172b45">{}</text>"##,
                point.x, point.y, point.x+6.0, point.y-7.0, FONT, node.id,
            ));
        }
    }
    if let Some(center) = body {
        let point = to_svg(center);
        svg.push_str(&format!(
            r##"<circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="none" stroke="#8b5cf6" stroke-width="2" stroke-dasharray="6 5"/><circle cx="{:.2}" cy="{:.2}" r="5" fill="#8b5cf6"/>"##,
            point.x, point.y, world.r_max, point.x, point.y,
        ));
    }
    svg.push_str("</svg>");
    svg
}

#[must_use]
pub fn render_path_overlay(
    world: &World,
    plan: &RoutePlan,
    body: Vec2,
    target: Vec2,
    ld: f64,
) -> String {
    let to_svg = |point: Vec2| point - world.screen.min;
    let mut svg = render_world_map(world, None, Some(body));
    svg.truncate(svg.len().saturating_sub(6));
    let path = plan
        .points
        .iter()
        .map(|point| {
            let point = to_svg(*point);
            format!("{:.2},{:.2}", point.x, point.y)
        })
        .collect::<Vec<_>>()
        .join(" ");
    let body_svg = to_svg(body);
    let target_svg = to_svg(target);
    svg.push_str(&format!(
        r##"<polyline points="{}" fill="none" stroke="#e76f00" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/><circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="none" stroke="#e76f00" stroke-width="2" stroke-dasharray="5 4"/><circle cx="{:.2}" cy="{:.2}" r="6" fill="#2563eb"/><circle cx="{:.2}" cy="{:.2}" r="4" fill="#1d3557"/>"##,
        path, body_svg.x, body_svg.y, ld, target_svg.x, target_svg.y, body_svg.x, body_svg.y,
    ));
    for (index, triple) in plan.points.windows(3).enumerate() {
        let incoming = (triple[1] - triple[0]).normalized_or_zero();
        let outgoing = (triple[2] - triple[1]).normalized_or_zero();
        let angle = incoming.dot(outgoing).clamp(-1.0, 1.0).acos();
        if angle > 20.0_f64.to_radians() {
            let point = to_svg(triple[1]);
            svg.push_str(&format!(
                r##"<circle cx="{:.2}" cy="{:.2}" r="10" fill="#fff" stroke="#a16207" stroke-width="3"/><text x="{:.2}" y="{:.2}" font-family="{}" font-size="11" fill="#a16207">hard {}</text>"##,
                point.x, point.y, point.x + 12.0, point.y - 12.0, FONT, index + 1,
            ));
        }
    }
    svg.push_str("</svg>");
    svg
}

#[must_use]
pub fn render_nav_plots(samples: &[NavSample], width: f64, height: f64) -> String {
    let mut svg = header(width, height);
    svg.push_str(&format!(
        r##"<rect width="{width:.2}" height="{height:.2}" fill="#fff"/>"##
    ));
    if samples.is_empty() {
        svg.push_str(&format!(
            r##"<text x="20" y="35" font-family="{}">sem amostras</text></svg>"##,
            FONT
        ));
        return svg;
    }
    let panel_count = 4usize;
    let panel_height = (height - 60.0) / panel_count as f64;
    let panels: [NavPanel; 3] = [
        ("Erro transversal (px)", |sample: &NavSample| {
            sample.cross_track_error
        }),
        ("Velocidade comandada (px/s)", |sample: &NavSample| {
            sample.v_des
        }),
        (
            "Velocidade angular comandada (rad/s)",
            |sample: &NavSample| sample.omega_des,
        ),
    ];
    for (index, (label, value_fn)) in panels.iter().enumerate() {
        let top = 22.0 + index as f64 * panel_height;
        let values = samples.iter().map(value_fn).collect::<Vec<_>>();
        let min = values
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
            .min(0.0);
        let max = values
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
            .max(1e-9);
        let span = (max - min).max(1e-9);
        svg.push_str(&format!(r##"<text x="18" y="{:.2}" font-family="{}" font-size="14" fill="#172b45">{}</text><line x1="55" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="#ccd3dc"/>"##, top+14.0, FONT, label, top+24.0, width-20.0, top+24.0));
        let points = values
            .iter()
            .enumerate()
            .map(|(i, value)| {
                let x = 55.0
                    + i as f64 * (width - 85.0) / (values.len().saturating_sub(1).max(1) as f64);
                let y = top + panel_height - 18.0 - ((*value - min) / span) * (panel_height - 55.0);
                format!("{x:.2},{y:.2}")
            })
            .collect::<Vec<_>>()
            .join(" ");
        let color = ["#2a9d8f", "#b77906", "#457b9d"][index];
        svg.push_str(&format!(
            r##"<polyline points="{}" fill="none" stroke="{}" stroke-width="2"/>"##,
            points, color
        ));
    }
    let top = 22.0 + 3.0 * panel_height;
    let labels = [
        "Idle",
        "Following",
        "Turning",
        "Reentering",
        "Arrived",
        "Blocked",
    ];
    svg.push_str(&format!(r##"<text x="18" y="{:.2}" font-family="{}" font-size="14" fill="#172b45">Estado do navegador</text>"##, top + 14.0, FONT));
    for (state_index, label) in labels.iter().enumerate() {
        let y = top + 35.0 + state_index as f64 * ((panel_height - 48.0) / 6.0);
        svg.push_str(&format!(
            r##"<text x="18" y="{:.2}" font-family="{}" font-size="10" fill="#475569">{}</text>"##,
            y + 3.0,
            FONT,
            label
        ));
    }
    let state_points = samples
        .iter()
        .enumerate()
        .map(|(i, sample)| {
            let x = 120.0
                + i as f64 * (width - 150.0) / (samples.len().saturating_sub(1).max(1) as f64);
            let state = match sample.state {
                NavState::Idle => 0,
                NavState::Following => 1,
                NavState::Turning => 2,
                NavState::Reentering => 3,
                NavState::Arrived => 4,
                NavState::Blocked => 5,
            };
            let y = top + 33.0 + state as f64 * ((panel_height - 48.0) / 6.0);
            format!("{x:.2},{y:.2}")
        })
        .collect::<Vec<_>>()
        .join(" ");
    svg.push_str(&format!(
        r##"<polyline points="{}" fill="none" stroke="#7c3aed" stroke-width="2.5"/>"##,
        state_points
    ));
    svg.push_str("</svg>");
    svg
}

/// Body geometry for the Stage 3.1 preview. Does not affect simulation.
pub struct BodyDrawing<'a> {
    pub parts: &'a [Vec<Vec2>],
    pub reference_diameter: f64,
}

#[must_use]
pub fn render_route_strip(
    world: &World,
    route: &[Vec2],
    frames: &[FrameVisual],
    width: f64,
) -> String {
    render_route_strip_impl(world, route, frames, width, None)
}

#[must_use]
pub fn render_route_strip_with_body(
    world: &World,
    route: &[Vec2],
    frames: &[FrameVisual],
    width: f64,
    body: &BodyDrawing<'_>,
) -> String {
    render_route_strip_impl(world, route, frames, width, Some(body))
}

fn render_route_strip_impl(
    world: &World,
    route: &[Vec2],
    frames: &[FrameVisual],
    width: f64,
    body: Option<&BodyDrawing<'_>>,
) -> String {
    let height = 430.0;
    let mut svg = header(width, height);
    svg.push_str(&format!(
        r##"<rect width="{width:.2}" height="{height:.2}" fill="#f8fafc"/>"##
    ));
    let map_x = 20.0;
    let map_y = 18.0;
    let map_w = width - 40.0;
    let map_h = 205.0;
    let scale = (map_w / world.screen.width()).min(map_h / world.screen.height());
    let draw_w = world.screen.width() * scale;
    let draw_h = world.screen.height() * scale;
    let ox = map_x + (map_w - draw_w) * 0.5;
    let oy = map_y + (map_h - draw_h) * 0.5;
    let tx = |p: Vec2| {
        Vec2::new(
            ox + (p.x - world.screen.min.x) * scale,
            oy + (p.y - world.screen.min.y) * scale,
        )
    };
    svg.push_str(&format!(r##"<rect x="{ox:.2}" y="{oy:.2}" width="{draw_w:.2}" height="{draw_h:.2}" fill="#fff" stroke="#94a3b8" stroke-width="1.5"/>"##));
    for window in &world.windows {
        svg.push_str(&format!(r##"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="#dbe4ef" stroke="#64748b" stroke-width="1"/>"##, ox + (window.rect.min.x - world.screen.min.x)*scale, oy + (window.rect.min.y - world.screen.min.y)*scale, window.rect.width()*scale, window.rect.height()*scale));
    }
    if route.len() >= 2 {
        let points = route
            .iter()
            .map(|point| {
                let p = tx(*point);
                format!("{:.2},{:.2}", p.x, p.y)
            })
            .collect::<Vec<_>>()
            .join(" ");
        svg.push_str(&format!(r##"<polyline points="{}" fill="none" stroke="#e76f00" stroke-width="3" stroke-linejoin="round"/>"##, points));
    }
    for frame in frames {
        let p = tx(frame.body.pos);
        let (stroke, radius) = if frame.violation {
            ("#dc2626", 8.0)
        } else if frame.surface_switch {
            ("#7e22ce", 8.0)
        } else {
            ("#1d4ed8", 3.5)
        };
        let dash = if frame.surface_switch && !frame.violation {
            r#" stroke-dasharray="5 3""#
        } else {
            ""
        };
        svg.push_str(&format!(r##"<circle{dash} cx="{:.2}" cy="{:.2}" r="{radius:.1}" fill="none" stroke="{stroke}" stroke-width="2.5"/>"##, p.x, p.y));
        let heading_end = tx(frame.body.pos + Vec2::from_angle(frame.body.heading) * 24.0);
        svg.push_str(&format!(r##"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="#1d3557" stroke-width="1.5"/>"##, p.x, p.y, heading_end.x, heading_end.y));
    }
    svg.push_str(&format!(r##"<text x="20" y="248" font-family="{}" font-size="14" fill="#172b45">Trajetória · azul = quadro · roxo tracejado = troca · vermelho = violação</text>"##, FONT));

    let count = frames.len().max(1);
    let gap = 10.0;
    let card_w = (width - 40.0 - gap * (count.saturating_sub(1) as f64)) / count as f64;
    for (index, frame) in frames.iter().enumerate() {
        let x = 20.0 + index as f64 * (card_w + gap);
        let y = 270.0;
        let dash = if frame.surface_switch && !frame.violation {
            r#" stroke-dasharray="5 3""#
        } else {
            ""
        };
        let stroke = if frame.violation {
            "#dc2626"
        } else if frame.surface_switch {
            "#7e22ce"
        } else {
            "#cbd5e1"
        };
        svg.push_str(&format!(r##"<rect{dash} x="{x:.2}" y="{y:.2}" width="{card_w:.2}" height="142" rx="8" fill="#fff" stroke="{stroke}" stroke-width="2"/>"##));
        let cx = x + card_w * 0.5;
        let cy = y + 72.0;
        // As poses são desenhadas no referencial local do corpo, mantendo a
        // orientação relativa e as oito articulações reais registradas no tick.
        let local = |point: Vec2| (point - frame.body.pos).rotate(-frame.body.heading);
        let reference_diameter = body.map_or(540.0, |drawing| drawing.reference_diameter);
        let card_scale = ((card_w - 20.0) / reference_diameter).min(88.0 / reference_diameter);
        let to_card = |point: Vec2| Vec2::new(cx + point.x * card_scale, cy + point.y * card_scale);
        for leg in &frame.legs {
            let hip = to_card(local(leg.hip));
            let joint = to_card(local(leg.joint));
            let foot = to_card(local(leg.foot));
            let color = if leg.stance { "#2a9d8f" } else { "#b77906" };
            svg.push_str(&format!(r##"<path d="M {:.2} {:.2} L {:.2} {:.2} L {:.2} {:.2}" fill="none" stroke="{}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/><circle cx="{:.2}" cy="{:.2}" r="2.5" fill="#475569"/><circle cx="{:.2}" cy="{:.2}" r="2.8" fill="{}"/>"##, hip.x, hip.y, joint.x, joint.y, foot.x, foot.y, color, joint.x, joint.y, foot.x, foot.y, color));
        }
        if let Some(drawing) = body {
            for polygon in drawing.parts {
                let coords = polygon
                    .iter()
                    .map(|p| {
                        let q = to_card(*p);
                        format!("{:.2},{:.2}", q.x, q.y)
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                svg.push_str(&format!(r##"<polygon points="{coords}" fill="#475569" stroke="#1e293b" stroke-width="1.2"/>"##));
            }
            svg.push_str(&format!(r##"<line x1="{cx:.2}" y1="{cy:.2}" x2="{:.2}" y2="{cy:.2}" stroke="#fff" stroke-width="1.8"/>"##, cx + drawing.reference_diameter * (28.0/540.0) * card_scale));
        } else {
            svg.push_str(&format!(r##"<ellipse cx="{cx:.2}" cy="{cy:.2}" rx="{:.2}" ry="{:.2}" fill="#475569" stroke="#1e293b" stroke-width="1.2"/><line x1="{cx:.2}" y1="{cy:.2}" x2="{:.2}" y2="{cy:.2}" stroke="#fff" stroke-width="1.8"/>"##, 110.0 * card_scale, 50.0 * card_scale, cx + 28.0 * card_scale));
        }
        svg.push_str(&format!(r##"<text x="{cx:.2}" y="{:.2}" text-anchor="middle" font-family="{}" font-size="10" fill="#334155">tick {} · {}</text>"##, y + 132.0, FONT, frame.tick, if frame.violation { "violação" } else if frame.surface_switch { "troca" } else { "marcha" }));
    }
    svg.push_str("</svg>");
    svg
}

const CONTACT_LEGEND: &str = r##"<g aria-label="Legenda"><circle cx="30" cy="55" r="5" fill="#1d4ed8"/><text x="42" y="60">Quadro</text><circle cx="145" cy="55" r="7" fill="none" stroke="#7e22ce" stroke-width="2" stroke-dasharray="5 3"/><text x="158" y="60">Troca de suporte</text><circle cx="345" cy="55" r="7" fill="none" stroke="#dc2626" stroke-width="2"/><text x="358" y="60">Violação</text></g>"##;

#[must_use]
pub fn render_contact_sheet(items: &[ScenarioRender<'_>], width: f64) -> String {
    let columns = 2usize;
    let card_w = (width - 60.0) / columns as f64;
    let card_h = 365.0;
    let rows = items.len().div_ceil(columns);
    let height = 80.0 + rows as f64 * (card_h + 12.0);
    let mut svg = header(width, height);
    svg.push_str(&format!(r##"<rect width="{width:.2}" height="{height:.2}" fill="#eef2f7"/><text x="24" y="32" font-family="{}" font-size="22" font-weight="700" fill="#172b45">Estágio 3 · contact sheet de cenários</text>"##, FONT));
    svg.push_str(CONTACT_LEGEND);
    for (index, item) in items.iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        let x = 20.0 + column as f64 * (card_w + 20.0);
        let y = 78.0 + row as f64 * (card_h + 12.0);
        svg.push_str(&format!(r##"<rect x="{x:.2}" y="{y:.2}" width="{card_w:.2}" height="{card_h:.2}" rx="10" fill="#fff" stroke="#cbd5e1" stroke-width="1.5"/><text x="{:.2}" y="{:.2}" font-family="{}" font-size="15" font-weight="700" fill="#1e293b">{}</text>"##,
            x + 12.0, y + 22.0, FONT, escape_xml(item.name)));
        let pad = 10.0;
        let gap = 8.0;
        let view_w = (card_w - 2.0 * pad - gap) / 2.0;
        let map_h = 158.0;
        let nav_h = 104.0;
        let strip_h = 104.0;
        let top_y = y + 34.0;
        let bottom_y = top_y + map_h + gap;
        svg.push_str(&embed_svg_thumbnail(
            item.world_map_svg,
            x + pad,
            top_y,
            view_w,
            map_h,
        ));
        svg.push_str(&embed_svg_thumbnail(
            item.path_overlay_svg,
            x + pad + view_w + gap,
            top_y,
            view_w,
            map_h,
        ));
        svg.push_str(&embed_svg_thumbnail(
            item.nav_plots_svg,
            x + pad,
            bottom_y,
            view_w,
            nav_h,
        ));
        svg.push_str(&embed_svg_thumbnail(
            item.frame_strip_svg,
            x + pad + view_w + gap,
            bottom_y,
            view_w,
            strip_h,
        ));
        svg.push_str(&format!(r##"<text x="{:.2}" y="{:.2}" font-family="{}" font-size="10" fill="#64748b">Mapa · rota · controle · quadros</text>"##, x + 12.0, y + card_h - 8.0, FONT));
    }
    svg.push_str("</svg>");
    svg
}

fn embed_svg_thumbnail(source: &str, x: f64, y: f64, width: f64, height: f64) -> String {
    let Some(inner_start) = source.find('>').map(|index| index + 1) else {
        return String::new();
    };
    let Some(inner_end) = source.rfind("</svg>") else {
        return String::new();
    };
    if inner_end <= inner_start {
        return String::new();
    }
    let (view_width, view_height) = svg_viewbox_size(source).unwrap_or((width, height));
    format!(
        r##"<rect x="{x:.2}" y="{y:.2}" width="{width:.2}" height="{height:.2}" fill="#fff" stroke="#d7dee8"/><svg x="{x:.2}" y="{y:.2}" width="{width:.2}" height="{height:.2}" viewBox="0 0 {view_width:.2} {view_height:.2}" preserveAspectRatio="xMidYMid meet">{}</svg>"##,
        &source[inner_start..inner_end],
    )
}

fn svg_viewbox_size(source: &str) -> Option<(f64, f64)> {
    let marker = "viewBox=\"";
    let start = source.find(marker)? + marker.len();
    let end = source[start..].find('"')? + start;
    let values = source[start..end]
        .split_whitespace()
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if values.len() == 4
        && values[2].is_finite()
        && values[3].is_finite()
        && values[2] > 0.0
        && values[3] > 0.0
    {
        Some((values[2], values[3]))
    } else {
        None
    }
}

fn render_rail(svg: &mut String, rail: &Rail, origin: Vec2) {
    let color = match &rail.surface {
        crate::world::SurfaceRef::Screen => "#264653",
        crate::world::SurfaceRef::Window(_) => "#2a9d8f",
    };
    for interval in &rail.visible {
        let points = rail_interval_points(rail, interval.start, interval.end);
        let coords = points
            .iter()
            .map(|point| format!("{:.2},{:.2}", point.x - origin.x, point.y - origin.y))
            .collect::<Vec<_>>()
            .join(" ");
        svg.push_str(&format!(r##"<polyline points="{}" fill="none" stroke="{}" stroke-width="4" stroke-linecap="round"/>"##, coords, color));
    }
    // Trechos ocultos e fora da zona segura são tracejados para evidenciar lacunas.
    let mut cursor = 0.0;
    for interval in &rail.visible {
        if interval.start > cursor + 1e-6 {
            let points = rail_interval_points(rail, cursor, interval.start);
            let coords = points
                .iter()
                .map(|point| format!("{:.2},{:.2}", point.x - origin.x, point.y - origin.y))
                .collect::<Vec<_>>()
                .join(" ");
            svg.push_str(&format!(r##"<polyline points="{}" fill="none" stroke="{}" stroke-width="3" stroke-dasharray="7 6" opacity="0.55"/>"##, coords, color));
        }
        cursor = interval.end;
    }
    if cursor < rail.total_length - 1e-6 {
        let points = rail_interval_points(rail, cursor, rail.total_length);
        let coords = points
            .iter()
            .map(|point| format!("{:.2},{:.2}", point.x - origin.x, point.y - origin.y))
            .collect::<Vec<_>>()
            .join(" ");
        svg.push_str(&format!(r##"<polyline points="{}" fill="none" stroke="{}" stroke-width="3" stroke-dasharray="7 6" opacity="0.55"/>"##, coords, color));
    }
}

fn rail_interval_points(rail: &Rail, start: f64, end: f64) -> Vec<Vec2> {
    let mut points = vec![rail.point_at(start)];
    for s in rail.vertex_s() {
        if s > start + 1e-9 && s < end - 1e-9 {
            points.push(rail.point_at(s));
        }
    }
    points.push(rail.point_at(end));
    points
}

fn header(width: f64, height: f64) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.2} {height:.2}">"##
    )
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;
    use crate::world::{Window, WorldConfig};

    #[test]
    fn world_map_offsets_nonzero_screen_origin() {
        let screen = Rect::new(Vec2::new(100.0, 200.0), Vec2::new(1100.0, 1000.0)).expect("screen");
        let window = Window {
            id: "w".into(),
            rect: Rect::new(Vec2::new(400.0, 500.0), Vec2::new(700.0, 800.0)).expect("window"),
            z: 1,
        };
        let world = World::build(
            WorldConfig {
                screen,
                windows: vec![window],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            100.0,
        )
        .expect("world");
        let svg = render_world_map(&world, None, None);
        assert!(svg.contains("<rect x=\"300.00\" y=\"300.00\" width=\"300.00\" height=\"300.00\""));
    }
}
