//! Real I6 spatial poses -> transparent PNGs with a presentation-only animation state.
use spider_bridge::{
    procedural_hunt::HuntPhase,
    shared_life::{Config, Encounter, SharedLife},
    social::Mode,
};
use spider_render::textured::{
    render_animated, Action, AnimationInput, AnimationState, BodyPart, RenderStyle, SpriteAtlas,
};
use std::{env, fs, path::PathBuf};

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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut args = env::args().skip(1);
    let out = PathBuf::from(args.next().unwrap_or_else(|| "out/textured".into()));
    let count: u32 = args.next().unwrap_or_else(|| "600".into()).parse()?;
    if !(1..=3600).contains(&count) {
        return Err("frame count must be 1..=3600".into());
    }
    let scale: f64 = args.next().unwrap_or_else(|| "4.0".into()).parse()?;
    if !scale.is_finite() || !(0.5..=24.0).contains(&scale) {
        return Err("pixels/mm must be 0.5..=24".into());
    }
    let fixture = args.next().unwrap_or_else(|| "normal".into());
    if args.next().is_some() {
        return Err("usage: textured_shared OUTPUT FRAMES PIXELS_PER_MM [normal|courtship|jump|wolf|ambush]".into());
    }
    let config = match fixture.as_str() {
        "normal" => Config {
            maratus: 1,
            maratus_females: 1,
            misumena: 1,
            ..Config::default()
        },
        "courtship" => Config {
            phidippus: 0,
            trochosa: 0,
            maratus: 1,
            maratus_females: 1,
            encounter: Encounter::Courtship,
            ..Config::default()
        },
        "jump" => Config {
            encounter: Encounter::Jump,
            ..Config::default()
        },
        "wolf" => Config {
            encounter: Encounter::Wolf,
            ..Config::default()
        },
        "ambush" => Config {
            phidippus: 0,
            trochosa: 0,
            misumena: 1,
            encounter: Encounter::Ambush,
            ..Config::default()
        },
        _ => return Err(format!("unknown fixture {fixture}").into()),
    };
    fs::create_dir_all(&out)?;
    let mut world = SharedLife::new(&root, config)?;
    let mut atlases = world
        .animals()
        .iter()
        .map(|a| SpriteAtlas::load(&root.join("assets/compiled").join(a.taxon().rig_id())))
        .collect::<Result<Vec<_>, _>>()?;
    let mut animations: Vec<_> = world
        .animals()
        .iter()
        .map(|_| AnimationState::default())
        .collect();
    let mut index = String::from("frame\tid\tspecies\tx\ty\twidth\theight\tskipped_legs\tbody_x\tbody_y\taction\tdisplay\tsignal\n");
    for frame in 0..count {
        if frame > 0 {
            world.advance_ticks(4)?;
        }
        for (id, ((animal, atlas), animation)) in world
            .animals()
            .iter()
            .zip(&mut atlases)
            .zip(&mut animations)
            .enumerate()
        {
            let taxon = animal.taxon().rig_id();
            assert_eq!(atlas.id(), taxon);
            let biology = animal.biology();
            atlas.set_pigment(biology.pigment);
            let hunt = animal.hunt();
            let rig = hunt.motor().rig();
            let pose = hunt.frame();
            let pixels_per_unit = scale * animal.mm_per_u();
            let speed = hunt.motor().actual().velocity.len() / rig.body_length_u;
            let action = action(
                hunt.phase(),
                animal.social_mode(),
                speed,
                animal.vitality().death.is_some(),
            );
            let motion = animation.sample(
                taxon,
                AnimationInput {
                    seconds: world.elapsed(),
                    body_px: rig.body_length_u * pixels_per_unit,
                    speed_bl_s: speed,
                    action,
                    display: biology.display,
                    signal: biology.signal,
                },
            );
            let style = RenderStyle {
                pixels_per_unit,
                z_shear: [0.0, -0.20],
                ..RenderStyle::default()
            };
            let render = render_animated(
                atlas,
                pose,
                BodyPart {
                    center: rig.prosoma.center,
                    radii: rig.prosoma.radii,
                },
                BodyPart {
                    center: rig.abdomen.center,
                    radii: rig.abdomen.radii,
                },
                style,
                motion,
            )?;
            let dir = out.join(format!("{id}-{taxon}"));
            fs::create_dir_all(&dir)?;
            render
                .pixmap
                .save_png(dir.join(format!("{frame:06}.png")))?;
            use std::fmt::Write as _;
            writeln!(&mut index, "{frame}\t{id}\t{taxon}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{action:?}\t{:.5}\t{:.5}", render.origin[0], render.origin[1], render.pixmap.width(), render.pixmap.height(), render.skipped_legs, pose.body.origin.x * pixels_per_unit, pose.body.origin.y * pixels_per_unit, biology.display, biology.signal)?;
        }
    }
    fs::write(out.join("frames.tsv"), index)?;
    Ok(())
}
