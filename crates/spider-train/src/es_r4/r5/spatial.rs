//! R5 spatial gate with the A6 body pose and physical clock.
use super::super::{
    spatial::{Contact, Sample},
    Species,
};
use spider_bridge::{compact::constraints, spatial_audit::AuditLimits};
use spider_core::{
    biomechanics::{
        capsule_ellipsoid_gap, segment_distance, solve_leg, solve_leg_bounded, BodyPose3D,
        LegRequest,
    },
    geometry::{convex_hull, point_in_convex_polygon},
    vec3::Vec3,
    Vec2,
};
use std::collections::BTreeSet;
fn fault(sample: &mut Sample, kind: &'static str, detail: String) {
    sample.faults.insert(kind);
    sample.details.push(format!("{kind}: {detail}"));
}
fn divide(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x / b.x, a.y / b.y, a.z / b.z)
}

pub(super) fn reconstruct(
    species: &Species,
    pose: BodyPose3D,
    contacts: [Contact; 8],
    previous: Option<&Sample>,
    dt: f64,
    limits: AuditLimits,
    max_foot_speed: f64,
) -> Sample {
    let rig = &species.rig;
    let origin = pose.origin;
    let local = |p: Vec3| {
        (p - origin)
            .rotate(0.0, 0.0, -pose.yaw)
            .rotate(0.0, -pose.pitch, 0.0)
            .rotate(-pose.roll, 0.0, 0.0)
    };
    let mut out = Sample {
        contacts,
        geometry: [None; 8],
        reach: [0.0; 8],
        gap: [f64::INFINITY; 8],
        body_gap: [f64::INFINITY; 8],
        velocity: [Vec3::ZERO; 8],
        closest: None,
        faults: BTreeSet::new(),
        details: Vec::new(),
    };
    for (i, leg) in rig.legs.iter().enumerate() {
        let foot = contacts[i].target;
        let hip = pose.transform(leg.root);
        let outward = Vec3::from_xy(foot.xy() - hip.xy(), 0.0);
        let request = LegRequest {
            hip,
            foot,
            outward,
            anatomy: leg.anatomy,
            previous: previous.and_then(|p| p.geometry[i]),
            dt,
        };
        let margin = solve_leg(hip, foot, outward, Vec3::UP, leg.anatomy)
            .map_or(f64::NEG_INFINITY, |g| g.reach_margin);
        out.reach[i] = margin;
        if !margin.is_finite() || margin < limits.min_reach {
            fault(
                &mut out,
                "reach_reserve",
                format!("{} {margin:.9}", leg.name),
            );
        }
        if let Some(old) = previous {
            let delta = foot - old.contacts[i].target;
            out.velocity[i] = delta * (1.0 / dt);
            if old.contacts[i].stance && contacts[i].stance && delta.len() > 1e-9 {
                fault(&mut out, "spatial_anchor", leg.name.clone());
            }
            if delta.len() / dt > max_foot_speed + 1e-7 {
                fault(&mut out, "spatial_foot_speed", leg.name.clone());
            }
        }
        // An unbounded pose is only evidence for visualization, never accepted.
        let g = match solve_leg_bounded(request, constraints(limits)) {
            Ok(g) => g,
            Err(e) => {
                fault(&mut out, "spatial_ik", format!("{} {e:?}", leg.name));
                match solve_leg(hip, foot, outward, Vec3::UP, leg.anatomy) {
                    Ok(g) => g,
                    Err(_) => continue,
                }
            }
        };
        if g.joints[7].dist(foot) > 1e-7 || g.joints.iter().any(|p| !p.is_finite() || p.z < -1e-7) {
            fault(&mut out, "spatial_contact_floor", leg.name.clone());
        }
        for (k, pair) in g.joints.windows(2).enumerate() {
            let (a, b) = (local(pair[0]), local(pair[1]));
            let radius = leg.anatomy.radii[k];
            let pr = rig.prosoma.radii;
            let start = divide(a, pr);
            let end = divide(b, pr);
            if k == 0 && (start.len() > 1.0 + 1e-7 || start.dot(end - start) <= 0.0) {
                fault(
                    &mut out,
                    "spatial_body_clearance",
                    format!("{} invalid coxa", leg.name),
                );
            }
            let pg = capsule_ellipsoid_gap(if k == 0 { b } else { a }, b, radius, pr);
            let ag = capsule_ellipsoid_gap(
                a - rig.abdomen.center,
                b - rig.abdomen.center,
                radius,
                rig.abdomen.radii,
            );
            let gap = match (pg, ag) {
                (Some(x), Some(y)) => x.min(y),
                _ => f64::NEG_INFINITY,
            };
            out.body_gap[i] = out.body_gap[i].min(gap);
            if !gap.is_finite() || gap <= 1e-7 {
                fault(
                    &mut out,
                    "spatial_body_clearance",
                    format!("{}:{k} {gap:.9}", leg.name),
                );
            }
        }
        out.geometry[i] = Some(g);
    }
    let geometry = out.geometry;
    for (i, first) in geometry.iter().enumerate() {
        for (j, second) in geometry.iter().enumerate().skip(i + 1) {
            let (Some(a), Some(b)) = (first, second) else {
                continue;
            };
            for (k, p) in a.joints.windows(2).enumerate() {
                for (l, q) in b.joints.windows(2).enumerate() {
                    let gap = segment_distance(p[0], p[1], q[0], q[1])
                        - rig.legs[i].anatomy.radii[k]
                        - rig.legs[j].anatomy.radii[l];
                    out.gap[i] = out.gap[i].min(gap);
                    out.gap[j] = out.gap[j].min(gap);
                    if out.closest.is_none_or(|v| gap < v.4) {
                        out.closest = Some((i, k, j, l, gap));
                    }
                    if !gap.is_finite() || gap < limits.min_gap {
                        fault(
                            &mut out,
                            "spatial_leg_clearance",
                            format!("{}:{k}/{}:{l} {gap:.9}", rig.legs[i].name, rig.legs[j].name),
                        );
                    }
                }
            }
        }
    }
    let stance: Vec<Vec2> = contacts
        .iter()
        .filter(|c| c.stance)
        .map(|c| c.target.xy())
        .collect();
    if stance.len() < 4
        || !point_in_convex_polygon(
            pose.transform(Vec3::from_xy(rig.com, 0.0)).xy(),
            &convex_hull(&stance),
            1e-9,
        )
    {
        fault(
            &mut out,
            "spatial_support",
            "COM outside stance polygon".into(),
        );
    }
    let up = (Vec3::UP)
        .rotate(0.0, 0.0, -pose.yaw)
        .rotate(0.0, -pose.pitch, 0.0)
        .rotate(-pose.roll, 0.0, 0.0);
    for ellipsoid in [rig.prosoma, rig.abdomen] {
        let r = ellipsoid.radii;
        let extent = Vec3::new(up.x * r.x, up.y * r.y, up.z * r.z).len();
        if pose.transform(ellipsoid.center).z - extent < -1e-7 {
            fault(&mut out, "spatial_body_floor", "body below floor".into());
        }
    }
    out
}
