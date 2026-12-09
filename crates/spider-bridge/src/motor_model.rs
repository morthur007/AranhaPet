//! B4a timing model: empirical stationary-start primitives, never motor commands.
//! No extrapolation or claims about moving entries, corners or arbitrary paths.
use spider_brain::Pace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Primitive {
    Straight,
    FaceCw,
    FaceCcw,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingSample {
    pub primitive: Primitive,
    pub pace: Pace,
    /// Distance in u for Straight; positive degrees for either Face sign.
    pub extent: f64,
    pub arrival_ticks: u64,
    pub settled_ticks: u64,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingPrediction {
    pub arrival_ticks: f64,
    pub settled_ticks: f64,
}
#[derive(Debug)]
pub struct MotorModel {
    samples: Vec<TimingSample>,
}
impl MotorModel {
    pub fn new(samples: Vec<TimingSample>) -> Result<Self, String> {
        for (i, s) in samples.iter().enumerate() {
            if !s.extent.is_finite()
                || s.extent <= 0.0
                || s.arrival_ticks == 0
                || s.settled_ticks < s.arrival_ticks
                || samples[..i]
                    .iter()
                    .any(|a| a.primitive == s.primitive && a.pace == s.pace && a.extent == s.extent)
            {
                return Err("invalid or duplicate empirical motor timing sample".into());
            }
        }
        if samples.is_empty() {
            return Err("empty motor timing table".into());
        }
        Ok(Self { samples })
    }
    pub fn predict(
        &self,
        primitive: Primitive,
        pace: Pace,
        extent: f64,
    ) -> Option<TimingPrediction> {
        if !extent.is_finite() || extent <= 0.0 {
            return None;
        }
        let mut lower: Option<&TimingSample> = None;
        let mut upper: Option<&TimingSample> = None;
        for s in self
            .samples
            .iter()
            .filter(|s| s.primitive == primitive && s.pace == pace)
        {
            if s.extent <= extent && lower.is_none_or(|a| s.extent > a.extent) {
                lower = Some(s);
            }
            if s.extent >= extent && upper.is_none_or(|a| s.extent < a.extent) {
                upper = Some(s);
            }
        }
        let (a, b) = (lower?, upper?);
        let t = if a.extent == b.extent {
            0.0
        } else {
            (extent - a.extent) / (b.extent - a.extent)
        };
        let lerp = |x: u64, y: u64| x as f64 + (y as f64 - x as f64) * t;
        Some(TimingPrediction {
            arrival_ticks: lerp(a.arrival_ticks, b.arrival_ticks),
            settled_ticks: lerp(a.settled_ticks, b.settled_ticks),
        })
    }
}
