//! H2.1a: source morphology, separate from the certified locomotor rig.
//! A loaded research profile is NOT a mechanically admitted species.
use serde::Deserialize;
use std::path::Path;

pub const SEGMENTS: [&str; 7] = [
    "coxa",
    "trochanter",
    "femur",
    "patella",
    "tibia",
    "metatarsus",
    "tarsus",
];

/// Millimetres. A missing observation never becomes a numerical zero.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum Length {
    Measured(f64),
    Derived(f64),
    Hypothesis(f64),
    Missing,
}

impl Length {
    pub fn mm(self) -> Option<f64> {
        match self {
            Self::Measured(v) | Self::Derived(v) | Self::Hypothesis(v) => Some(v),
            Self::Missing => None,
        }
    }

    fn valid(self) -> bool {
        self.mm().is_none_or(|v| v.is_finite() && v > 0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Coverage {
    AllSeven,
    FemurToTarsus,
}

/// Published leg measurements (one pair, I through IV). Keep the published
/// total and its coverage: taxonomic tables often omit coxa/trochanter.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegObservation {
    pub segments: [Length; 7],
    pub published_total_mm: f64,
    pub coverage: Coverage,
    pub patella_tibia_mm: Option<f64>,
}

/// Explicit modelling choices; none are inferred from the generic rig.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LegHypotheses {
    pub coxa_mm: Option<f64>,
    pub trochanter_mm: Option<f64>,
    pub patella_share: Option<f64>,
}

impl LegObservation {
    pub fn validate(&self) -> Result<(), String> {
        if !self.published_total_mm.is_finite()
            || self.published_total_mm <= 0.0
            || self.segments.iter().any(|v| !v.valid())
        {
            return Err("invalid leg measurement".into());
        }
        let start = match self.coverage {
            Coverage::AllSeven => 0,
            Coverage::FemurToTarsus => 2,
        };
        let sum = if let Some(combined) = self.patella_tibia_mm {
            if start != 2
                || !combined.is_finite()
                || combined <= 0.0
                || self.segments[3] != Length::Missing
                || self.segments[4] != Length::Missing
            {
                return Err("invalid combined patella/tibia observation".into());
            }
            let femur = self.segments[2].mm().ok_or("missing femur")?;
            let metatarsus = self.segments[5].mm().ok_or("missing metatarsus")?;
            let tarsus = self.segments[6].mm().ok_or("missing tarsus")?;
            femur + combined + metatarsus + tarsus
        } else {
            self.segments[start..]
                .iter()
                .map(|v| v.mm().ok_or("missing segment in published total"))
                .try_fold(0.0, |acc, value| value.map(|v| acc + v))?
        };
        // Published tables round lengths; 0.02 mm is a data consistency
        // tolerance, not an IK or physical clearance threshold.
        if (sum - self.published_total_mm).abs() > 0.02 {
            return Err("published leg total inconsistent with observations".into());
        }
        Ok(())
    }

    /// Resolve only explicitly supplied unknowns and retain their provenance.
    /// The source observation is immutable. No measured/derived segment may
    /// be silently overwritten. Combined length is conserved.
    pub fn complete(&self, h: LegHypotheses) -> Result<[Length; 7], String> {
        self.validate()?;
        let mut out = self.segments;
        for (slot, supplied) in [(0, h.coxa_mm), (1, h.trochanter_mm)] {
            if let Some(v) = supplied {
                if out[slot] != Length::Missing || !v.is_finite() || v <= 0.0 {
                    return Err("invalid or redundant proximal hypothesis".into());
                }
                out[slot] = Length::Hypothesis(v);
            }
        }
        match (self.patella_tibia_mm, h.patella_share) {
            (Some(total), Some(share)) if share.is_finite() && share > 0.0 && share < 1.0 => {
                out[3] = Length::Hypothesis(total * share);
                out[4] = Length::Hypothesis(total * (1.0 - share));
            }
            (None, None) => {}
            _ => return Err("missing or invalid patella/tibia hypothesis".into()),
        }
        if out.iter().any(|v| !v.valid() || v.mm().is_none()) {
            return Err("incomplete seven-segment morphology".into());
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Morphology {
    pub scientific_name: String,
    pub family: String,
    pub specimen: String,
    pub source: String,
    pub body_reference: Length,
    /// Full length, width, height (not ellipsoid semiaxes).
    pub prosoma: [Length; 3],
    pub abdomen: [Length; 3],
    /// Floor to ventral prosoma, in the reference stance, if known.
    pub ground_clearance: Length,
    pub legs: [LegObservation; 4],
}

impl Morphology {
    pub fn parse(text: &str) -> Result<Self, String> {
        let value: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        value.validate()?;
        Ok(value)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text)
    }

    pub fn validate(&self) -> Result<(), String> {
        if [
            &self.scientific_name,
            &self.family,
            &self.specimen,
            &self.source,
        ]
        .iter()
        .any(|s| s.trim().is_empty())
            || !self.body_reference.valid()
            || self.body_reference.mm().is_none()
            || self
                .prosoma
                .iter()
                .chain(&self.abdomen)
                .chain(std::iter::once(&self.ground_clearance))
                .any(|v| !v.valid())
        {
            return Err("invalid morphology metadata or dimensions".into());
        }
        for leg in &self.legs {
            leg.validate()?;
        }
        Ok(())
    }

    /// An explicit body-length reference, not R_max, R_canon or pixel size.
    pub fn scale(&self, body_length_u: f64) -> Result<BodyUnits, String> {
        self.validate()?;
        BodyUnits::new(
            self.body_reference.mm().ok_or("missing body reference")?,
            body_length_u,
        )
    }
}

/// Only spatial conversion. Simulation time remains in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyUnits {
    body_mm: f64,
    body_u: f64,
}

impl BodyUnits {
    pub fn new(body_mm: f64, body_u: f64) -> Result<Self, String> {
        if !body_mm.is_finite()
            || body_mm <= 0.0
            || !body_u.is_finite()
            || body_u <= 0.0
            || !(body_u / body_mm).is_finite()
            || body_u / body_mm <= 0.0
        {
            return Err("invalid body length normalization".into());
        }
        Ok(Self { body_mm, body_u })
    }

    pub fn mm_to_u(self, mm: f64) -> Result<f64, String> {
        finite_product(mm, self.body_u / self.body_mm)
    }

    pub fn bl_to_u(self, bl: f64) -> Result<f64, String> {
        finite_product(bl, self.body_u)
    }

    pub fn u_to_bl(self, u: f64) -> Result<f64, String> {
        let value = u / self.body_u;
        if value.is_finite() && u >= 0.0 {
            Ok(value)
        } else {
            Err("invalid body-relative length".into())
        }
    }

    pub fn leg_to_u(self, segments: [Length; 7]) -> Result<[f64; 7], String> {
        let mut out = [0.0; 7];
        for (slot, segment) in out.iter_mut().zip(segments) {
            if !segment.valid() {
                return Err("invalid segment".into());
            }
            *slot = self.mm_to_u(segment.mm().ok_or("unresolved segment")?)?;
            if *slot <= 0.0 {
                return Err("degenerate normalized segment".into());
            }
        }
        Ok(out)
    }
}

fn finite_product(value: f64, scale: f64) -> Result<f64, String> {
    let out = value * scale;
    if out.is_finite() && value >= 0.0 {
        Ok(out)
    } else {
        Err("invalid normalized length".into())
    }
}
