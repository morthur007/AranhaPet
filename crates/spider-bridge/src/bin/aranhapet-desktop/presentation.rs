//! Adapter for the already approved intervention 4 renderer.
use super::wire::{Packet, Sprite};
use spider_bridge::{procedural_hunt::HuntPhase, shared_life::SharedLife, social::Mode};
use spider_eco::ground::{Kind, PreyState};
use spider_render::textured::{
    render_animated, Action, AnimationInput, AnimationState, BodyPart, RenderStyle, SpriteAtlas,
};
use std::path::Path;

fn action(phase: HuntPhase, social: Mode, speed: f64, dead: bool) -> Action {
    if dead {
        return Action::Dead;
    }
    match phase {
        HuntPhase::Prepare => Action::Prepare,
        HuntPhase::Impulse | HuntPhase::Flight => Action::Airborne,
        HuntPhase::Land => Action::Land,
        HuntPhase::Lunge => Action::Lunge,
        HuntPhase::Recover => Action::Recover,
        HuntPhase::Feed => Action::Feed,
        HuntPhase::Drink => Action::Drink,
        _ => match social {
            Mode::Threat => Action::Threat,
            Mode::Strike => Action::Lunge,
            Mode::Feed => Action::Feed,
            Mode::Stalk | Mode::Ambush => Action::Stalk,
            Mode::Evade => Action::Chase,
            Mode::None => match phase {
                HuntPhase::Stalk => Action::Stalk,
                HuntPhase::Pursue | HuntPhase::Intercept => Action::Chase,
                HuntPhase::Explore | HuntPhase::Search | HuntPhase::Approach => Action::Explore,
                _ if speed > 0.10 => Action::Explore,
                _ => Action::Idle,
            },
        },
    }
}

pub struct Presentation {
    atlases: Vec<SpriteAtlas>,
    animations: Vec<AnimationState>,
    scale: f64,
    viewport: [u32; 2],
}
impl Presentation {
    pub fn new(root: &Path, world: &SharedLife, scale: f64) -> Result<Self, String> {
        let atlases = world
            .animals()
            .iter()
            .map(|a| SpriteAtlas::load(&root.join("assets/compiled").join(a.taxon().rig_id())))
            .collect::<Result<Vec<_>, _>>()?;
        let animations = world
            .animals()
            .iter()
            .map(|_| AnimationState::default())
            .collect();
        let (w, h) = world.dimensions();
        Ok(Self {
            atlases,
            animations,
            scale,
            viewport: [(w * scale).ceil() as u32, (h * scale).ceil() as u32],
        })
    }
    pub fn frame(&mut self, world: &SharedLife) -> Result<Vec<u8>, String> {
        let mut p = Packet::new(world.tick(), self.viewport[0], self.viewport[1]);
        // Resources are markers of actual simulated objects, not new physics.
        if let Some(water) = world.water() {
            let r = 1.1 * self.scale;
            let (size, data) = marker(
                r,
                if world.water_ready() {
                    [70, 157, 225, 190]
                } else {
                    [110, 125, 145, 65]
                },
            );
            p.push(Sprite {
                kind: 3,
                id: 0,
                origin: centered(water.x * self.scale, water.y * self.scale, size),
                size: [size; 2],
                flags: 0,
                pixels: &data,
            })?;
        }
        for (i, patch) in world.patches().iter().enumerate() {
            let (size, data) = marker(
                (patch.radius * self.scale).min(10.0),
                if patch.yellow > 0.5 {
                    [240, 215, 70, 42]
                } else {
                    [245, 245, 235, 42]
                },
            );
            p.push(Sprite {
                kind: 4,
                id: i as u64,
                origin: centered(
                    patch.center.x * self.scale,
                    patch.center.y * self.scale,
                    size,
                ),
                size: [size; 2],
                flags: 0,
                pixels: &data,
            })?;
        }
        for insect in world.insects() {
            let prey = &insect.prey;
            if prey.state == PreyState::Consumed {
                continue;
            }
            let r = (prey.radius() * self.scale).max(2.0);
            let (size, data) = insect_sprite(
                prey.kind,
                r,
                prey.heading(),
                world.elapsed(),
                matches!(prey.state, PreyState::Held | PreyState::Immobilized),
            );
            p.push(Sprite {
                kind: 2,
                id: insect.id,
                origin: centered(
                    prey.position.x * self.scale,
                    (prey.position.y - 0.20 * prey.position.z) * self.scale,
                    size,
                ),
                size: [size; 2],
                flags: 0,
                pixels: &data,
            })?;
        }
        for (id, ((animal, atlas), animation)) in world
            .animals()
            .iter()
            .zip(&mut self.atlases)
            .zip(&mut self.animations)
            .enumerate()
        {
            if animal.carcass_consumed() {
                continue;
            }
            let taxon = animal.taxon().rig_id();
            let biology = animal.biology();
            atlas.set_pigment(biology.pigment);
            let hunt = animal.hunt();
            let rig = hunt.motor().rig();
            let pixels_per_unit = self.scale * animal.mm_per_u();
            let speed = hunt.motor().actual().velocity.len() / rig.body_length_u;
            let dead = animal.vitality().death.is_some();
            let motion = animation.sample(
                taxon,
                AnimationInput {
                    seconds: world.elapsed(),
                    body_px: rig.body_length_u * pixels_per_unit,
                    speed_bl_s: speed,
                    action: action(hunt.phase(), animal.social_mode(), speed, dead),
                    display: biology.display,
                    signal: biology.signal,
                },
            );
            let frame = render_animated(
                atlas,
                hunt.frame(),
                BodyPart {
                    center: rig.prosoma.center,
                    radii: rig.prosoma.radii,
                },
                BodyPart {
                    center: rig.abdomen.center,
                    radii: rig.abdomen.radii,
                },
                RenderStyle {
                    pixels_per_unit,
                    z_shear: [0.0, -0.20],
                    ..RenderStyle::default()
                },
                motion,
            )?;
            p.push(Sprite {
                kind: 1,
                id: id as u64,
                origin: frame.origin,
                size: [frame.pixmap.width(), frame.pixmap.height()],
                flags: u32::from(dead),
                pixels: frame.pixmap.data(),
            })?;
        }
        Ok(p.finish())
    }
}

