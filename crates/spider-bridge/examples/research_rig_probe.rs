//! Static evidence only: actual seven-segment coordinates, common L scale.
use spider_bridge::{
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::vec3::Vec3;
use std::{fmt::Write as _, fs, path::Path};

fn svg(rig: &ResearchRig, extent: f64) -> Result<String, String> {
    let w = extent * 2.0;
    let mut out = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='{} {} {w} {w}'>\
        <rect x='{}' y='{}' width='{w}' height='{w}' fill='#f7f7f4'/>",
        -extent, -extent, -extent, -extent
    );
    for leg in &rig.frame.legs {
        let g = leg.geometry.as_ref().map_err(|_| "missing geometry")?;
        for (i, s) in g.joints.windows(2).enumerate() {
            write!(out, "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='#334155' stroke-width='{}' stroke-linecap='round'/>",
                s[0].x, s[0].y, s[1].x, s[1].y, 2.0 * leg.anatomy.radii[i])
                .map_err(|e| e.to_string())?;
        }
        write!(
            out,
            "<circle cx='{}' cy='{}' r='2' fill='#0d9488'/>",
            leg.target.x, leg.target.y
        )
        .map_err(|e| e.to_string())?;
    }
    for (e, fill) in [(rig.abdomen, "#7c5546"), (rig.prosoma, "#4b5563")] {
        write!(
            out,
            "<ellipse cx='{}' cy='{}' rx='{}' ry='{}' fill='{fill}' fill-opacity='.85'/>",
            e.center.x, e.center.y, e.radii.x, e.radii.y
        )
        .map_err(|e| e.to_string())?;
    }
    write!(
        out,
        "<circle cx='{}' cy='{}' r='3' fill='#d97706'/>",
        rig.com.x, rig.com.y
    )
    .map_err(|e| e.to_string())?;
    write!(
        out,
        "<text x='{}' y='{}' font-size='14' font-family='sans-serif' fill='#111827'>{}</text>\
         <line x1='{}' y1='{}' x2='{}' y2='{}' stroke='#111827' stroke-width='2'/>\
         <text x='{}' y='{}' font-size='12'>L = 164 u</text></svg>",
        -extent + 10.0,
        -extent + 22.0,
        rig.scientific_name,
        -extent + 10.0,
        extent - 26.0,
        -extent + 10.0 + REFERENCE_L,
        extent - 26.0,
        -extent + 10.0,
        extent - 10.0
    )
    .map_err(|e| e.to_string())?;
    Ok(out)
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 2 {
        return Err("usage: research_rig_probe OUT".into());
    }
    let out = Path::new(&args[1]);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let generic = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?;
    let mut rigs = Vec::new();
    for name in [
        "phidippus_regius",
        "trochosa_ruricola",
        "latrodectus_occidentalis",
    ] {
        let m = Morphology::load(&root.join(format!("species/morphology/{name}.ron")))?;
        let model = RigModel::load(&root.join(format!("species/rigs/{name}.ron")))?;
        let rig = ResearchRig::build(&m, &model, REFERENCE_L, limits)?;
        rig.planar_probe(&generic)?;
        rigs.push((name, rig));
    }
    let extent = rigs
        .iter()
        .map(|(_, r)| r.r_max.max(r.body_extent))
        .fold(0.0, f64::max)
        .ceil()
        + 40.0;
    let mut csv = String::from("species,body_length_u,r_max,body_extent,height,min_reach,min_capsule_gap,min_body_gap,min_body_floor,min_support_gap,min_four_support_gap\n");
    let mut html = String::from("<!doctype html><html lang='pt-BR'><meta charset='utf-8'><title>H2.1b — rigs</title><style>body{font:16px system-ui;margin:24px;background:#f7f7f4;color:#18202a}main{display:grid;grid-template-columns:repeat(auto-fit,minmax(280px,1fr));gap:12px}img{width:100%;border:1px solid #bbb}</style><h1>Rigs — postura neutra</h1><p>Mesma escala L=164 u. Juntas do IK real; contornos hipotéticos. Ponto laranja: COM aproximado. Não é certificação dinâmica.</p><main>");
    for (name, rig) in rigs {
        let e = &rig.evidence;
        writeln!(
            csv,
            "{name},{},{},{},{},{},{},{},{},{},{}",
            rig.body_length_u,
            rig.r_max,
            rig.body_extent,
            rig.height,
            e.min_reach,
            e.min_capsule_gap,
            e.min_body_gap,
            e.min_body_floor,
            e.min_support_gap,
            e.min_four_support_gap
        )
        .map_err(|e| e.to_string())?;
        fs::write(out.join(format!("{name}.svg")), svg(&rig, extent)?)
            .map_err(|e| e.to_string())?;
        let mut joints = String::from("leg,joint,x,y,z\n");
        for leg in &rig.frame.legs {
            let g = leg.geometry.as_ref().map_err(|_| "missing geometry")?;
            for (i, Vec3 { x, y, z }) in g.joints.iter().copied().enumerate() {
                writeln!(joints, "{},{i},{x},{y},{z}", leg.name).map_err(|e| e.to_string())?;
            }
        }
        fs::write(out.join(format!("{name}-joints.csv")), joints).map_err(|e| e.to_string())?;
        write!(html,"<section><h2>{}</h2><img src='{name}.svg' alt='Postura neutra'><p>Alcance conservador: {:.2} u · folga entre cápsulas: {:.2} u</p></section>",rig.scientific_name,rig.r_max,e.min_capsule_gap).map_err(|e|e.to_string())?;
    }
    html.push_str("</main></html>");
    fs::write(out.join("rigs.html"), html).map_err(|e| e.to_string())?;
    fs::write(out.join("rig-summary.csv"), csv).map_err(|e| e.to_string())?;
    Ok(())
}
