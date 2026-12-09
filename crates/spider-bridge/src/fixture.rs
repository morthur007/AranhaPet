//! Adapter for deterministic world fixtures. The wrapper marks external units;
//! only the bridge may convert them into a canonical ScenarioFile.
use crate::{CanonVec2, Scale, ScaleError, ScreenVec2};
use spider_world::scenario::{PointFile, RectFile, ScenarioFile};

#[derive(Debug, Clone)]
pub struct ScreenScenario(ScenarioFile);

fn point(scale: Scale, p: &mut PointFile, outward: bool) -> Result<(), ScaleError> {
    let (x, y) = if outward {
        scale.to_screen(CanonVec2::new(p.x, p.y))?.xy()
    } else {
        let p = scale.to_canon(ScreenVec2::new(p.x, p.y))?.into_core();
        (p.x, p.y)
    };
    p.x = x;
    p.y = y;
    Ok(())
}
fn rect(scale: Scale, r: &mut RectFile, outward: bool) -> Result<(), ScaleError> {
    point(scale, &mut r.min, outward)?;
    point(scale, &mut r.max, outward)
}
fn convert(scale: Scale, mut f: ScenarioFile, outward: bool) -> Result<ScenarioFile, ScaleError> {
    let linear = |v| {
        if outward {
            scale.linear_to_screen(v)
        } else {
            scale.linear_to_canon(v)
        }
    };
    rect(scale, &mut f.world.screen, outward)?;
    for w in &mut f.world.windows {
        rect(scale, &mut w.rect, outward)?;
    }
    f.world.rail_offset = linear(f.world.rail_offset)?;
    f.world.margin_extra = linear(f.world.margin_extra)?;
    point(scale, &mut f.start, outward)?;
    f.command.s = linear(f.command.s)?;
    for a in &mut f.actions {
        a.dx = linear(a.dx)?;
        a.dy = linear(a.dy)?;
        if let Some(r) = &mut a.rect {
            rect(scale, r, outward)?;
        }
    }
    f.cross_track_limit = linear(f.cross_track_limit)?;
    f.expected_frame_delta_min = linear(f.expected_frame_delta_min)?;
    Ok(f)
}
impl ScreenScenario {
    /// Explicitly label a fixture read from a screen-pixel source.
    pub fn from_screen_file(file: ScenarioFile) -> Self {
        Self(file)
    }
    pub fn from_canonical_fixture(
        scale: Scale,
        fixture: &ScenarioFile,
    ) -> Result<Self, ScaleError> {
        convert(scale, fixture.clone(), true).map(Self)
    }
    pub fn to_canonical(&self, scale: Scale) -> Result<ScenarioFile, ScaleError> {
        convert(scale, self.0.clone(), false)
    }
}
