//! H1.1: a stationary continuous screen, independent of desktop windows.
//!
//! All lengths are canonical units; x points right and y down. This module
//! validates geometry, never moves a body, foot, prey or motor.
use crate::geometry::Rect;
use spider_core::Vec2;

/// Conservative orientation-independent radial envelope. The caller supplies
/// the actual species bounds, rather than a universal size in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenEnvelope {
    foot_reach: f64,
    body_extent: f64,
    extra: f64,
}

impl ScreenEnvelope {
    pub fn new(foot_reach: f64, body_extent: f64, extra: f64) -> Result<Self, String> {
        if !foot_reach.is_finite()
            || foot_reach <= 0.0
            || !body_extent.is_finite()
            || body_extent < 0.0
            || !extra.is_finite()
            || extra < 0.0
        {
            return Err("invalid continuous screen envelope".into());
        }
        let envelope = Self {
            foot_reach,
            body_extent,
            extra,
        };
        if !envelope.margin().is_finite() {
            return Err("continuous screen margin overflow".into());
        }
        Ok(envelope)
    }

    #[must_use]
    pub fn foot_reach(self) -> f64 {
        self.foot_reach
    }

    /// Retains the B4a-R rounding convention for this migration. The bound
    /// includes planar foot reach and body extent; extra is explicit reserve.
    #[must_use]
    pub fn margin(self) -> f64 {
        self.foot_reach.max(self.body_extent).ceil() + self.extra
    }
}

/// A rectangular physical surface and a conservative center-of-body domain.
/// Construction fails if the selected envelope cannot fit. No window IDs,
/// rails, graph, support transfers, or visibility rules are represented.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContinuousWorld {
    screen: Rect,
    safe_zone: Rect,
    envelope: ScreenEnvelope,
}

impl ContinuousWorld {
    pub fn new(screen: Rect, envelope: ScreenEnvelope) -> Result<Self, String> {
        // Rect has public fields, so revalidate even a manually built value.
        let screen = Rect::new(screen.min, screen.max)?;
        if !screen.width().is_finite() || !screen.height().is_finite() {
            return Err("continuous screen extent overflow".into());
        }
        let margin = envelope.margin();
        let safe_zone = screen.inset(margin)?;
        // Fail closed if the coordinate representation loses the inset.
        if safe_zone.min.x <= screen.min.x
            || safe_zone.min.y <= screen.min.y
            || safe_zone.max.x >= screen.max.x
            || safe_zone.max.y >= screen.max.y
        {
            return Err("continuous screen inset lost to roundoff".into());
        }
        Ok(Self {
            screen,
            safe_zone,
            envelope,
        })
    }

    #[must_use]
    pub fn screen(self) -> Rect {
        self.screen
    }

    #[must_use]
    pub fn safe_zone(self) -> Rect {
        self.safe_zone
    }

    #[must_use]
    pub fn envelope(self) -> ScreenEnvelope {
        self.envelope
    }

    /// Ground points (e.g. prey) are not restricted to the spider center inset.
    #[must_use]
    pub fn contains_ground(self, point: Vec2) -> bool {
        point.is_finite() && self.screen.contains(point)
    }

    #[must_use]
    pub fn contains_center(self, point: Vec2) -> bool {
        point.is_finite()
            && self.safe_zone.contains(point)
            && self.contains_disk(point, self.envelope.margin())
    }

    /// A straight geometric center segment is admissible iff both endpoints
    /// are admissible: the inset is convex. This is NOT motor preflight.
    #[must_use]
    pub fn contains_center_segment(self, from: Vec2, to: Vec2) -> bool {
        self.contains_center(from) && self.contains_center(to)
    }

    /// Check a projected circular footprint against the physical screen.
    /// Difference comparisons avoid overflowing point +/- radius.
    #[must_use]
    pub fn contains_disk(self, center: Vec2, radius: f64) -> bool {
        radius.is_finite()
            && radius >= 0.0
            && self.contains_ground(center)
            && center.x - self.screen.min.x >= radius
            && self.screen.max.x - center.x >= radius
            && center.y - self.screen.min.y >= radius
            && self.screen.max.y - center.y >= radius
    }

    /// XY projection of a constant-radius capsule. In a convex rectangle the
    /// whole segment swept by the disk fits if both endpoint disks fit.
    /// Does not validate z, joints, body/leg collision or swept time intervals.
    #[must_use]
    pub fn contains_capsule(self, from: Vec2, to: Vec2, radius: f64) -> bool {
        self.contains_disk(from, radius) && self.contains_disk(to, radius)
    }

