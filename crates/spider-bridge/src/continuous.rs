//! H1.1 boundary adapter: desktop screen -> canonical continuous geometry.
use crate::{CanonicalSpecies, Scale, ScreenRect};
use spider_world::calculate_r_max;
use spider_world::continuous::{ContinuousWorld, ScreenEnvelope};

/// Reuse the established affine conversion, including translation. The extra
/// reserve is in canonical units, NOT screen pixels. No legacy World is built.
pub fn screen_domain(
    scale: Scale,
    screen: ScreenRect,
    species: &CanonicalSpecies,
    margin_extra_u: f64,
) -> Result<ContinuousWorld, String> {
    let screen = scale.to_canon_rect(screen).map_err(|e| e.to_string())?;
    let envelope = ScreenEnvelope::new(
        calculate_r_max(&species.loaded().gait.legs),
        species.envelope().extent(),
        margin_extra_u,
    )?;
    ContinuousWorld::new(screen, envelope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CanonVec2, ScreenVec2};
    use spider_core::Vec2;
    use spider_world::Rect;
    use std::path::Path;

    #[test]
    fn canonical_domain_is_invariant_to_screen_scale_and_translation() {
        let species = CanonicalSpecies::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron"),
        )
        .expect("generic species");
        let expected = Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).expect("rect");
        for factor in [0.125, 0.25, 0.5, 1.0, 2.0] {
            let translation = ScreenVec2::new(-17.0, 23.0);
            let screen = ScreenRect {
                min: translation,
                max: ScreenVec2::new(-17.0 + 2400.0 * factor, 23.0 + 1800.0 * factor),
            };
            let scale = Scale::new(factor, translation, 1.0, screen, 10.0, 0.0).expect("scale");
            let world = screen_domain(scale, screen, &species, 10.0).expect("domain");
            assert_eq!(world.screen(), expected);
            assert_eq!(world.envelope().margin().to_bits(), 280.0_f64.to_bits());
            assert_eq!(world.safe_zone().min, Vec2::new(280.0, 280.0));
            let goal = CanonVec2::new(1200.0, 900.0);
            assert!(world.contains_center(goal.into_core()));
            let physical = scale.to_screen(goal).expect("physical");
            assert_eq!(scale.to_canon(physical).expect("canonical"), goal);
        }
    }
}
