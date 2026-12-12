//! H2.1b: static candidate rigs. No runtime or locomotion admission.
use crate::{
    compact::constraints,
    morphology::{BodyUnits, LegHypotheses, Length, Morphology},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use serde::Deserialize;
use spider_core::{
    biomechanics::{
        capsule_ellipsoid_gap, segment_distance, solve_leg_bounded, Anatomy, BodyPose3D, Frame3D,
        Leg3D, LegRequest,
    },
    geometry::{convex_hull, point_in_convex_polygon, point_segment_distance},
    ik::two_bone::Bend,
    vec3::Vec3,
    Body, BodyContour, BodyLimits, FrameReport, LegConfig, Simulation, Vec2,
};
use spider_runtime::MarginGuard;
use spider_world::{
    calculate_r_max,
    continuous::{ContinuousWorld, ScreenEnvelope},
    Rect,
};
use std::path::Path;

/// Comparative engineering scale, not a redefinition of canonical reach.
pub const REFERENCE_L: f64 = 164.0;
const EPS: f64 = 1e-7;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairModel {
    pub coxa_mm: Option<f64>,
    pub trochanter_mm: Option<f64>,
    pub patella_share: Option<f64>,
    pub root_x_fraction: f64,
    pub azimuth_deg: f64,
    pub extension: f64,
    /// Bend on the right side (+1 = Right, -1 = Left); left is mirrored.
    pub planar_bend_right: i8,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigModel {
    pub scientific_name: String,
    pub rationale: String,
    pub prosoma_missing_mm: [Option<f64>; 3],
    pub abdomen_missing_mm: [Option<f64>; 3],
    pub ground_clearance_mm: Option<f64>,
    pub abdomen_overlap_bl: f64,
    pub root_surface_fraction: f64,
    pub radii_mm: [f64; 7],
    pub proximal_bend: f64,
    pub distal_bend: f64,
    pub pairs: [PairModel; 4],
}

impl RigModel {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        ron::from_str(&text).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipsoid {
    /// Relative to prosoma center, in neutral body coordinates.
    pub center: Vec3,
    pub radii: Vec3,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RigLeg {
    pub name: String,
    pub pair: usize,
    pub root: Vec3,
    pub home: Vec2,
    pub segments_mm: [Length; 7],
    pub anatomy: Anatomy,
    pub planar: LegConfig,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RigEvidence {
    pub min_reach: f64,
    pub min_capsule_gap: f64,
    pub min_body_gap: f64,
    pub min_body_floor: f64,
    pub min_support_gap: f64,
    pub min_four_support_gap: f64,
}

#[derive(Debug, Clone)]
pub struct ResearchRig {
    pub scientific_name: String,
    pub body_length_u: f64,
    pub units: BodyUnits,
    pub prosoma: Ellipsoid,
    pub abdomen: Ellipsoid,
    pub height: f64,
    pub com: Vec2,
    pub eyes: Vec2,
    pub mouth: Vec2,
    pub spinneret: Vec2,
    pub legs: Vec<RigLeg>,
    pub r_max: f64,
    pub body_extent: f64,
    pub frame: Frame3D,
    pub evidence: RigEvidence,
}

fn resolve(observed: Length, hypothesis: Option<f64>) -> Result<Length, String> {
    match (observed, hypothesis) {
        (Length::Missing, Some(v)) if v.is_finite() && v > 0.0 => Ok(Length::Hypothesis(v)),
        (Length::Missing, _) => Err("unresolved body dimension".into()),
        (v, None) => Ok(v),
        _ => Err("body hypothesis would overwrite observation".into()),
    }
}

fn dimension(units: BodyUnits, measured: Length, missing: Option<f64>) -> Result<f64, String> {
    let mm = resolve(measured, missing)?
        .mm()
        .ok_or("missing dimension")?;
    let u = units.mm_to_u(mm)?;
    if u <= EPS {
        return Err("degenerate rig dimension".into());
    }
    Ok(u)
}

fn radii(
    units: BodyUnits,
    observed: [Length; 3],
    missing: [Option<f64>; 3],
) -> Result<Vec3, String> {
    Ok(Vec3::new(
        dimension(units, observed[0], missing[0])? * 0.5,
        dimension(units, observed[1], missing[1])? * 0.5,
        dimension(units, observed[2], missing[2])? * 0.5,
    ))
}

fn volume_proxy(r: Vec3) -> f64 {
    r.x * r.y * r.z
}

fn screen_extent(e: Ellipsoid) -> f64 {
    // Conservative circumscribed disk, not the neutral stance footprint.
    e.center.xy().len() + e.radii.x.max(e.radii.y)
}

fn divide(p: Vec3, r: Vec3) -> Vec3 {
    Vec3::new(p.x / r.x, p.y / r.y, p.z / r.z)
}

fn support_gap(com: Vec2, points: &[Vec2]) -> Result<f64, String> {
    let hull = convex_hull(points);
    if !point_in_convex_polygon(com, &hull, EPS) {
        return Err("COM outside support polygon".into());
    }
    let gap = hull
        .iter()
        .enumerate()
        .map(|(i, a)| point_segment_distance(com, *a, hull[(i + 1) % hull.len()]))
        .fold(f64::INFINITY, f64::min);
    if !gap.is_finite() || gap <= EPS {
        return Err("degenerate support margin".into());
    }
    Ok(gap)
}

/// Generic B6 screening limits in angular units; length reserves scaled only
/// with the explicit body length. At L=164 these are exactly 8 u and 6 u.
/// They are engineering bounds, NOT measured species joint limits.
fn screening(body_length_u: f64, reference: AuditLimits) -> Result<AuditLimits, String> {
    let ratio = body_length_u / REFERENCE_L;
    if !ratio.is_finite()
        || !(0.25..=4.0).contains(&ratio)
        || reference.min_gap < 6.0
        || reference.min_reach < 8.0
        || !constraints(reference).valid()
        || !reference.min_gap.is_finite()
    {
        return Err("invalid or weakened screening limits".into());
    }
    Ok(AuditLimits {
        min_gap: reference.min_gap * ratio,
        min_reach: reference.min_reach * ratio,
        ..reference
    })
}

impl ResearchRig {
    /// Build exactly one declared neutral posture. No adaptive reduction of
    /// capsule radii, no changed lengths, no automatic fallback to generic.
    pub fn build(
        morphology: &Morphology,
        model: &RigModel,
        body_length_u: f64,
        reference: AuditLimits,
    ) -> Result<Self, String> {
        morphology.validate()?;
        if model.scientific_name != morphology.scientific_name
            || model.rationale.trim().is_empty()
            || !(0.0..=0.05).contains(&model.abdomen_overlap_bl)
            || !(0.9..=1.0).contains(&model.root_surface_fraction)
            || !model
                .pairs
                .windows(2)
                .all(|p| p[0].root_x_fraction > p[1].root_x_fraction)
            || model.pairs.iter().any(|p| {
                !(-0.95..=0.95).contains(&p.root_x_fraction)
                    || !(1.0..=179.0).contains(&p.azimuth_deg)
                    || !(0.70..=0.85).contains(&p.extension)
                    || !matches!(p.planar_bend_right, -1 | 1)
            })
        {
            return Err("invalid rig hypothesis or profile identity".into());
        }
        let limits = screening(body_length_u, reference)?;
        let units = morphology.scale(body_length_u)?;
        let pr = radii(units, morphology.prosoma, model.prosoma_missing_mm)?;
        let ar = radii(units, morphology.abdomen, model.abdomen_missing_mm)?;
        let floor = dimension(
            units,
            morphology.ground_clearance,
            model.ground_clearance_mm,
        )?;
        let height = pr.z + floor;
        let prosoma = Ellipsoid {
            center: Vec3::ZERO,
            radii: pr,
        };
        let abdomen = Ellipsoid {
            center: Vec3::new(
                -pr.x - ar.x + units.bl_to_u(model.abdomen_overlap_bl)?,
                0.0,
                (ar.z - pr.z).max(0.0),
            ),
            radii: ar,
        };
        // Equal-density ellipsoid approximation. Not a measured COM or mass.
        let weight = volume_proxy(ar) / (volume_proxy(pr) + volume_proxy(ar));
        let com = abdomen.center.xy() * weight;
        let mut capsule_radii = [0.0; 7];
        for (r, mm) in capsule_radii.iter_mut().zip(model.radii_mm) {
            *r = units.mm_to_u(mm)?;
        }

        let mut legs = Vec::with_capacity(8);
        let mut spatial = Vec::with_capacity(8);
        let mut min_reach = f64::INFINITY;
        for (side, sign) in [("L", -1.0), ("R", 1.0)] {
            for (i, pair) in model.pairs.iter().enumerate() {
                let completed = morphology.legs[i].complete(LegHypotheses {
                    coxa_mm: pair.coxa_mm,
                    trochanter_mm: pair.trochanter_mm,
                    patella_share: pair.patella_share,
                })?;
                let lengths = units.leg_to_u(completed)?;
                let anatomy = Anatomy {
                    lengths,
                    radii: capsule_radii,
                    proximal_bend: model.proximal_bend,
                    distal_bend: model.distal_bend,
                };
                if !anatomy.validate() {
                    return Err(format!("invalid anatomical chain {side}{}", i + 1));
                }
                let total = lengths.iter().sum::<f64>();
                let x = pair.root_x_fraction;
                let root = Vec3::new(
                    x * pr.x,
                    sign * model.root_surface_fraction * pr.y * (1.0 - x * x).sqrt(),
                    0.0,
                );
                let angle = pair.azimuth_deg.to_radians();
                let outward = Vec3::new(angle.cos(), sign * angle.sin(), 0.0);
                let home = root.xy() + outward.xy() * (total * pair.extension);
                let hip = root + Vec3::new(0.0, 0.0, height);
                let target = Vec3::from_xy(home, 0.0);
                let name = format!("{side}{}", i + 1);
                let geometry = solve_leg_bounded(
                    LegRequest {
                        hip,
                        foot: target,
                        outward,
                        anatomy,
                        previous: None,
                        dt: 1.0 / 60.0,
                    },
                    constraints(limits),
                )
                .map_err(|e| format!("{name} static IK: {e:?}"))?;
                min_reach = min_reach.min(geometry.reach_margin);
                // Virtual two-link proxy. Not an anatomical partition, and
                // not used to infer mechanical power or angular limits.
                let right = side == "R";
                let bend = if (pair.planar_bend_right == 1) == right {
                    Bend::Right
                } else {
                    Bend::Left
                };
                let group = if (i % 2 == 0) != right { "A" } else { "B" };
                let planar = LegConfig {
                    name: name.clone(),
                    hip_local: root.xy(),
                    home_local: home,
                    l1: total * 0.5,
                    l2: total * 0.5,
                    bend,
                    group: group.into(),
                    step_threshold: units.bl_to_u(18.0 / REFERENCE_L)?,
                };
                legs.push(RigLeg {
                    name: name.clone(),
                    pair: i,
                    root,
                    home,
                    segments_mm: completed,
                    anatomy,
                    planar,
                });
                spatial.push(Leg3D {
                    name,
                    target,
                    stance: true,
                    anatomy,
                    geometry: Ok(geometry),
                });
            }
        }
        let origin = Vec3::new(0.0, 0.0, height);
        let min_body_floor = (height - pr.z).min(height + abdomen.center.z - ar.z);
        if !min_body_floor.is_finite() || min_body_floor <= EPS {
            return Err("body intersects ground".into());
        }
        let mut min_body_gap = f64::INFINITY;
        let mut min_capsule_gap = f64::INFINITY;
        for (i, leg) in spatial.iter().enumerate() {
            let g = leg.geometry.as_ref().map_err(|_| "invalid static IK")?;
            if g.joints[7].dist(leg.target) > EPS
                || g.joints.iter().any(|j| !j.is_finite() || j.z < -EPS)
            {
                return Err(format!("{} invalid contact or floor", leg.name));
            }
            for (k, segment) in g.joints.windows(2).enumerate() {
                let a = segment[0] - origin;
                let b = segment[1] - origin;
                let r = leg.anatomy.radii[k];
                let start = divide(a, pr);
                let end = divide(b, pr);
                // Same intentional first-coxa exception as the B6 body gate.
                if k == 0 && (start.len() > 1.0 + EPS || start.dot(end - start) <= 0.0) {
                    return Err(format!("{} invalid coxa attachment", leg.name));
                }
                let prosoma_gap = capsule_ellipsoid_gap(if k == 0 { b } else { a }, b, r, pr)
                    .ok_or("indeterminate prosoma gap")?;
                let abdomen_gap =
                    capsule_ellipsoid_gap(a - abdomen.center, b - abdomen.center, r, ar)
                        .ok_or("indeterminate abdomen gap")?;
                let body_gap = prosoma_gap.min(abdomen_gap);
                if body_gap <= EPS {
                    return Err(format!("{} segment {k} body gap {body_gap}", leg.name));
                }
                min_body_gap = min_body_gap.min(body_gap);
                for other in &spatial[i + 1..] {
                    let og = other.geometry.as_ref().map_err(|_| "invalid static IK")?;
                    for (j, pair) in og.joints.windows(2).enumerate() {
                        let gap = segment_distance(segment[0], segment[1], pair[0], pair[1])
                            - r
                            - other.anatomy.radii[j];
                        if !gap.is_finite() || gap < limits.min_gap {
                            return Err(format!(
                                "{}:{k}/{}:{j} capsule gap {gap}",
                                leg.name, other.name
                            ));
                        }
                        min_capsule_gap = min_capsule_gap.min(gap);
                    }
                }
            }
        }
        let all = legs.iter().map(|l| l.home).collect::<Vec<_>>();
        let min_support_gap = support_gap(com, &all)?;
        let mut min_four_support_gap = f64::INFINITY;
        for group in ["A", "B"] {
            let feet = legs
                .iter()
                .filter(|l| l.planar.group == group)
                .map(|l| l.home)
                .collect::<Vec<_>>();
            min_four_support_gap = min_four_support_gap.min(support_gap(com, &feet)?);
        }

        let planar = legs.iter().map(|l| l.planar.clone()).collect::<Vec<_>>();
        let r_max = calculate_r_max(&planar);
        let body_extent = screen_extent(prosoma).max(screen_extent(abdomen));
        if !r_max.is_finite() || !body_extent.is_finite() {
            return Err("nonfinite rig envelope".into());
        }
        let frame = Frame3D {
            tick: 0,
            body: BodyPose3D {
                origin,
                yaw: 0.0,
                pitch: 0.0,
                roll: 0.0,
                abdomen_pitch: 0.0,
                abdomen_yaw: 0.0,
            },
            legs: spatial,
            issues: Vec::new(),
            min_reach_margin: Some(min_reach),
            min_capsule_clearance: Some(min_capsule_gap),
            max_foot_speed: 0.0,
            max_segment_delta_rad: 0.0,
        };
        let mut audit = Audit::default();
        let mut log = Vec::new();
        audit.observe(&frame, limits, 1.0 / 60.0, &mut log)?;
        if !audit.passed() {
            return Err(format!(
                "static spatial audit: {}",
                String::from_utf8_lossy(&log)
            ));
        }
        Ok(Self {
            scientific_name: morphology.scientific_name.clone(),
            body_length_u,
            units,
            prosoma,
            abdomen,
            height,
            com,
            eyes: Vec2::new(pr.x * 0.85, 0.0),
            mouth: Vec2::new(pr.x, 0.0),
            spinneret: Vec2::new(abdomen.center.x - ar.x, 0.0),
            legs,
            r_max,
            body_extent,
            frame,
            evidence: RigEvidence {
                min_reach,
                min_capsule_gap,
                min_body_gap,
                min_body_floor,
                min_support_gap,
                min_four_support_gap,
            },
        })
    }

    /// Run the actual planar constructor and its initial frame gates at the
    /// reference length only. The certified generic config is a diagnostic
    /// template; the returned frame is NOT a running species or motor profile.
    pub fn planar_probe(&self, template: &CanonicalSpecies) -> Result<FrameReport, String> {
        if self.body_length_u.to_bits() != REFERENCE_L.to_bits() {
            return Err("planar probe requires reference length".into());
        }
        let mut config = template.loaded().gait.clone();
        config.legs = self.legs.iter().map(|l| l.planar.clone()).collect();
        config.body_contour = BodyContour {
            half_length: self.prosoma.radii.x,
            half_width: self.prosoma.radii.y,
        };
        let nav = &template.loaded().nav;
        let mut sim = Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: nav.max_accel,
                max_decel: nav.max_decel,
                max_omega: nav.max_omega,
            },
            config,
            1.0 / 60.0,
        )?;
        let frame = sim.initial_frame()?;
        if !frame.violations.is_empty() || frame.legs.iter().any(|l| !l.stance) {
            return Err(format!("static planar violations: {:?}", frame.violations));
        }
        let envelope = ScreenEnvelope::new(self.r_max, self.body_extent, 10.0)?;
        let edge = envelope.margin() + self.r_max + 100.0;
        let world = ContinuousWorld::new(
            Rect::new(Vec2::new(-edge, -edge), Vec2::new(edge, edge))?,
            envelope,
        )?;
        MarginGuard::validate_continuous(&sim, &frame, &world)?;
        Ok(frame)
    }
}
