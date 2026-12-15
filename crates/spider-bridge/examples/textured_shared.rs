//! Real I6 spatial poses -> transparent PNGs. No new locomotion or behavior.
use spider_bridge::shared_life::{Config, SharedLife};
use spider_render::textured::{render_textured, BodyPart, RenderStyle, SpriteAtlas};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut args = env::args().skip(1);
    let out = PathBuf::from(args.next().unwrap_or_else(|| "out/textured".into()));
    let count: u32 = args.next().unwrap_or_else(|| "120".into()).parse()?;
    if !(1..=3600).contains(&count) {
        return Err("frame count must be 1..=3600".into());
    }
    let scale: f64 = args.next().unwrap_or_else(|| "12.0".into()).parse()?;
    if args.next().is_some() {
        return Err("usage: textured_shared [output] [frames at 60Hz] [pixels/mm]".into());
    }
    fs::create_dir_all(&out)?;
    let mut world = SharedLife::new(
        &root,
        Config {
            maratus: 1,
            maratus_females: 1,
            misumena: 1,
            ..Config::default()
        },
    )?;
    let mut atlases = world
        .animals()
        .iter()
        .map(|a| SpriteAtlas::load(&root.join("assets/compiled").join(a.taxon().rig_id())))
        .collect::<Result<Vec<_>, _>>()?;
    let mut index = String::from("frame\tid\tspecies\tx\ty\twidth\theight\tskipped_legs\n");
    for frame in 0..count {
        if frame > 0 {
            world.advance_ticks(4)?;
        }
        for (id, (animal, atlas)) in world.animals().iter().zip(&mut atlases).enumerate() {
            let taxon = animal.taxon().rig_id();
            assert_eq!(atlas.id(), taxon);
            atlas.set_pigment(animal.biology().pigment);
            let hunt = animal.hunt();
            let rig = hunt.motor().rig();
            let render = render_textured(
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
                    pixels_per_unit: scale * animal.mm_per_u(),
                    ..RenderStyle::default()
                },
            )?;
            let dir = out.join(format!("{id}-{taxon}"));
            fs::create_dir_all(&dir)?;
            render
                .pixmap
                .save_png(dir.join(format!("{frame:06}.png")))?;
            use std::fmt::Write as _;
            writeln!(
                &mut index,
                "{frame}\t{id}\t{taxon}\t{}\t{}\t{}\t{}\t{}",
                render.origin[0],
                render.origin[1],
                render.pixmap.width(),
                render.pixmap.height(),
                render.skipped_legs
            )?;
        }
    }
    fs::write(out.join("frames.tsv"), index)?;
    Ok(())
}
