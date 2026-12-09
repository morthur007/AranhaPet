//! Additional envelope checks; the legacy mechanical checks remain active.
use crate::envelope::{point, Envelope};
use spider_core::geometry::{point_in_convex_polygon, segment_distance};
use spider_core::invariants::check_support_polygon;
use spider_core::{FrameReport, Vec2};

fn gap(a: Vec2, b: Vec2, polygon: &[Vec2]) -> f64 {
    if point_in_convex_polygon(a, polygon, 1e-9) || point_in_convex_polygon(b, polygon, 1e-9) {
        return 0.0;
    }
    (0..polygon.len())
        .map(|i| segment_distance(a, b, polygon[i], polygon[(i + 1) % polygon.len()]))
        .fold(f64::INFINITY, f64::min)
}

pub fn check_leg_body_clearance(envelope: &Envelope, frame: &FrameReport) -> Result<(), String> {
    let local = |p: Vec2| (p - frame.body.pos).rotate(-frame.body.heading);
    for part in envelope.parts.iter().filter(|p| p.collides_with_legs) {
        let vertices = part.vertices();
        for leg in &frame.legs {
            let segments = [
                (leg.hip_world, leg.joint_world),
                (leg.joint_world, leg.ik_foot_world),
            ];
            for (index, (a, b)) in segments.into_iter().enumerate() {
                if index == 0 && part.hosts_hips {
                    continue;
                }
                let distance = gap(local(a), local(b), &vertices);
                if !distance.is_finite() || distance + 1e-8 < envelope.body_clearance {
                    return Err(format!(
                        "check_leg_body_clearance: tick {} {} segment {} {:?}: {:.9} < {} u",
                        frame.tick,
                        leg.name,
                        index + 1,
                        part.kind,
                        distance,
                        envelope.body_clearance
                    ));
                }
            }
        }
    }
    Ok(())
}

pub fn check_com_in_support(envelope: &Envelope, frame: &FrameReport) -> Result<(), String> {
    let com = frame.body.pos + point(envelope.com_offset).rotate(frame.body.heading);
    let feet: Vec<_> = frame
        .legs
        .iter()
        .filter(|leg| leg.stance)
        .map(|leg| leg.foot_world)
        .collect();
    check_support_polygon(com, &feet, 4, 1e-9)
        .map_err(|v| format!("check_com_in_support: tick {}: {v}", frame.tick))
}

pub fn check_envelope_frame(envelope: &Envelope, frame: &FrameReport) -> Result<(), String> {
    check_com_in_support(envelope, frame)?;
    check_leg_body_clearance(envelope, frame)
}
