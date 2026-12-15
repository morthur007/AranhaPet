//! Platform-independent RGBA sprites driven by the existing spatial rig.
//! No physics state is mutated. All dimensions are in canonical rig units.
use resvg::tiny_skia::{FilterQuality, IntRect, Pixmap, PixmapPaint, Transform};
use serde::Deserialize;
use spider_core::{
    biomechanics::{BodyPose3D, Frame3D},
    vec3::Vec3,
};
use std::{collections::BTreeMap, fs, path::Path};

const SEGMENTS: [&str; 7] = [
    "coxa",
    "trochanter",
    "femur",
    "patella",
    "tibia",
    "metatarsus",
    "tarsus",
];
const MAX_SURFACE: i32 = 8192;

#[derive(Debug, Deserialize)]
struct Manifest {
    version: u32,
    id: String,
    sprites: Vec<Meta>,
}
#[derive(Debug, Deserialize)]
struct Meta {
    id: String,
    rect: [u32; 4],
    proximal: [f64; 2],
    distal: [f64; 2],
    core: [u32; 4],
    reference_width: f64,
}
struct Sprite {
    meta: Meta,
    white: Pixmap,
    yellow: Option<Pixmap>,
    current: Option<Pixmap>,
}
impl Sprite {
    fn image(&self) -> &Pixmap {
        self.current.as_ref().unwrap_or(&self.white)
    }
}
/// The same assets are loaded on every operating system. No per-OS calibration.
pub struct SpriteAtlas {
    id: String,
    sprites: BTreeMap<String, Sprite>,
    pigment: u8,
}
impl SpriteAtlas {
    /// Load the compiled directory, checking every sprite rectangle and anchor.
    /// # Errors
    /// Missing/invalid files, duplicate IDs or invalid metadata.
    pub fn load(directory: &Path) -> Result<Self, String> {
        let read = |name: &str| {
            fs::read(directory.join(name))
                .map_err(|e| format!("{}: {e}", directory.join(name).display()))
        };
        let manifest: Manifest =
            ron::de::from_bytes(&read("sprites.ron")?).map_err(|e| e.to_string())?;
        if manifest.version != 1 {
            return Err("unsupported sprite metadata version".into());
        }
        let atlas = Pixmap::decode_png(&read("atlas.png")?).map_err(|e| e.to_string())?;
        let yellow = if manifest.id == "misumena_vatia" {
            let img = Pixmap::decode_png(&read("yellow.png")?).map_err(|e| e.to_string())?;
            if img.width() != atlas.width()
                || img.height() != atlas.height()
                || !img
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(atlas.data().as_chunks::<4>().0.iter())
                    .all(|(a, b)| a[3] == b[3])
            {
                return Err("pigmentation geometry/alpha mismatch".into());
            }
            Some(img)
        } else {
            None
        };
        let mut sprites = BTreeMap::new();
        for meta in manifest.sprites {
            let [x, y, w, h] = meta.rect;
            let [cx, cy, cw, ch] = meta.core;
            if w == 0
                || h == 0
                || cw == 0
                || ch == 0
                || x.checked_add(w).is_none_or(|v| v > atlas.width())
                || y.checked_add(h).is_none_or(|v| v > atlas.height())
                || cx.checked_add(cw).is_none_or(|v| v > w)
                || cy.checked_add(ch).is_none_or(|v| v > h)
                || !meta.reference_width.is_finite()
                || meta.reference_width <= 0.0
                || ![meta.proximal, meta.distal].iter().all(|p| {
                    p[0].is_finite()
                        && p[1].is_finite()
                        && p[0] >= 0.0
                        && p[0] < f64::from(w)
                        && p[1] >= 0.0
                        && p[1] < f64::from(h)
                })
            {
                return Err(format!("invalid sprite {}", meta.id));
            }
            let rect = IntRect::from_xywh(
                i32::try_from(x).map_err(|e| e.to_string())?,
                i32::try_from(y).map_err(|e| e.to_string())?,
                w,
                h,
            )
            .ok_or("invalid rect")?;
            let white = atlas.clone_rect(rect).ok_or("invalid crop")?;
            let y = yellow.as_ref().and_then(|p| p.clone_rect(rect));
            if sprites
                .insert(
                    meta.id.clone(),
                    Sprite {
                        meta,
                        white,
                        yellow: y,
                        current: None,
                    },
                )
                .is_some()
            {
                return Err("duplicate sprite ID".into());
            }
        }
        let result = Self {
            id: manifest.id,
            sprites,
            pigment: 0,
        };
        if result.sprites.len() != 62 {
            return Err("expected 62 sprites".into());
        }
        for side in ['L', 'R'] {
            for pair in 1..=4 {
                for seg in SEGMENTS {
                    result.sprite(&format!("{side}{pair}.{seg}"))?;
                }
            }
            for pose in ["retracted", "extended"] {
                result.sprite(&format!("palp.{side}.{pose}"))?;
            }
        }
        result.sprite("prosoma")?;
        result.sprite("abdomen")?;
        Ok(result)
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    fn sprite(&self, id: &str) -> Result<&Sprite, String> {
        self.sprites
            .get(id)
            .ok_or_else(|| format!("missing sprite {id}"))
    }
    /// Quantized 64-step pigment cache. Interpolation of premultiplied pixels
    /// with identical alpha preserves edges, eyes and geometry.
    pub fn set_pigment(&mut self, pigment: f64) {
        if self.id != "misumena_vatia" || !pigment.is_finite() {
            return;
        }
        let level = (pigment.clamp(0.0, 1.0) * 64.0).round() as u8;
        if level == self.pigment {
            return;
        }
        self.pigment = level;
        for s in self.sprites.values_mut() {
            s.current = if level == 0 {
                None
            } else if let Some(y) = &s.yellow {
                let mut img = s.white.clone();
                let n = u16::from(level);
                for (v, b) in img.data_mut().iter_mut().zip(y.data()) {
                    *v = ((u16::from(*v) * (64 - n) + u16::from(*b) * n + 32) / 64) as u8;
                }
                Some(img)
            } else {
                None
            };
        }
    }
}

#[derive(Clone, Copy)]
pub struct BodyPart {
    pub center: Vec3,
    pub radii: Vec3,
}
#[derive(Clone, Copy)]
pub struct RenderStyle {
    pub pixels_per_unit: f64,
    /// Left/right independently; false selects the resting artwork.
    pub extended_palps: [bool; 2],
    /// Independent rotation relative to the forward direction, radians.
    pub palp_angles: [f64; 2],
    /// Optional cosmetic depth shear. [0,0] is true dorsal orthographic.
    pub z_shear: [f64; 2],
    /// Visual thickness only; collision radii deliberately remain unchanged.
    pub leg_width_multiplier: f64,
}
impl Default for RenderStyle {
    fn default() -> Self {
        Self {
            pixels_per_unit: 0.5,
            extended_palps: [false; 2],
            palp_angles: [0.0; 2],
            z_shear: [0.0; 2],
            leg_width_multiplier: 1.8,
        }
    }
}
/// Pixel origin in world screen coordinates, plus tightly bounded transparent image.
pub struct RenderFrame {
    pub origin: [i32; 2],
    pub pixmap: Pixmap,
    pub skipped_legs: usize,
}
#[derive(Clone, Copy, Debug)]
struct Affine {
    x: [f64; 2],
    y: [f64; 2],
    t: [f64; 2],
}
fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: [f64; 2], s: f64) -> [f64; 2] {
    [a[0] * s, a[1] * s]
}
fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}
impl Affine {
    fn anchor(x: [f64; 2], y: [f64; 2], pivot: [f64; 2], target: [f64; 2]) -> Self {
        Self {
            x,
            y,
            t: sub(target, add(mul(x, pivot[0]), mul(y, pivot[1]))),
        }
    }
    fn point(self, p: [f64; 2]) -> [f64; 2] {
        add(self.t, add(mul(self.x, p[0]), mul(self.y, p[1])))
    }
    fn transform(self, origin: [i32; 2]) -> Transform {
        Transform::from_row(
            self.x[0] as f32,
            self.x[1] as f32,
            self.y[0] as f32,
            self.y[1] as f32,
            (self.t[0] - f64::from(origin[0])) as f32,
            (self.t[1] - f64::from(origin[1])) as f32,
        )
    }
}
/// Maps BOTH anatomical joint anchors exactly, with independent transverse scale.
fn segment_transform(
    p: [f64; 2],
    q: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
    width_scale: f64,
) -> Option<Affine> {
    let s = sub(q, p);
    let d = sub(b, a);
    let sl = s[0].hypot(s[1]);
    let dl = d[0].hypot(d[1]);
    if sl < 1e-8 || dl < 1e-5 {
        return None;
    }
    let u = mul(s, 1.0 / sl);
    let v = [-u[1], u[0]];
    let along = mul(d, 1.0 / sl);
    let normal = mul([-d[1] / dl, d[0] / dl], width_scale);
    Some(Affine::anchor(
        add(mul(along, u[0]), mul(normal, v[0])),
        add(mul(along, u[1]), mul(normal, v[1])),
        p,
        a,
    ))
}
struct Draw<'a> {
    sprite: &'a Sprite,
    affine: Affine,
    depth: f64,
}
fn project(p: Vec3, style: RenderStyle) -> [f64; 2] {
    [
        (p.x + p.z * style.z_shear[0]) * style.pixels_per_unit,
        (p.y + p.z * style.z_shear[1]) * style.pixels_per_unit,
    ]
}
fn body_draw<'a>(
    sprite: &'a Sprite,
    body: BodyPose3D,
    part: BodyPart,
    abdomen: bool,
    style: RenderStyle,
) -> Draw<'a> {
    let local = |p: Vec3| {
        body.transform(
            part.center
                + if abdomen {
                    p.rotate(0.0, body.abdomen_pitch, body.abdomen_yaw)
                } else {
                    p
                },
        )
    };
    let c = local(Vec3::ZERO);
    let center = project(c, style);
    // Atlas body front is UP, while rig local forward is +X. The two
    // texture axes map to +Y and -X, including the existing pitch and roll.
    let x = mul(
        sub(
            project(local(Vec3::new(0.0, part.radii.y, 0.0)), style),
            center,
        ),
        2.0 / f64::from(sprite.meta.core[2]),
    );
    let y = mul(
        sub(
            project(local(Vec3::new(-part.radii.x, 0.0, 0.0)), style),
            center,
        ),
        2.0 / f64::from(sprite.meta.core[3]),
    );
    Draw {
        sprite,
        affine: Affine::anchor(x, y, sprite.meta.proximal, center),
        depth: c.z + part.radii.z * 0.5,
    }
}
/// Compose an actual Frame3D using its named legs and the rig body ellipsoids.
/// # Errors
/// Invalid render settings, invalid geometry or excessive output dimensions.
pub fn render_textured(
    atlas: &SpriteAtlas,
    frame: &Frame3D,
    prosoma: BodyPart,
    abdomen: BodyPart,
    style: RenderStyle,
) -> Result<RenderFrame, String> {
    if !style.pixels_per_unit.is_finite()
        || style.pixels_per_unit <= 0.0
        || !style.leg_width_multiplier.is_finite()
        || style.leg_width_multiplier <= 0.0
        || !style
            .z_shear
            .iter()
            .chain(&style.palp_angles)
            .all(|v| v.is_finite())
        || !frame.body.origin.is_finite()
        || ![
            frame.body.yaw,
            frame.body.pitch,
            frame.body.roll,
            frame.body.abdomen_pitch,
            frame.body.abdomen_yaw,
        ]
        .iter()
        .all(|v| v.is_finite())
        || ![prosoma, abdomen].iter().all(|p| {
            p.center.is_finite()
                && p.radii.is_finite()
                && p.radii.x > 0.0
                && p.radii.y > 0.0
                && p.radii.z > 0.0
        })
    {
        return Err("invalid render input".into());
    }
    let mut draws = Vec::with_capacity(60);
    let mut skipped = 0;
    if frame.legs.len() != 8 {
        return Err("expected eight named legs".into());
    }
    let mut names = std::collections::BTreeSet::new();
    for leg in &frame.legs {
        if !names.insert(&leg.name) {
            return Err("duplicate leg name".into());
        }
        let Ok(g) = &leg.geometry else {
            skipped += 1;
            continue;
        };
        for (i, seg) in SEGMENTS.iter().enumerate() {
            let s = atlas.sprite(&format!("{}.{}", leg.name, seg))?;
            let a = g.joints[i];
            let b = g.joints[i + 1];
            let r = leg.anatomy.radii[i];
            if !a.is_finite() || !b.is_finite() || !r.is_finite() || r <= 0.0 {
                return Err("invalid segment geometry".into());
            }
            let pair_width = if atlas.id() == "misumena_vatia"
                && (leg.name.ends_with('1') || leg.name.ends_with('2'))
            {
                1.3
            } else {
                1.0
            };
            let width = 2.0 * r * style.pixels_per_unit * style.leg_width_multiplier * pair_width
                / s.meta.reference_width;
            if let Some(affine) = segment_transform(
                s.meta.proximal,
                s.meta.distal,
                project(a, style),
                project(b, style),
                width,
            ) {
                draws.push(Draw {
                    sprite: s,
                    affine,
                    depth: (a.z + b.z) * 0.5,
                });
            }
        }
    }
    draws.push(body_draw(
        atlas.sprite("abdomen")?,
        frame.body,
        abdomen,
        true,
        style,
    ));
    draws.push(body_draw(
        atlas.sprite("prosoma")?,
        frame.body,
        prosoma,
        false,
        style,
    ));
    // Palps have cosmetic pivots; there is no palp IK in the current rig.
    // Keep the original image and use a pose-dependent, body-relative size.
    for (i, side) in ['L', 'R'].into_iter().enumerate() {
        let ext = style.extended_palps[i];
        let pose = if ext { "extended" } else { "retracted" };
        let s = atlas.sprite(&format!("palp.{side}.{pose}"))?;
        let sign = if i == 0 { -1.0 } else { 1.0 };
        let root = prosoma.center
            + Vec3::new(
                prosoma.radii.x * 0.82,
                sign * prosoma.radii.y * 0.36,
                prosoma.radii.z * 0.35,
            );
        let a = frame.body.transform(root);
        let length = prosoma.radii.x * if ext { 0.85 } else { 0.55 };
        let angle = style.palp_angles[i];
        let b = frame
            .body
            .transform(root + Vec3::new(length * angle.cos(), length * angle.sin(), 0.0));
        let source_len =
            (s.meta.distal[0] - s.meta.proximal[0]).hypot(s.meta.distal[1] - s.meta.proximal[1]);
        if let Some(affine) = segment_transform(
            s.meta.proximal,
            s.meta.distal,
            project(a, style),
            project(b, style),
            length * style.pixels_per_unit / source_len.max(1.0),
        ) {
            draws.push(Draw {
                sprite: s,
                affine,
                depth: a.z + prosoma.radii.z,
            });
        }
    }
    draws.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for d in &draws {
        let w = f64::from(d.sprite.image().width());
        let h = f64::from(d.sprite.image().height());
        for p in [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]] {
            let q = d.affine.point(p);
            for (i, value) in q.into_iter().enumerate() {
                if !value.is_finite() || value.abs() > 1e9 {
                    return Err("invalid projected bounds".into());
                }
                min[i] = min[i].min(value);
                max[i] = max[i].max(value);
            }
        }
    }
    let origin = [min[0].floor() as i32 - 2, min[1].floor() as i32 - 2];
    let w = max[0].ceil() as i32 - origin[0] + 2;
    let h = max[1].ceil() as i32 - origin[1] + 2;
    if !(1..=MAX_SURFACE).contains(&w) || !(1..=MAX_SURFACE).contains(&h) {
        return Err("oversized render surface".into());
    }
    let mut pixmap = Pixmap::new(w as u32, h as u32).ok_or("allocation failed")?;
    let paint = PixmapPaint {
        quality: FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    for d in draws {
        pixmap.draw_pixmap(
            0,
            0,
            d.sprite.image().as_ref(),
            &paint,
            d.affine.transform(origin),
            None,
        );
    }
    Ok(RenderFrame {
        origin,
        pixmap,
        skipped_legs: skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn load_compiled_atlases_and_pigment() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/compiled");
        for id in [
            "trochosa_ruricola",
            "phidippus_regius",
            "maratus_volans_male",
            "maratus_volans_female",
            "misumena_vatia",
        ] {
            let mut atlas = SpriteAtlas::load(&root.join(id)).unwrap();
            assert_eq!(atlas.id(), id);
            assert_eq!(atlas.sprites.len(), 62);
            if id == "misumena_vatia" {
                atlas.set_pigment(1.0);
                let s = atlas.sprite("abdomen").unwrap();
                assert!(s
                    .image()
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(s.white.data().as_chunks::<4>().0.iter())
                    .all(|(a, b)| a[3] == b[3]));
                assert_ne!(s.image().data(), s.white.data());
                atlas.set_pigment(0.0);
                assert!(atlas.sprite("abdomen").unwrap().current.is_none());
            }
        }
    }
    #[test]
    fn both_joint_anchors_map_exactly_under_anisotropic_scale() {
        for (a, b) in [
            ([3.0, 8.0], [100.0, 70.0]),
            ([3.0, 8.0], [-4.0, -5.0]),
            ([0.0, 0.0], [0.0, 0.1]),
        ] {
            let p = [12.0, 18.0];
            let q = [150.0, 22.0];
            let t = segment_transform(p, q, a, b, 0.19).unwrap();
            for (got, want) in [(t.point(p), a), (t.point(q), b)] {
                assert!((got[0] - want[0]).abs() < 1e-8);
                assert!((got[1] - want[1]).abs() < 1e-8);
            }
        }
        assert!(segment_transform([0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [1.0, 1.0], 1.0).is_none());
    }
}
