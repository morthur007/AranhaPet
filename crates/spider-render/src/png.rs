//! SVG -> PNG via resvg (feature `png`). É o que humanos e a IA realmente veem.
use resvg::{tiny_skia, usvg};

/// Renderiza `svg` em PNG com fator de escala `scale` (1.0 = tamanho do SVG).
///
/// # Errors
/// Texto com o motivo se o SVG for inválido ou a imagem ficar grande demais.
pub fn svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    let mut opt = usvg::Options::default();
    opt.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| format!("svg inválido: {e}"))?;
    let size = tree.size();
    let w = (size.width() * scale).ceil() as u32;
    let h = (size.height() * scale).ceil() as u32;
    let mut pix = tiny_skia::Pixmap::new(w, h).ok_or("dimensões inválidas")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pix.as_mut(),
    );
    pix.encode_png().map_err(|e| format!("png: {e}"))
}
