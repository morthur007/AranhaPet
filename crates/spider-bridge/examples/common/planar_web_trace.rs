use super::{procedural_perception, procedural_pose};
use spider_bridge::{planar_web::PlanarWebSession, procedural_gait::Species};
use spider_eco::ground::PreyState;
use std::io::{self, Write};

pub fn pose(
    mut out: impl Write,
    session: &PlanarWebSession,
    tick: u64,
    stride: u32,
    extra: &str,
) -> io::Result<()> {
    let mut frame = session.frame().clone();
    frame.tick = tick;
    let web = session.web();
    procedural_pose::write_pose(
        &mut out,
        &frame,
        session.motor(),
        Species::Latrodectus,
        stride,
        |out| {
            write!(
                out,
                ",\"web\":{{\"planar\":true,\"phase\":\"{:?}\",\"silk\":{},\"events\":[",
                session.phase(),
                session.silk_remaining()
            )?;
            for (i, event) in session.events().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                write!(out, "\"{event:?}\"")?;
            }
            write!(out, "],\"strands\":[")?;
            for (i, e) in web.edges().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                let p = e.ends.map(|id| {
                    let p = web.nodes()[id].position;
                    [p.x, p.y]
                });
                write!(
                    out,
                    "{{\"points\":{:?},\"material\":\"{}\",\"condition\":{},\"load\":{}}}",
                    p,
                    e.material.name(),
                    if e.intact { 1 } else { 0 },
                    e.tension / e.strength
                )?;
            }
            write!(out, "],\"anchors\":[")?;
            for (i, node) in web.nodes().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                write!(
                    out,
                    "{{\"position\":{:?},\"role\":\"{:?}\"}}",
                    [node.position.x, node.position.y],
                    node.anchor
                )?;
            }
            write!(out, "],\"drawing\":")?;
            if let Some((a, b, m)) = session.drawing() {
                write!(
                    out,
                    "{{\"points\":{:?},\"material\":\"{}\"}}",
                    [[a.x, a.y], [b.x, b.y]],
                    m.name()
                )?;
            } else {
                write!(out, "null")?;
            }
            write!(out, ",\"visitors\":[")?;
            for (i, animal) in session.population().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                let p = &animal.prey;
                let state = match p.state {
                    PreyState::Held => "Retained",
                    PreyState::Immobilized => "Immobilized",
                    PreyState::Consumed => "Consumed",
                    PreyState::Escaped => "Escaped",
                    _ => "Crossing",
                };
                let pos = procedural_pose::point(p.position);
                write!(out,"{{\"kind\":\"{}\",\"state\":\"{state}\",\"position\":{:?},\"radius\":{},\"nutrition\":{},\"lane\":{:?},\"visible\":{},\"heading\":{},\"wrapping\":{}}}",p.kind.id(),pos,p.radius(),p.nutrition,[pos,pos],p.state!=PreyState::Consumed,p.heading(),animal.wrapping)?;
            }
            write!(out, "]}}")?;
            procedural_perception::write_senses(
                &mut *out,
                session.perception(),
                None,
                session.active_cue(),
            )?;
            procedural_perception::write_needs(&mut *out, session.needs())?;
            procedural_perception::write_experience(&mut *out, session.brain())?;
            out.write_all(extra.as_bytes())
        },
    )
}
