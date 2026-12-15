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

#[path = "textured/motion.rs"]
mod motion;
pub use motion::{Action, AnimationInput, AnimationState, VisualMotion};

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
    display: Vec<Sprite>,
    palps: [Vec<Sprite>; 2],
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
        let mut result = Self {
            id: manifest.id,
            sprites,
            pigment: 0,
            display: Vec::new(),
            palps: std::array::from_fn(|_| Vec::new()),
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
        result.palps = [
            palp_frames(
                result.sprite("palp.L.retracted")?,
                result.sprite("palp.L.extended")?,
            )?,
            palp_frames(
                result.sprite("palp.R.retracted")?,
                result.sprite("palp.R.extended")?,
            )?,
        ];
        if result.id == "maratus_volans_male" {
            let white = Pixmap::decode_png(&read("display.png")?).map_err(|e| e.to_string())?;
            let meta: Meta =
                ron::de::from_bytes(&read("display.ron")?).map_err(|e| e.to_string())?;
            let [x, y, w, h] = meta.core;
            if meta.id != "abdomen.display"
                || meta.rect != [0, 0, white.width(), white.height()]
                || w == 0
                || h == 0
                || x.checked_add(w).is_none_or(|v| v > white.width())
                || y.checked_add(h).is_none_or(|v| v > white.height())
            {
                return Err("invalid courtship display metadata".into());
            }
            let open = Sprite {
                meta,
                white,
                yellow: None,
                current: None,
            };
            result.display = display_frames(result.sprite("abdomen")?, &open)?;
        }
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
        for s in self
            .sprites
            .values_mut()
            .chain(self.palps.iter_mut().flatten())
        {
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
// The display and palp transitions are normalized once at load time, then
// interpolated in premultiplied RGBA. The physical rig never sees these images.
const TRANSITION_STEPS: u16 = 16;

fn normalize(image: &Pixmap, size: u32, affine: Affine) -> Result<Pixmap, String> {
    let mut pix = Pixmap::new(size, size).ok_or("transition allocation failed")?;
    let paint = PixmapPaint {
        quality: FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    pix.draw_pixmap(0, 0, image.as_ref(), &paint, affine.transform([0, 0]), None);
    Ok(pix)
}

fn blend_frames(a: &Pixmap, b: &Pixmap, core: [u32; 4], anchors: [[f64; 2]; 2]) -> Vec<Sprite> {
    (0..=TRANSITION_STEPS)
        .map(|n| {
            let mut white = a.clone();
            for (v, other) in white.data_mut().iter_mut().zip(b.data()) {
                *v = ((u16::from(*v) * (TRANSITION_STEPS - n)
                    + u16::from(*other) * n
                    + TRANSITION_STEPS / 2)
                    / TRANSITION_STEPS) as u8;
            }
            Sprite {
                meta: Meta {
                    id: format!("transition.{n}"),
                    rect: [0, 0, a.width(), a.height()],
                    proximal: anchors[0],
                    distal: anchors[1],
                    core,
                    reference_width: f64::from(core[2]),
                },
                white,
                yellow: None,
                current: None,
            }
        })
        .collect()
}

fn display_frames(closed: &Sprite, open: &Sprite) -> Result<Vec<Sprite>, String> {
    let aligned = |s: &Sprite| {
        let [x, y, w, h] = s.meta.core.map(f64::from);
        normalize(
            s.image(),
            384,
            Affine::anchor([320.0 / w, 0.0], [0.0, 320.0 / h], [x, y], [32.0, 32.0]),
        )
    };
    Ok(blend_frames(
        &aligned(closed)?,
        &aligned(open)?,
        [32, 32, 320, 320],
        [[192.0, 192.0]; 2],
    ))
}

fn palp_frames(retracted: &Sprite, extended: &Sprite) -> Result<Vec<Sprite>, String> {
    let anchors = [[128.0, 52.0], [128.0, 204.0]];
    let aligned = |s: &Sprite, image: &Pixmap| {
        let p = s.meta.proximal;
        let q = s.meta.distal;
        let length = (p[0] - q[0]).hypot(p[1] - q[1]);
        let affine = segment_transform(p, q, anchors[0], anchors[1], 152.0 / length.max(1.0))
            .ok_or("invalid palp transition anchors")?;
        normalize(image, 256, affine)
    };
    let mut frames = blend_frames(
        &aligned(retracted, &retracted.white)?,
        &aligned(extended, &extended.white)?,
        [0, 0, 256, 256],
        anchors,
    );
    if let (Some(a), Some(b)) = (&retracted.yellow, &extended.yellow) {
        let yellow = blend_frames(
            &aligned(retracted, a)?,
            &aligned(extended, b)?,
            [0, 0, 256, 256],
            anchors,
        );
        for (frame, tint) in frames.iter_mut().zip(yellow) {
            frame.yellow = Some(tint.white);
        }
    }
    Ok(frames)
}

fn transition_index(t: f64) -> usize {
    (t.clamp(0.0, 1.0) * f64::from(TRANSITION_STEPS)).round() as usize
}

fn overlap_root(root: Vec3, center: Vec3, radius: f64, scale: f64) -> Vec3 {
    // Move only the artwork's first anchor inward, never the actual joint.
    let d = center - root;
    let dist = d.len();
    if dist < 1e-8 {
        return root;
    }
    let overlap = (radius * 0.18).max(0.85 / scale).min(dist * 0.40);
    root + d * (overlap / dist)
}

fn abdomen_draw<'a>(
    sprite: &'a Sprite,
    body: BodyPose3D,
    part: BodyPart,
    style: RenderStyle,
    motion: VisualMotion,
) -> Draw<'a> {
    // The front edge is fixed to the pedicel. Rotation and breathing occur
    // about this attachment, not about the middle of the abdomen.
    let hinge = part.center + Vec3::new(part.radii.x, 0.0, 0.0);
    let center = project(body.transform(hinge), style);
    let open = motion.display;
    let width = part.radii.y * (1.0 + motion.breath + open * 0.92 + motion.fan_pulse * 0.065);
    let length = part.radii.x * (1.0 + motion.breath * 0.6 + open * 0.10);
    // A raised courtship fan is presented towards the viewer at desktop scale;
    // otherwise an exactly dorsal view would hide the pattern edge-on.
    let pitch = body.abdomen_pitch * (1.0 - open * 0.82);
    let transform = |p: Vec3| {
        project(
            body.transform(hinge + p.rotate(0.0, pitch, body.abdomen_yaw)),
            style,
        )
    };
    let [cx, cy, cw, ch] = sprite.meta.core.map(f64::from);
    let x = mul(sub(transform(Vec3::new(0.0, width, 0.0)), center), 2.0 / cw);
    let y = mul(
        sub(transform(Vec3::new(-length, 0.0, 0.0)), center),
        2.0 / ch,
    );
    Draw {
        sprite,
        affine: Affine::anchor(x, y, [cx + cw * 0.5, cy], center),
        depth: body.origin.z + part.center.z + part.radii.z * 0.5,
    }
}

/// Render an ordinary pose with no secondary animation. Existing callers keep
/// the same API, but also benefit from the repaired coxa overlap.
/// # Errors
/// Invalid geometry, missing assets or excessive surface size.
pub fn render_textured(
    atlas: &SpriteAtlas,
    frame: &Frame3D,
    prosoma: BodyPart,
    abdomen: BodyPart,
    style: RenderStyle,
) -> Result<RenderFrame, String> {
    render_animated(
        atlas,
        frame,
        prosoma,
        abdomen,
        style,
        VisualMotion::default(),
    )
}

/// Compose the actual IK with a visual-only pose sampled by AnimationState.
/// # Errors
/// Invalid geometry, missing assets or excessive surface size.
pub fn render_animated(
    atlas: &SpriteAtlas,
    frame: &Frame3D,
    prosoma: BodyPart,
    abdomen: BodyPart,
    style: RenderStyle,
    motion: VisualMotion,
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
    let length = 2.0 * (prosoma.radii.x + abdomen.radii.x);
    let visual = motion.body(frame.body, length);
    let visual_prosoma = BodyPart {
        center: prosoma.center,
        radii: Vec3::new(
            prosoma.radii.x * (1.0 - motion.squash),
            prosoma.radii.y * (1.0 + motion.squash * 0.60),
            prosoma.radii.z,
        ),
    };
    let center = visual.transform(prosoma.center);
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
        if !g.joints.iter().all(|p| p.is_finite())
            || !leg.anatomy.radii.iter().all(|r| r.is_finite() && *r > 0.0)
        {
            return Err("invalid segment geometry".into());
        }
        let joints = motion.joints(frame.body, visual, g.joints, leg.stance);
        for (i, seg) in SEGMENTS.iter().enumerate() {
            let s = atlas.sprite(&format!("{}.{}", leg.name, seg))?;
            let a = if i == 0 {
                overlap_root(
                    joints[0],
                    center,
                    visual_prosoma.radii.y,
                    style.pixels_per_unit,
                )
            } else {
                joints[i]
            };
            let b = joints[i + 1];
            let pair_width = if atlas.id() == "misumena_vatia"
                && (leg.name.ends_with('1') || leg.name.ends_with('2'))
            {
                1.3
            } else {
                1.0
            };
            let width = 2.0
                * leg.anatomy.radii[i]
                * style.pixels_per_unit
                * style.leg_width_multiplier
                * pair_width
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
                    depth: if i == 0 {
                        f64::NEG_INFINITY
                    } else {
                        (a.z + b.z) * 0.5
                    },
                });
            }
        }
    }
    // Coxae are always below the body; elevated distal limbs retain depth order.
    let mut motion = motion;
    if atlas.id() != "maratus_volans_male" {
        motion.display = 0.0;
        motion.fan_pulse = 0.0;
    }
    let ab = if motion.display > 0.0 {
        atlas
            .display
            .get(transition_index(motion.display))
            .ok_or("missing male Maratus display transition")?
    } else {
        atlas.sprite("abdomen")?
    };
    let visual_abdomen = BodyPart {
        center: abdomen.center + Vec3::new(prosoma.radii.x - visual_prosoma.radii.x, 0.0, 0.0),
        ..abdomen
    };
    draws.push(abdomen_draw(ab, visual, visual_abdomen, style, motion));
    draws.push(body_draw(
        atlas.sprite("prosoma")?,
        visual,
        visual_prosoma,
        false,
        style,
    ));
    draws.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    // Independent palp morphs share a common proximal anchor. No overlapping
    // double sprites, no sudden re-scaling on switching texture.
    for (i, side) in ['L', 'R'].into_iter().enumerate() {
        let ext = if motion.active {
            if style.extended_palps[i] {
                motion.palp[i].max(0.85)
            } else {
                motion.palp[i]
            }
        } else {
            f64::from(u8::from(style.extended_palps[i]))
        };
        let s = if motion.active {
            &atlas.palps[i][transition_index(ext)]
        } else {
            let pose = if ext >= 0.5 { "extended" } else { "retracted" };
            atlas.sprite(&format!("palp.{side}.{pose}"))?
        };
        let sign = if i == 0 { -1.0 } else { 1.0 };
        let root = prosoma.center
            + Vec3::new(
                visual_prosoma.radii.x * 0.79,
                sign * visual_prosoma.radii.y * 0.34,
                prosoma.radii.z * 0.35,
            );
        let a = visual.transform(root);
        let length = prosoma.radii.x * (0.48 + 0.46 * ext);
        let angle = style.palp_angles[i] + motion.palp_angle[i];
        let b = visual.transform(root + Vec3::new(length * angle.cos(), length * angle.sin(), 0.0));
        let source_len =
            (s.meta.distal[0] - s.meta.proximal[0]).hypot(s.meta.distal[1] - s.meta.proximal[1]);
        // Keep thickness nearly constant while extending/retracting.
        let width = prosoma.radii.x * 0.66 * style.pixels_per_unit / source_len.max(1.0);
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
                depth: a.z + prosoma.radii.z,
            });
        }
    }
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
            assert_eq!(atlas.palps[0].len(), usize::from(TRANSITION_STEPS) + 1);
            assert_eq!(atlas.palps[1].len(), usize::from(TRANSITION_STEPS) + 1);
            if id == "maratus_volans_male" {
                assert_eq!(atlas.display.len(), usize::from(TRANSITION_STEPS) + 1);
                assert_ne!(
                    atlas.display.first().unwrap().image().data(),
                    atlas.display.last().unwrap().image().data()
                );
            } else {
                assert!(atlas.display.is_empty());
            }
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
    #[test]
    fn fan_hinge_and_coxa_overlap_are_stable() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/compiled/maratus_volans_male");
        let atlas = SpriteAtlas::load(&root).unwrap();
        let b = BodyPose3D {
            origin: Vec3::new(1.0, 2.0, 8.0),
            yaw: 1.2,
            pitch: 0.18,
            roll: 0.1,
            abdomen_pitch: 0.6,
            abdomen_yaw: 0.2,
        };
        let part = BodyPart {
            center: Vec3::new(-15.0, 0.0, 1.0),
            radii: Vec3::new(8.0, 5.0, 4.0),
        };
        let style = RenderStyle {
            pixels_per_unit: 0.4,
            z_shear: [0.0, -0.2],
            ..RenderStyle::default()
        };
        let want = project(
            b.transform(part.center + Vec3::new(part.radii.x, 0.0, 0.0)),
            style,
        );
        for i in 0..=TRANSITION_STEPS {
            let s = &atlas.display[usize::from(i)];
            let m = VisualMotion {
                display: f64::from(i) / f64::from(TRANSITION_STEPS),
                ..VisualMotion::default()
            };
            let draw = abdomen_draw(s, b, part, style, m);
            let [cx, cy, cw, _] = s.meta.core.map(f64::from);
            let got = draw.affine.point([cx + cw * 0.5, cy]);
            assert!((got[0] - want[0]).abs() < 1e-8 && (got[1] - want[1]).abs() < 1e-8);
        }
        let center = Vec3::ZERO;
        let root = Vec3::new(3.0, 4.0, 0.0);
        assert!(overlap_root(root, center, 3.0, 0.4).dist(center) < root.dist(center));
    }
}
