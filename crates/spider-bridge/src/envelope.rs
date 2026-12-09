//! Canonical body data. Geometry is explicit, never dynamically generated.
use serde::Deserialize;
use spider_core::geometry::{convex_hull, point_in_convex_polygon};
use spider_core::{BodyContour, LegConfig, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum PartKind {
    Cephalothorax,
    Abdomen,
    Chelicerae,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyPart {
    pub kind: PartKind,
    pub polygon: Vec<(f64, f64)>,
    pub hosts_hips: bool,
    pub collides_with_legs: bool,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchors {
    pub eyes: (f64, f64),
    pub mouth: (f64, f64),
    pub spinneret: (f64, f64),
}
fn default_clearance() -> f64 {
    6.0
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub parts: Vec<BodyPart>,
    #[serde(default)]
    pub com_offset: (f64, f64),
    pub anchors: Anchors,
    #[serde(default = "default_clearance")]
    pub body_clearance: f64,
}

pub(crate) fn point(p: (f64, f64)) -> Vec2 {
    Vec2::new(p.0, p.1)
}
impl BodyPart {
    pub fn vertices(&self) -> Vec<Vec2> {
        self.polygon.iter().copied().map(point).collect()
    }
}
impl Envelope {
    pub fn from_contour(contour: BodyContour) -> Self {
        let (x, y) = (contour.half_length, contour.half_width);
        Self {
            parts: vec![BodyPart {
                kind: PartKind::Cephalothorax,
                polygon: vec![(-x, -y), (x, -y), (x, y), (-x, y)],
                hosts_hips: true,
                collides_with_legs: true,
            }],
            com_offset: (0.0, 0.0),
            anchors: Anchors {
                eyes: (x, 0.0),
                mouth: (x, 0.0),
                spinneret: (-x, 0.0),
            },
            body_clearance: default_clearance(),
        }
    }
    pub fn extent(&self) -> f64 {
        self.parts
            .iter()
            .flat_map(BodyPart::vertices)
            .map(Vec2::len)
            .fold(0.0, f64::max)
    }
    /// Legacy rectangular host check remains as a conservative bounding box;
    /// the polygon check below is the authoritative additional host check.
    pub fn host_contour(&self) -> BodyContour {
        let mut contour = BodyContour {
            half_length: 0.0,
            half_width: 0.0,
        };
        for p in self
            .parts
            .iter()
            .filter(|p| p.hosts_hips)
            .flat_map(BodyPart::vertices)
        {
            contour.half_length = contour.half_length.max(p.x.abs());
            contour.half_width = contour.half_width.max(p.y.abs());
        }
        contour
    }
    pub fn validate(&self, legs: &[LegConfig]) -> Result<(), String> {
        if self.parts.is_empty() || !self.body_clearance.is_finite() || self.body_clearance < 6.0 {
            return Err("check_envelope_valid: missing parts or clearance below 6 u".into());
        }
        if !self.parts.iter().any(|p| p.hosts_hips) {
            return Err("check_envelope_valid: no host part".into());
        }
        let mut all = Vec::new();
        let mut polygons = Vec::new();
        for part in &self.parts {
            let vertices = part.vertices();
            if vertices.len() < 3
                || vertices.iter().any(|p| !p.is_finite())
                || convex_hull(&vertices).len() != vertices.len()
            {
                return Err(format!(
                    "check_envelope_valid: degenerate/nonconvex {:?}",
                    part.kind
                ));
            }
            // Every vertex must be on the same side of every oriented edge.
            // This also rejects a self-intersecting ordering of hull vertices.
            let orientation = (vertices[1] - vertices[0])
                .cross(vertices[2] - vertices[1])
                .signum();
            if orientation == 0.0 {
                return Err("check_envelope_valid: zero area".into());
            }
            for i in 0..vertices.len() {
                let a = vertices[i];
                let b = vertices[(i + 1) % vertices.len()];
                if vertices
                    .iter()
                    .any(|p| (b - a).cross(*p - a) * orientation < -1e-9)
                {
                    return Err(format!(
                        "check_envelope_valid: unordered polygon {:?}",
                        part.kind
                    ));
                }
            }
            all.extend(vertices.iter().copied());
            polygons.push(vertices);
        }
        if !self.extent().is_finite() {
            return Err("check_envelope_valid: nonfinite extent".into());
        }
        for anchor in [
            self.anchors.eyes,
            self.anchors.mouth,
            self.anchors.spinneret,
        ] {
            if !polygons
                .iter()
                .any(|p| point_in_convex_polygon(point(anchor), p, 1e-9))
            {
                return Err("check_envelope_valid: anchor outside body".into());
            }
        }
        if !point_in_convex_polygon(point(self.com_offset), &convex_hull(&all), 1e-9) {
            return Err("check_envelope_valid: COM outside body hull".into());
        }
        for leg in legs {
            if !self
                .parts
                .iter()
                .zip(&polygons)
                .any(|(part, p)| part.hosts_hips && point_in_convex_polygon(leg.hip_local, p, 1e-9))
            {
                return Err(format!("check_hip_inside_host: {}", leg.name));
            }
        }
        Ok(())
    }
}
