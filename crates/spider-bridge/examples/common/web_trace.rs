use super::{procedural_perception, procedural_pose};
use spider_bridge::{
    procedural_gait::Species,
    procedural_web::{WebEvent, WebSession},
};
use spider_eco::cross_plane::VisitorState;
use std::io::Write;

pub fn pose(
    mut out: impl Write,
    session: &WebSession,
    tick: u64,
    events: &[WebEvent],
    stride: u32,
    extra: &str,
) -> std::io::Result<()> {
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
                ",\"web\":{{\"phase\":\"{:?}\",\"silk\":{},\"events\":[",
                session.phase(),
                session.silk_remaining()
            )?;
            for (i, event) in events.iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                write!(out, "\"{event:?}\"")?;
            }
            write!(out, "],\"strands\":[")?;
            for (i, thread) in web.threads().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                let points = thread.ends.map(|node| {
                    let p = web.nodes()[node];
                    [p.x, p.y]
                });
                write!(
                    out,
                    "{{\"points\":{:?},\"material\":\"{}\",\"condition\":{},\"load\":{}}}",
                    points,
                    thread.material.name(),
                    thread.condition,
                    thread.tension / thread.strength
                )?;
            }
            write!(out, "],\"drawing\":")?;
            if let Some((a, b, material)) = session.drawing() {
                write!(
                    out,
                    "{{\"points\":{:?},\"material\":\"{}\"}}",
                    [[a.x, a.y], [b.x, b.y]],
                    material.name()
                )?;
            } else {
                write!(out, "null")?;
            }
            write!(out, ",\"visitors\":[")?;
            for (i, visitor) in session.visitors().iter().enumerate() {
                if i > 0 {
                    write!(out, ",")?;
                }
                let visible = !visitor.finished() && visitor.state != VisitorState::Consumed;
                write!(out, "{{\"kind\":\"{}\",\"state\":\"{:?}\",\"position\":{:?},\"radius\":{},\"nutrition\":{},\"lane\":{:?},\"visible\":{visible}}}",
                visitor.kind.id(), visitor.state, procedural_pose::point(visitor.position), visitor.radius,
                visitor.nutrition, visitor.lane.map(procedural_pose::point))?;
            }
            write!(out, "]}}")?;
            let sense = session.perception();
            let ids = 0..session.visitors().len() as u64;
            let target = ids
                .clone()
                .rev()
                .find(|&id| sense.live(id).is_some())
                .or_else(|| ids.rev().find(|&id| sense.track(id).is_some()));
            procedural_perception::write_senses(&mut *out, sense, target, session.active_cue())?;
            procedural_perception::write_needs(&mut *out, session.needs())?;
            procedural_perception::write_experience(&mut *out, session.brain())?;
            out.write_all(extra.as_bytes())
        },
    )
}
