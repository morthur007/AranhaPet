//! Neutral-height, anatomically bounded 3D reconstruction of the actual contacts.
use super::{Species, DT};
use spider_bridge::compact::constraints;
use spider_core::{
    biomechanics::{
        capsule_ellipsoid_gap, segment_distance, solve_leg, solve_leg_bounded, LegGeometry,
        LegRequest,
    },
    geometry::{convex_hull, point_in_convex_polygon},
    vec3::Vec3,
    Body, FrameReport, Vec2,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub target: Vec3,
    pub stance: bool,
}
#[derive(Clone)]
pub struct Sample {
    pub contacts: [Contact; 8],
    pub geometry: [Option<LegGeometry>; 8],
    pub reach: [f64; 8],
    pub gap: [f64; 8],
    pub body_gap: [f64; 8],
    pub velocity: [Vec3; 8],
    pub closest: Option<(usize, usize, usize, usize, f64)>,
    pub faults: BTreeSet<&'static str>,
    pub details: Vec<String>,
}
impl Sample {
    fn fault(&mut self, kind: &'static str, detail: String) {
        self.faults.insert(kind);
        self.details.push(format!("{kind}: {detail}"));
    }
    pub fn minimum_gap(&self) -> f64 {
        self.gap.iter().copied().fold(f64::INFINITY, f64::min)
    }
    pub fn minimum_reach(&self) -> f64 {
        self.reach.iter().copied().fold(f64::INFINITY, f64::min)
    }
    pub fn minimum_body_gap(&self) -> f64 {
        self.body_gap.iter().copied().fold(f64::INFINITY, f64::min)
    }
}
pub fn from_frame(
    species: &Species,
    frame: &FrameReport,
    previous: Option<&Sample>,
) -> Result<Sample, String> {
    let mut contacts = [Contact {
        target: Vec3::ZERO,
        stance: true,
    }; 8];
    for (i, leg) in species.rig.legs.iter().enumerate() {
        let p = frame
            .legs
            .iter()
            .find(|p| p.name == leg.name)
            .ok_or("missing frame leg")?;
        contacts[i] = Contact {
            target: Vec3::from_xy(p.foot_world, if p.stance { 0.0 } else { p.swing_height }),
            stance: p.stance,
        };
    }
    Ok(reconstruct(species, frame.body, contacts, previous))
}
fn divide(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x / b.x, a.y / b.y, a.z / b.z)
}

pub fn reconstruct(
    species: &Species,
    body: Body,
    contacts: [Contact; 8],
    previous: Option<&Sample>,
) -> Sample {
    let rig = &species.rig;
    let origin = Vec3::from_xy(body.pos, rig.height);
    let local = |p: Vec3| (p - origin).rotate(0.0, 0.0, -body.heading);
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
        let hip = origin + leg.root.rotate(0.0, 0.0, body.heading);
        let outward = Vec3::from_xy(foot.xy() - hip.xy(), 0.0);
        let request = LegRequest {
            hip,
            foot,
            outward,
            anatomy: leg.anatomy,
            previous: previous.and_then(|p| p.geometry[i]),
            dt: DT,
        };
        let margin = species.legacy.reach[i].nominal_margin(body, foot);
        out.reach[i] = margin;
        if !margin.is_finite() || margin < species.limits.min_reach {
            out.fault("reach_reserve", format!("{} {margin:.9}", leg.name));
        }
        if let Some(old) = previous {
            let delta = foot - old.contacts[i].target;
            out.velocity[i] = delta * (1.0 / DT);
            if old.contacts[i].stance && delta.len() > 1e-9 {
                out.fault("spatial_anchor", leg.name.clone());
            }
            if delta.len() / DT > species.legacy.config.gait.max_foot_speed + 1e-7 {
                out.fault("spatial_foot_speed", leg.name.clone());
            }
        }
        // An unbounded pose is only evidence for visualization, never accepted.
        let g = match solve_leg_bounded(request, constraints(species.limits)) {
            Ok(g) => g,
            Err(e) => {
                out.fault("spatial_ik", format!("{} {e:?}", leg.name));
                match solve_leg(hip, foot, outward, Vec3::UP, leg.anatomy) {
                    Ok(g) => g,
                    Err(_) => continue,
                }
            }
        };
        if g.joints[7].dist(foot) > 1e-7 || g.joints.iter().any(|p| !p.is_finite() || p.z < -1e-7) {
            out.fault("spatial_contact_floor", leg.name.clone());
        }
        for (k, pair) in g.joints.windows(2).enumerate() {
            let (a, b) = (local(pair[0]), local(pair[1]));
            let radius = leg.anatomy.radii[k];
            let pr = rig.prosoma.radii;
            let start = divide(a, pr);
            let end = divide(b, pr);
            if k == 0 && (start.len() > 1.0 + 1e-7 || start.dot(end - start) <= 0.0) {
                out.fault(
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
                out.fault(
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
                    if !gap.is_finite() || gap < species.limits.min_gap {
                        out.fault(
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
            body.pos + rig.com.rotate(body.heading),
            &convex_hull(&stance),
            1e-9,
        )
    {
        out.fault("spatial_support", "COM outside stance polygon".into());
    }
    out
}

pub fn planar_proxy(name: &str) -> bool {
    matches!(name, "leg_clearance" | "leg_crossing")
}
