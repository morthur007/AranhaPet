//! SVG determinístico (texto puro, sem dependências). Números com 2 casas decimais.
use crate::scene::{Chain, Scene};
use spider_core::invariants::Locus;
use spider_core::Vec2;
use std::fmt::Write;

// Cores fixas por camada (ver SPEC).
pub const C_BG: &str = "#fafafa";
pub const C_GRID: &str = "#e6e6e6";
pub const C_GRID_MAJOR: &str = "#cccccc";
pub const C_RULER: &str = "#8a8a8a";
pub const C_SURFACE: &str = "#6b4f2a";
pub const C_RING_MAX: &str = "#4a86c5";
pub const C_RING_MIN: &str = "#c58a4a";
pub const C_GHOST: &str = "#b5b5b5";
pub const C_BONE: &str = "#1f3a5f";
pub const C_JOINT_FILL: &str = "#ffffff";
pub const C_ROOT: &str = "#2e8b57";
pub const C_TARGET: &str = "#d9822b";
pub const C_VIOLATION: &str = "#e01e1e";
pub const C_TEXT: &str = "#222222";
pub const FONT: &str = "DejaVu Sans, Verdana, sans-serif";

/// Número com 2 casas, sem zeros à direita e sem "-0".
#[must_use]
pub fn num(x: f64) -> String {
    let mut s = format!("{x:.2}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".to_string();
    }
    s
}

/// Passo "bonito" (1, 2, 5 × 10^k) para ~8 divisões em `side`.
#[must_use]
pub fn nice_step(side: f64) -> f64 {
    let raw = (side / 8.0).max(1e-9);
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let m = if norm < 1.5 {
        1.0
    } else if norm < 3.5 {
        2.0
    } else if norm < 7.5 {
        5.0
    } else {
        10.0
    };
    m * mag
}

