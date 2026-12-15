use super::{procedural_perception, procedural_pose};
use spider_bridge::{procedural_gait::Species, procedural_hunt::Hunt};
use spider_core::Vec2;
use std::io::Write;

fn xy(p: Vec2) -> [f64; 2] {
    [p.x, p.y]
}

pub fn write(
    out: &mut impl Write,
    hunt: &Hunt,
    species: Species,
    tick: u64,
    speed_bl_s: f64,
    extra: &str,
) -> std::io::Result<()> {
    let mut frame = hunt.frame().clone();
    frame.tick = tick;
    procedural_pose::write_pose(out, &frame, hunt.motor(), species, 1, |out| {
        write!(
            out,
            ",\"hunt\":{{\"phase\":\"{:?}\",\"speedBL\":{speed_bl_s},\"events\":[",
            hunt.phase()
        )?;
        for (i, event) in hunt.events().iter().enumerate() {
            if i != 0 {
                write!(out, ",")?;
            }
            write!(out, "\"{event:?}\"")?;
        }
        write!(out, "],\"prey\":[")?;
        for (i, prey) in hunt.prey().iter().enumerate() {
            if i != 0 {
                write!(out, ",")?;
            }
            write!(out, "{{\"kind\":\"{}\",\"state\":\"{:?}\",\"position\":{:?},\"radius\":{},\"nutrition\":{},\"heading\":{}}}",
                prey.kind.id(), prey.state, procedural_pose::point(prey.position), prey.radius(), prey.nutrition, prey.heading())?;
        }
        write!(out, "],\"obstacles\":[")?;
        for (i, rect) in hunt.arena().obstacles().iter().enumerate() {
            if i != 0 {
                write!(out, ",")?;
            }
            write!(out, "{:?}", [xy(rect.min), xy(rect.max)])?;
        }
        write!(out, "]}}")?;
        procedural_perception::write_senses(&mut *out, hunt.perception(), Some(0), None)?;
        procedural_perception::write_needs(&mut *out, hunt.needs())?;
        procedural_perception::write_experience(&mut *out, hunt.brain())?;
        out.write_all(extra.as_bytes())
    })
}