    /// Check a foot in the planar reach envelope and on the physical screen.
    /// Joint limits, collisions and stance continuity remain separate checks.
    #[must_use]
    pub fn contains_foot(self, body: Vec2, foot: Vec2) -> bool {
        self.contains_center(body)
            && self.contains_ground(foot)
            && body.dist(foot) <= self.envelope.foot_reach()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn domain() -> ContinuousWorld {
        ContinuousWorld::new(
            Rect::new(Vec2::new(-100.0, 20.0), Vec2::new(900.0, 720.0)).expect("screen"),
            ScreenEnvelope::new(100.2, 60.0, 4.0).expect("envelope"),
        )
        .expect("domain")
    }

    #[test]
    fn margin_uses_species_bounds_and_legacy_rounding() {
        let world = domain();
        assert_eq!(world.envelope().margin().to_bits(), 105.0_f64.to_bits());
        assert_eq!(world.safe_zone().min, Vec2::new(5.0, 125.0));
        assert_eq!(world.safe_zone().max, Vec2::new(795.0, 615.0));
        let larger_body = ScreenEnvelope::new(100.2, 120.1, 4.0).expect("envelope");
        assert_eq!(larger_body.margin().to_bits(), 125.0_f64.to_bits());
        let smaller = ScreenEnvelope::new(40.0, 30.0, 0.0).expect("envelope");
        let small = ContinuousWorld::new(world.screen(), smaller).expect("domain");
        assert!(small.safe_zone().width() > world.safe_zone().width());
    }

    #[test]
    fn screen_and_center_are_distinct_in_all_directions() {
        let world = domain();
        let safe = world.safe_zone();
        let center = safe.center();
        for point in safe.corners() {
            assert!(world.contains_center_segment(center, point));
            assert!(world.contains_center_segment(point, center));
        }
        for point in [
            Vec2::new(safe.min.x, center.y),
            Vec2::new(safe.max.x, center.y),
            Vec2::new(center.x, safe.min.y),
            Vec2::new(center.x, safe.max.y),
        ] {
            assert!(world.contains_center_segment(center, point));
        }
        for point in world.screen().corners() {
            assert!(world.contains_ground(point));
            assert!(!world.contains_center(point));
            assert!(!world.contains_center_segment(center, point));
        }
        assert!(!world.contains_center(Vec2::new(safe.min.x - 0.001, center.y)));
        assert!(!world.contains_center(Vec2::new(safe.max.x + 0.001, center.y)));
        assert!(!world.contains_center(Vec2::new(center.x, safe.min.y - 0.001)));
        assert!(!world.contains_center(Vec2::new(center.x, safe.max.y + 0.001)));
    }

    #[test]
    fn foot_and_capsule_bounds_do_not_use_center_inset() {
        let world = domain();
        let body = Vec2::new(5.0, 125.0);
        assert!(world.contains_foot(body, Vec2::new(-95.0, 125.0)));
        assert!(!world.contains_foot(body, Vec2::new(-96.0, 125.0)));
        assert!(world.contains_capsule(Vec2::new(-95.0, 25.0), body, 5.0));
        assert!(!world.contains_capsule(Vec2::new(-96.0, 25.0), body, 5.0));
        assert!(!world.contains_disk(body, -1.0));
        assert!(!world.contains_disk(body, f64::NAN));
    }

    #[test]
    fn invalid_geometry_is_rejected_without_relocation() {
        for (reach, body, extra) in [
            (0.0, 1.0, 0.0),
            (f64::NAN, 1.0, 0.0),
            (1.0, -1.0, 0.0),
            (1.0, 1.0, -1.0),
            (1.0, f64::INFINITY, 0.0),
            (f64::MAX, 0.0, f64::MAX),
        ] {
            assert!(ScreenEnvelope::new(reach, body, extra).is_err());
        }
        let envelope = domain().envelope();
        for screen in [
            Rect {
                min: Vec2::ZERO,
                max: Vec2::new(210.0, 1000.0),
            },
            Rect {
                min: Vec2::ZERO,
                max: Vec2::new(f64::NAN, 1000.0),
            },
            Rect {
                min: Vec2::new(1e20, 1e20),
                max: Vec2::new(1e20 + 1e6, 1e20 + 1e6),
            },
        ] {
            assert!(ContinuousWorld::new(screen, envelope).is_err());
        }
        let world = domain();
        for point in [Vec2::new(f64::NAN, 0.0), Vec2::new(0.0, f64::INFINITY)] {
            assert!(!world.contains_ground(point));
            assert!(!world.contains_center(point));
            assert!(!world.contains_capsule(point, world.safe_zone().center(), 0.0));
        }
    }
}