/// Quadrado de visão (cx, cy, lado) que contém tudo o que a cena desenha, com 12% de folga.
#[must_use]
pub fn view_of(scene: &Scene) -> (f64, f64, f64) {
    let mut pts: Vec<Vec2> = Vec::new();
    for c in &scene.chains {
        pts.extend(&c.points);
    }
    if let Some(g) = &scene.ghost {
        pts.extend(g);
    }
    pts.extend(&scene.targets);
    for s in &scene.surfaces {
        pts.extend(s);
    }
    for r in &scene.rings {
        pts.push(Vec2::new(r.center.x - r.r_max, r.center.y - r.r_max));
        pts.push(Vec2::new(r.center.x + r.r_max, r.center.y + r.r_max));
    }
    if pts.is_empty() {
        return (0.0, 0.0, 100.0);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let side = ((x1 - x0).max(y1 - y0) * 1.24).max(1.0);
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0, side)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn polyline(pts: &[Vec2]) -> String {
    pts.iter()
        .map(|p| format!("{},{}", num(p.x), num(p.y)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn bone_is_bad(chain: &Chain, i: usize) -> bool {
    chain.violations.iter().any(|v| match v.locus {
        Locus::Bone(b) => b == i,
        Locus::Whole => true,
        Locus::Point(_) => false,
    })
}

fn point_is_bad(chain: &Chain, i: usize) -> bool {
    chain.violations.iter().any(|v| match v.locus {
        Locus::Point(p) => p == i,
        Locus::Bone(b) => b == i || b + 1 == i,
        Locus::Whole => true,
    })
}

/// `<svg>` aninhado (posição e tamanho em px) com todas as camadas da cena.
#[must_use]
pub fn scene_svg(scene: &Scene, x: f64, y: f64, size: f64) -> String {
    let (cx, cy, side) = view_of(scene);
    let (vx, vy) = (cx - side / 2.0, cy - side / 2.0);
    let fs = side * 0.026;
    let mut o = String::new();
    let _ = writeln!(
        o,
        "<svg x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">",
        num(x),
        num(y),
        num(size),
        num(size),
        num(vx),
        num(vy),
        num(side),
        num(side)
    );

    // Camada 1: fundo + grade + régua em pixels.
    let _ = writeln!(o, "<g id=\"layer-grid\">");
    let _ = writeln!(
        o,
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{C_BG}\"/>",
        num(vx),
        num(vy),
        num(side),
        num(side)
    );
    let step = nice_step(side);
    let sw = side * 0.002;
    let mut gx = (vx / step).ceil();
    while gx * step <= vx + side {
        let xx = gx * step;
        let major = (gx as i64) % 5 == 0;
        let col = if major { C_GRID_MAJOR } else { C_GRID };
        let _ = writeln!(
            o,
            "<line x1=\"{0}\" y1=\"{1}\" x2=\"{0}\" y2=\"{2}\" stroke=\"{col}\" stroke-width=\"{3}\"/>",
            num(xx),
            num(vy),
            num(vy + side),
            num(sw)
        );
        let _ = writeln!(
            o,
            "<text x=\"{}\" y=\"{}\" font-size=\"{}\" fill=\"{C_RULER}\" font-family=\"{FONT}\">{}</text>",
            num(xx + fs * 0.2),
            num(vy + fs * 1.1),
            num(fs),
            num(xx)
        );
        gx += 1.0;
    }
    let mut gy = (vy / step).ceil();
    while gy * step <= vy + side {
        let yy = gy * step;
        let major = (gy as i64) % 5 == 0;
        let col = if major { C_GRID_MAJOR } else { C_GRID };
        let _ = writeln!(
            o,
            "<line x1=\"{1}\" y1=\"{0}\" x2=\"{2}\" y2=\"{0}\" stroke=\"{col}\" stroke-width=\"{3}\"/>",
            num(yy),
            num(vx),
            num(vx + side),
            num(sw)
        );
        let _ = writeln!(
            o,
            "<text x=\"{}\" y=\"{}\" font-size=\"{}\" fill=\"{C_RULER}\" font-family=\"{FONT}\">{}</text>",
            num(vx + fs * 0.2),
            num(yy - fs * 0.2),
            num(fs),
            num(yy)
        );
        gy += 1.0;
    }
    let _ = writeln!(o, "</g>");

    // Camada 2: superfícies.
    let _ = writeln!(o, "<g id=\"layer-surfaces\">");
    for s in &scene.surfaces {
        let _ = writeln!(
            o,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{C_SURFACE}\" stroke-width=\"{}\" stroke-linejoin=\"round\"/>",
            polyline(s),
            num(side * 0.008)
        );
    }
    let _ = writeln!(o, "</g>");

    // Camada 3: anéis de alcance (máximo e mínimo, tracejados).
    let dash = format!("{} {}", num(side * 0.02), num(side * 0.012));
    let _ = writeln!(o, "<g id=\"layer-rings\">");
    for r in &scene.rings {
        let _ = writeln!(
            o,
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"{C_RING_MAX}\" stroke-width=\"{}\" stroke-dasharray=\"{dash}\"/>",
            num(r.center.x),
            num(r.center.y),
            num(r.r_max),
            num(side * 0.003)
        );
        if r.r_min > 0.0 {
            let _ = writeln!(
                o,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"{C_RING_MIN}\" stroke-width=\"{}\" stroke-dasharray=\"{dash}\"/>",
                num(r.center.x),
                num(r.center.y),
                num(r.r_min),
                num(side * 0.003)
            );
        }
    }
    let _ = writeln!(o, "</g>");

    // Camada 4: cadeia inicial (fantasma).
    let _ = writeln!(o, "<g id=\"layer-ghost\">");
    if let Some(g) = &scene.ghost {
        let _ = writeln!(
            o,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{C_GHOST}\" stroke-width=\"{}\" stroke-dasharray=\"{}\" stroke-linecap=\"round\"/>",
            polyline(g),
            num(side * 0.006),
            num(side * 0.012)
        );
    }
    let _ = writeln!(o, "</g>");

    // Camada 5: ossos (grossos), vermelhos se violarem.
    let _ = writeln!(o, "<g id=\"layer-bones\">");
    for c in &scene.chains {
        for i in 0..c.points.len().saturating_sub(1) {
            let col = if bone_is_bad(c, i) {
                C_VIOLATION
            } else {
                C_BONE
            };
            let _ = writeln!(
                o,
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{col}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>",
                num(c.points[i].x),
                num(c.points[i].y),
                num(c.points[i + 1].x),
                num(c.points[i + 1].y),
                num(side * 0.014)
            );
        }
    }
    let _ = writeln!(o, "</g>");

    // Camada 6: juntas (círculos) e raiz destacada.
    let _ = writeln!(o, "<g id=\"layer-joints\">");
    for c in &scene.chains {
        for (i, p) in c.points.iter().enumerate().skip(1) {
            let col = if point_is_bad(c, i) {
                C_VIOLATION
            } else {
                C_BONE
            };
            let _ = writeln!(
                o,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{C_JOINT_FILL}\" stroke=\"{col}\" stroke-width=\"{}\"/>",
                num(p.x),
                num(p.y),
                num(side * 0.014),
                num(side * 0.006)
            );
        }
        if let Some(r) = c.points.first() {
            let col = if point_is_bad(c, 0) {
                C_VIOLATION
            } else {
                C_ROOT
            };
            let _ = writeln!(
                o,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{col}\" stroke=\"{C_BONE}\" stroke-width=\"{}\"/>",
                num(r.x),
                num(r.y),
                num(side * 0.02),
                num(side * 0.004)
            );
        }
    }
    let _ = writeln!(o, "</g>");

    // Camada 7: alvo (cruz).
    let _ = writeln!(o, "<g id=\"layer-targets\">");
    for t in &scene.targets {
        let k = side * 0.03;
        let _ = writeln!(
            o,
            "<path d=\"M{} {} L{} {} M{} {} L{} {}\" stroke=\"{C_TARGET}\" stroke-width=\"{}\" stroke-linecap=\"round\" fill=\"none\"/>",
            num(t.x - k),
            num(t.y),
            num(t.x + k),
            num(t.y),
            num(t.x),
            num(t.y - k),
            num(t.x),
            num(t.y + k),
            num(side * 0.007)
        );
    }
    let _ = writeln!(o, "</g>");

    // Camada 8: texto das violações, em vermelho, no rodapé da vista.
    let _ = writeln!(o, "<g id=\"layer-violations\">");
    let mut line = 0.0;
    for c in &scene.chains {
        for viol in &c.violations {
            let _ = writeln!(
                o,
                "<text x=\"{}\" y=\"{}\" font-size=\"{}\" fill=\"{C_VIOLATION}\" font-family=\"{FONT}\" font-weight=\"bold\">{}</text>",
                num(vx + fs * 0.4),
                num(vy + side - fs * (0.6 + line * 1.3)),
                num(fs * 1.1),
                esc(&viol.to_string())
            );
            line += 1.0;
        }
    }
    let _ = writeln!(o, "</g>");
    o.push_str("</svg>\n");
    o
}

/// SVG completo de uma cena: vista quadrada de 640 px + legenda.
#[must_use]
pub fn render_scene(scene: &Scene) -> String {
    let size = 640.0;
    let line_h = 22.0;
    let h = size + 12.0 + line_h * scene.caption.len() as f64;
    let mut o = String::new();
    let _ = write!(
        o,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{0}\" height=\"{1}\" viewBox=\"0 0 {0} {1}\">\n<rect width=\"{0}\" height=\"{1}\" fill=\"#ffffff\"/>\n",
        num(size),
        num(h)
    );
    o.push_str(&scene_svg(scene, 0.0, 0.0, size));
    for (i, l) in scene.caption.iter().enumerate() {
        let _ = writeln!(
            o,
            "<text x=\"8\" y=\"{}\" font-size=\"16\" fill=\"{C_TEXT}\" font-family=\"{FONT}\">{}</text>",
            num(size + 12.0 + line_h * (i as f64 + 0.8)),
            esc(l)
        );
    }
    o.push_str("</svg>\n");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn num_formatting() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.5), "1.5");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(1.005_f64.max(1.006)), "1.01");
        assert_eq!(num(100.0), "100");
    }

    #[test]
    fn nice_steps() {
        assert!((nice_step(800.0) - 100.0).abs() < 1e-9);
        assert!((nice_step(160.0) - 20.0).abs() < 1e-9);
        assert!((nice_step(40.0) - 5.0).abs() < 1e-9);
    }
}
