//! Contact sheet: uma grade de cenas com legenda, em um único SVG.
use crate::scene::Scene;
use crate::svg::{num, scene_svg, C_TEXT, FONT};
use std::fmt::Write;

const CELL: f64 = 240.0;
const PAD: f64 = 8.0;
const CAP_LINE: f64 = 15.0;
const CAP_LINES: f64 = 3.0;

/// SVG com `scenes` em `cols` colunas. Bordas vermelhas em células com violação.
#[must_use]
pub fn render_sheet(scenes: &[Scene], cols: usize) -> String {
    let cols = cols.max(1);
    let rows = scenes.len().div_ceil(cols).max(1);
    let cw = CELL + PAD * 2.0;
    let ch = CELL + PAD * 2.0 + CAP_LINE * CAP_LINES;
    let (w, h) = (cw * cols as f64, ch * rows as f64);
    let mut o = String::new();
    let _ = write!(
        o,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{0}\" height=\"{1}\" viewBox=\"0 0 {0} {1}\">\n<rect width=\"{0}\" height=\"{1}\" fill=\"#ffffff\"/>\n",
        num(w),
        num(h)
    );
    for (i, s) in scenes.iter().enumerate() {
        let (c, r) = ((i % cols) as f64, (i / cols) as f64);
        let (x, y) = (c * cw + PAD, r * ch + PAD);
        let bad = s.chains.iter().any(|c| !c.violations.is_empty());
        let _ = writeln!(
            o,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"/>",
            num(x - 1.0),
            num(y - 1.0),
            num(CELL + 2.0),
            num(CELL + 2.0),
            if bad { "#e01e1e" } else { "#bbbbbb" },
            if bad { "3" } else { "1" }
        );
        o.push_str(&scene_svg(s, x, y, CELL));
        for (k, l) in s.caption.iter().take(CAP_LINES as usize).enumerate() {
            let weight = if k == 0 { " font-weight=\"bold\"" } else { "" };
            let _ = writeln!(
                o,
                "<text x=\"{}\" y=\"{}\" font-size=\"12\" fill=\"{C_TEXT}\" font-family=\"{FONT}\"{weight}>{}</text>",
                num(x),
                num(y + CELL + 14.0 + CAP_LINE * k as f64),
                l.replace('&', "&amp;").replace('<', "&lt;")
            );
        }
    }
    o.push_str("</svg>\n");
    o
}
