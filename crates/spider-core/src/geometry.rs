//! Geometria plana usada pelas invariantes de suporte e cruzamento.
use crate::Vec2;

const GEOM_EPS: f64 = 1e-9;

/// Fecho convexo em ordem anti-horária/horária consistente com a ordenação x,y.
/// Pontos não finitos são ignorados; pontos repetidos são removidos.
#[must_use]
pub fn convex_hull(points: &[Vec2]) -> Vec<Vec2> {
    let mut sorted: Vec<Vec2> = points.iter().copied().filter(|p| p.is_finite()).collect();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));

    let mut unique = Vec::with_capacity(sorted.len());
    for p in sorted {
        if unique
            .last()
            .is_none_or(|last: &Vec2| last.dist(p) > GEOM_EPS)
        {
            unique.push(p);
        }
    }
    if unique.len() <= 2 {
        return unique;
    }

    let mut lower: Vec<Vec2> = Vec::new();
    for p in unique.iter().copied() {
        while lower.len() >= 2 {
            let n = lower.len();
            let cross = lower[n - 1].sub(lower[n - 2]).cross(p.sub(lower[n - 1]));
            if cross > GEOM_EPS {
                break;
            }
            lower.pop();
        }
        lower.push(p);
    }

    let mut upper: Vec<Vec2> = Vec::new();
    for p in unique.iter().rev().copied() {
        while upper.len() >= 2 {
            let n = upper.len();
            let cross = upper[n - 1].sub(upper[n - 2]).cross(p.sub(upper[n - 1]));
            if cross > GEOM_EPS {
                break;
            }
            upper.pop();
        }
        upper.push(p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Testa se um ponto está dentro ou sobre o fecho convexo.
#[must_use]
pub fn point_in_convex_polygon(point: Vec2, polygon: &[Vec2], tolerance: f64) -> bool {
    if !point.is_finite() || polygon.len() < 3 {
        return false;
    }
    let mut positive = false;
    let mut negative = false;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[(i + 1) % polygon.len()];
        let cross = b.sub(a).cross(point.sub(a));
        if cross > tolerance {
            positive = true;
        } else if cross < -tolerance {
            negative = true;
        }
        if positive && negative {
            return false;
        }
    }
    true
}

fn on_segment(a: Vec2, b: Vec2, p: Vec2, tolerance: f64) -> bool {
    p.x >= a.x.min(b.x) - tolerance
        && p.x <= a.x.max(b.x) + tolerance
        && p.y >= a.y.min(b.y) - tolerance
        && p.y <= a.y.max(b.y) + tolerance
}

fn orientation(a: Vec2, b: Vec2, c: Vec2, tolerance: f64) -> i8 {
    let cross = b.sub(a).cross(c.sub(a));
    if cross > tolerance {
        1
    } else if cross < -tolerance {
        -1
    } else {
        0
    }
}

/// Interseção inclusiva: também detecta toque e sobreposição colinear.
#[must_use]
pub fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2, tolerance: f64) -> bool {
    let o1 = orientation(a, b, c, tolerance);
    let o2 = orientation(a, b, d, tolerance);
    let o3 = orientation(c, d, a, tolerance);
    let o4 = orientation(c, d, b, tolerance);

    if o1 * o2 < 0 && o3 * o4 < 0 {
        return true;
    }
    (o1 == 0 && on_segment(a, b, c, tolerance))
        || (o2 == 0 && on_segment(a, b, d, tolerance))
        || (o3 == 0 && on_segment(c, d, a, tolerance))
        || (o4 == 0 && on_segment(c, d, b, tolerance))
}

/// Distância mínima entre um ponto e um segmento fechado.
#[must_use]
pub fn point_segment_distance(point: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b.sub(a);
    let length_sq = ab.dot(ab);
    let t = if length_sq > 0.0 {
        (point.sub(a).dot(ab) / length_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    point.dist(a.add(ab.scale(t)))
}

/// Distância mínima entre dois segmentos; é zero quando há interseção ou toque.
#[must_use]
pub fn segment_distance(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f64 {
    if segments_intersect(a, b, c, d, GEOM_EPS) {
        return 0.0;
    }
    point_segment_distance(a, c, d)
        .min(point_segment_distance(b, c, d))
        .min(point_segment_distance(c, a, b))
        .min(point_segment_distance(d, a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx_eq;
    use proptest::prelude::*;

    #[test]
    fn hull_discards_inner_and_duplicate_points() {
        let hull = convex_hull(&[
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(0.0, 4.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 0.0),
        ]);
        assert_eq!(hull.len(), 4);
        assert!(point_in_convex_polygon(Vec2::new(2.0, 2.0), &hull, 1e-9));
        assert!(!point_in_convex_polygon(Vec2::new(5.0, 2.0), &hull, 1e-9));
    }

    #[test]
    fn hull_handles_collinear_points() {
        let hull = convex_hull(&[
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, 0.0),
        ]);
        assert_eq!(hull.len(), 2);
    }

    #[test]
    fn segment_distance_measures_gap_and_zero_on_intersection() {
        let d = segment_distance(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(0.0, 6.0),
            Vec2::new(10.0, 6.0),
        );
        assert!(approx_eq(d, 6.0, 1e-12));
        let crossing = segment_distance(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
            Vec2::new(10.0, 0.0),
        );
        assert!(approx_eq(crossing, 0.0, 1e-12));
    }

    #[test]
    fn segment_intersection_handles_crossing_touch_and_separation() {
        assert!(segments_intersect(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0),
            Vec2::new(2.0, 0.0),
            1e-9
        ));
        assert!(segments_intersect(
            Vec2::ZERO,
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(3.0, 0.0),
            1e-9
        ));
        assert!(!segments_intersect(
            Vec2::ZERO,
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(3.0, 0.0),
            1e-9
        ));
    }

    proptest! {
        #[test]
        fn hull_contains_every_input_point_inside_its_bounds(
            x in -1000.0f64..1000.0,
            y in -1000.0f64..1000.0,
            dx in 0.1f64..100.0,
            dy in 0.1f64..100.0,
        ) {
            let pts = [
                Vec2::new(x, y),
                Vec2::new(x + dx, y),
                Vec2::new(x + dx, y + dy),
                Vec2::new(x, y + dy),
            ];
            let hull = convex_hull(&pts);
            prop_assert_eq!(hull.len(), 4);
            prop_assert!(point_in_convex_polygon(
                Vec2::new(x + dx * 0.5, y + dy * 0.5), &hull, 1e-8
            ));
            prop_assert!(approx_eq(hull.iter().map(|p| p.x).fold(f64::INFINITY, f64::min), x, 1e-9));
        }
    }
}