fn centered(x: f64, y: f64, n: u32) -> [i32; 2] {
    [
        (x - f64::from(n) * 0.5).round() as i32,
        (y - f64::from(n) * 0.5).round() as i32,
    ]
}
fn rgba(out: &mut Vec<u8>, c: [u8; 4], coverage: f64) {
    let a = (f64::from(c[3]) * coverage.clamp(0.0, 1.0)).round() as u8;
    for v in &c[..3] {
        out.push(((u16::from(*v) * u16::from(a) + 127) / 255) as u8);
    }
    out.push(a);
}
fn marker(r: f64, c: [u8; 4]) -> (u32, Vec<u8>) {
    let n = (r.ceil() as u32 * 2 + 2).max(4);
    let mut data = Vec::with_capacity(n as usize * n as usize * 4);
    for y in 0..n {
        for x in 0..n {
            let d = (f64::from(x) + 0.5 - f64::from(n) / 2.0)
                .hypot(f64::from(y) + 0.5 - f64::from(n) / 2.0);
            rgba(&mut data, c, r + 0.5 - d);
        }
    }
    (n, data)
}

// Small procedural prey icons, independent of spider textures. Local +X is forward.
fn insect_sprite(kind: Kind, r: f64, heading: f64, t: f64, still: bool) -> (u32, Vec<u8>) {
    let n = (r * 2.4).ceil() as u32 * 2 + 2;
    let mut data = Vec::with_capacity(n as usize * n as usize * 4);
    let (sn, cs) = heading.sin_cos();
    let wave = if still {
        0.0
    } else {
        (t * 12.0 * std::f64::consts::TAU).sin() * 0.16
    };
    let ell = |x: f64, y: f64, cx: f64, cy: f64, rx: f64, ry: f64| {
        ((1.0 - ((x - cx) / rx).hypot((y - cy) / ry)) * r * rx.min(ry) + 0.5).clamp(0.0, 1.0)
    };
    for py in 0..n {
        for px in 0..n {
            let dx = (f64::from(px) + 0.5 - f64::from(n) * 0.5) / r;
            let dy = (f64::from(py) + 0.5 - f64::from(n) * 0.5) / r;
            let x = dx * cs + dy * sn;
            let y = -dx * sn + dy * cs;
            let (color, coverage) = match kind {
                Kind::Ant => (
                    [55, 39, 26, 255],
                    ell(x, y, -0.63, 0.0, 0.53, 0.35)
                        .max(ell(x, y, 0.10, 0.0, 0.38, 0.26))
                        .max(ell(x, y, 0.63, 0.0, 0.32, 0.29)),
                ),
                Kind::Fly => {
                    let body = ell(x, y, 0.0, 0.0, 0.82, 0.40);
                    if body > 0.1 {
                        ([65, 76, 65, 255], body)
                    } else {
                        (
                            [180, 198, 205, 160],
                            ell(x, y, -0.28, 0.58 + wave, 0.83, 0.31).max(ell(
                                x,
                                y,
                                -0.28,
                                -0.58 - wave,
                                0.83,
                                0.31,
                            )),
                        )
                    }
                }
                Kind::Cricket => (
                    [105, 83, 45, 255],
                    ell(x, y, -0.1, 0.0, 1.0, 0.38).max(ell(x, y, 0.68, 0.0, 0.35, 0.32)),
                ),
                Kind::Caterpillar => (
                    [108, 151, 54, 255],
                    (-2..=2)
                        .map(|i| ell(x, y, f64::from(i) * 0.43, wave * f64::from(i), 0.36, 0.36))
                        .fold(0.0, f64::max),
                ),
            };
            // Fine legs for terrestrial insects; no separate interactive entities.
            let leg = if matches!(kind, Kind::Ant | Kind::Cricket) {
                (-1..=1)
                    .map(|i| {
                        let q = y.abs();
                        if (0.2..=0.85).contains(&q) {
                            (0.5 - (x - f64::from(i) * 0.40
                                + (q - 0.2) * (f64::from(i) * 0.48 + wave))
                                .abs()
                                * r)
                                .clamp(0.0, 1.0)
                        } else {
                            0.0
                        }
                    })
                    .fold(0.0, f64::max)
            } else {
                0.0
            };
            rgba(&mut data, color, coverage.max(leg));
        }
    }
    (n, data)
}
