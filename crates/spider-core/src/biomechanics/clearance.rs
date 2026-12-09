use crate::vec3::Vec3;

fn point_segment(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let d = b - a;
    let n = d.dot(d);
    if n <= 1e-20 {
        return p.dist(a);
    }
    p.dist(a + d * ((p - a).dot(d) / n).clamp(0.0, 1.0))
}

/// Distance between finite segments, including degenerate and parallel cases.
/// Boundary minima are checked first; the interior stationary point is added
/// only when both parameters lie inside their segments.
pub fn segment_distance(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f64 {
    let mut best = point_segment(a, c, d)
        .min(point_segment(b, c, d))
        .min(point_segment(c, a, b))
        .min(point_segment(d, a, b));
    let u = b - a;
    let v = d - c;
    let w = a - c;
    let aa = u.dot(u);
    let bb = u.dot(v);
    let cc = v.dot(v);
    let dd = u.dot(w);
    let ee = v.dot(w);
    let det = u.cross(v).dot(u.cross(v));
    if det > 0.0 {
        let s = (bb * ee - cc * dd) / det;
        let t = (aa * ee - bb * dd) / det;
        if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
            best = best.min((w + u * s - v * t).len());
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skew_crossing_and_degenerate() {
        let a = Vec3::new(-1.0, 0.0, 0.0);
        let b = Vec3::new(1.0, 0.0, 0.0);
        let c = Vec3::new(0.0, -1.0, 2.0);
        let d = Vec3::new(0.0, 1.0, 2.0);
        assert!((segment_distance(a, b, c, d) - 2.0).abs() < 1e-12);
        assert!(segment_distance(a, b, c - Vec3::UP * 2.0, d - Vec3::UP * 2.0) < 1e-12);
        assert!((segment_distance(a, a, b, b) - 2.0).abs() < 1e-12);
    }
}
