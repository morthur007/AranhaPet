//! Strict production entry. Historical experimental loaders remain available.
use crate::{envelope::Envelope, invariants::check_envelope_frame};
use serde::{Deserialize, Deserializer};
use spider_core::{Body, BodyLimits, Simulation, Vec2};
use spider_runtime::scenario::{
    fuzz_world_observed, run_scenario_observed_with_body, BodyContourFile, GaitFile, LegFile,
    NavConfigFile, ScenarioArtifacts, ScenarioFile, SpeciesFile,
};
use spider_world::{calculate_r_max, LoadedSpecies, NavConfig};
use std::path::Path;

#[derive(Deserialize)]
struct Canon {
    r_canon: f64,
}
pub fn canonical_reach() -> f64 {
    let data: Canon = ron::from_str(include_str!("../../../species/canon.ron"))
        .expect("versioned canonical radius");
    data.r_canon
}
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub reach_px: f64,
    pub time_scale: f64,
}
impl Default for Size {
    fn default() -> Self {
        Self {
            reach_px: canonical_reach(),
            time_scale: 1.0,
        }
    }
}
impl Size {
    pub fn validate(self) -> Result<(), String> {
        if !self.reach_px.is_finite()
            || self.reach_px <= 0.0
            || self.time_scale.to_bits() != 1.0_f64.to_bits()
        {
            return Err("invalid physical reach or unsupported time_scale (must be 1)".into());
        }
        Ok(())
    }
}
// Bare RON field syntax (body_contour: (...), envelope: (...)), not Some(...).
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpeciesSource {
    nav: NavConfigFile,
    #[serde(default, deserialize_with = "present")]
    body_contour: Option<BodyContourFile>,
    #[serde(default, deserialize_with = "present")]
    envelope: Option<Envelope>,
    #[serde(default)]
    size: Size,
    legs: Vec<LegFile>,
    gait: GaitFile,
    neighbor_pairs: Vec<(String, String)>,
}
fn sidecar<T: serde::de::DeserializeOwned>(path: &Path, dir: &str) -> Result<Option<T>, String> {
    let parent = path.parent().ok_or("species path has no parent")?;
    let file = path.file_name().ok_or("species path has no filename")?;
    let path = parent.join(dir).join(file);
    match std::fs::read_to_string(&path) {
        Ok(text) => ron::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
#[derive(Debug, Clone)]
pub struct CanonicalSpecies {
    loaded: LoadedSpecies,
    size: Size,
    envelope: Envelope,
}
impl CanonicalSpecies {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let source: SpeciesSource = ron::from_str(&text).map_err(|e| e.to_string())?;
        let (contour, envelope) = match (source.body_contour, source.envelope) {
            (Some(c), None) => {
                let envelope = Envelope::from_contour(spider_core::BodyContour {
                    half_length: c.half_length,
                    half_width: c.half_width,
                });
                (c, envelope)
            }
            (None, Some(e)) => {
                let c = e.host_contour();
                (
                    BodyContourFile {
                        half_length: c.half_length,
                        half_width: c.half_width,
                    },
                    e,
                )
            }
            _ => return Err("provide exactly one of body_contour or envelope".into()),
        };
        let mut nav = NavConfig::from(source.nav.clone());
        nav.yaw_table = sidecar(path, "yaw")?;
        nav.motor = sidecar(path, "motor")?;
        let gait = SpeciesFile {
            nav: source.nav,
            body_contour: contour,
            legs: source.legs,
            gait: source.gait,
            neighbor_pairs: source.neighbor_pairs,
        }
        .into();
        Self::with_envelope(LoadedSpecies { gait, nav }, source.size, envelope)
    }
    pub fn new(loaded: LoadedSpecies, size: Size) -> Result<Self, String> {
        let envelope = Envelope::from_contour(loaded.gait.body_contour);
        Self::with_envelope(loaded, size, envelope)
    }
    pub fn with_envelope(
        mut loaded: LoadedSpecies,
        size: Size,
        envelope: Envelope,
    ) -> Result<Self, String> {
        size.validate()?;
        let radius = calculate_r_max(&loaded.gait.legs);
        let reference = canonical_reach();
        if !radius.is_finite() || (radius / reference - 1.0).abs() > 1e-9 {
            return Err(format!("noncanonical species R_max={radius}; expected {reference}; run tools/spider-species normalize --scale-all"));
        }
        loaded.nav.validate()?;
        envelope.validate(&loaded.gait.legs)?;
        loaded.gait.body_contour = envelope.host_contour();
        let mut simulation = Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: loaded.nav.max_accel,
                max_decel: loaded.nav.max_decel,
                max_omega: loaded.nav.max_omega,
            },
            loaded.gait.clone(),
            1.0 / 60.0,
        )?;
        check_envelope_frame(&envelope, &simulation.initial_frame()?)?;
        Ok(Self {
            loaded,
            size,
            envelope,
        })
    }
    pub fn loaded(&self) -> &LoadedSpecies {
        &self.loaded
    }
    pub fn size(&self) -> Size {
        self.size
    }
    pub fn envelope(&self) -> &Envelope {
        &self.envelope
    }
    pub fn run_scenario(&self, scenario: &ScenarioFile) -> Result<ScenarioArtifacts, String> {
        let polygons: Vec<_> = self
            .envelope
            .parts
            .iter()
            .map(crate::envelope::BodyPart::vertices)
            .collect();
        let drawing = spider_world::render::BodyDrawing {
            parts: &polygons,
            reference_diameter: 2.0 * canonical_reach().max(self.envelope.extent()),
        };
        run_scenario_observed_with_body(
            scenario,
            self.loaded.clone(),
            self.envelope.extent(),
            Some(&drawing),
            |frame, _, _, _, _| check_envelope_frame(&self.envelope, frame),
        )
    }
    pub fn run_screen_scenario(
        &self,
        scenario: &crate::fixture::ScreenScenario,
        scale: crate::Scale,
    ) -> Result<ScenarioArtifacts, String> {
        let canon = scenario.to_canonical(scale).map_err(|e| e.to_string())?;
        self.run_scenario(&canon)
    }
    pub fn fuzz(&self, seed: u64, ticks: usize) -> Result<u64, String> {
        fuzz_world_observed(seed, ticks, &self.loaded, self.envelope.extent(), |frame| {
            check_envelope_frame(&self.envelope, frame)
        })
    }
}
