//! Strict production entry. Historical experimental loaders remain available.
use serde::Deserialize;
use spider_world::{calculate_r_max, load_species, LoadedSpecies};
use std::path::Path;

#[derive(Deserialize)]
struct Canon { r_canon: f64 }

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
        Self { reach_px: canonical_reach(), time_scale: 1.0 }
    }
}

impl Size {
    pub fn validate(self) -> Result<(), String> {
        if !self.reach_px.is_finite() || self.reach_px <= 0.0 || self.time_scale.to_bits() != 1.0_f64.to_bits() {
            return Err("invalid physical reach or unsupported time_scale (must be 1)".into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct SizeFields {
    #[serde(default)]
    size: Size,
}

#[derive(Debug, Clone)]
pub struct CanonicalSpecies {
    loaded: LoadedSpecies,
    size: Size,
}

impl CanonicalSpecies {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let fields: SizeFields = ron::from_str(&text).map_err(|e| e.to_string())?;
        Self::new(load_species(path)?, fields.size)
    }

    pub fn new(loaded: LoadedSpecies, size: Size) -> Result<Self, String> {
        size.validate()?;
        let radius = calculate_r_max(&loaded.gait.legs);
        let reference = canonical_reach();
        if !radius.is_finite() || (radius / reference - 1.0).abs() > 1e-9 {
            return Err(format!("noncanonical species R_max={radius}; expected {reference}; run tools/spider-species normalize --scale-all"));
        }
        loaded.nav.validate()?;
        Ok(Self { loaded, size })
    }

    pub fn loaded(&self) -> &LoadedSpecies { &self.loaded }
    pub fn size(&self) -> Size { self.size }
}
