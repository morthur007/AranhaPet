//! Review-only envelope SVG. Legacy contact sheets stay byte-identical until approval.
use crate::{canonical_reach, envelope::Envelope};
use spider_core::{FrameReport, Vec2};
use std::fmt::Write;

pub fn render_body_preview(envelope: &Envelope, frame: &FrameReport) -> String {
    let r = canonical_reach().max(envelope.extent());
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\">",
        -r,
        -r,
        2.0 * r,
        2.0 * r
    );
    let local = |p: Vec2| (p - frame.body.pos).rotate(-frame.body.heading);
    for leg in &frame.legs {
        let (a, b, c) = (
            local(leg.hip_world),
            local(leg.joint_world),
            local(leg.ik_foot_world),
        );
        let _ = write!(out, "<polyline points=\"{},{} {},{} {},{}\" stroke=\"#2a9d8f\" stroke-width=\"2\" fill=\"none\"/>", a.x,a.y,b.x,b.y,c.x,c.y);
    }
    for part in &envelope.parts {
        let points = part
            .polygon
            .iter()
            .map(|(x, y)| format!("{x},{y}"))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            out,
            "<polygon points=\"{points}\" fill=\"#475569\" stroke=\"#1e293b\" stroke-width=\"1\"/>"
        );
    }
    for (x, y) in [
        envelope.anchors.eyes,
        envelope.anchors.mouth,
        envelope.anchors.spinneret,
    ] {
        let _ = write!(
            out,
            "<circle cx=\"{x}\" cy=\"{y}\" r=\"2\" fill=\"#e2e8f0\"/>"
        );
    }
    let (x, y) = envelope.com_offset;
    let _ = write!(
        out,
        "<circle cx=\"{x}\" cy=\"{y}\" r=\"2\" fill=\"#d97706\"/></svg>"
    );
    out
}
