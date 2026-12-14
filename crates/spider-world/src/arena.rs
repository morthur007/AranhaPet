//! Bounded planar habitat in canonical units.
use crate::geometry::{clip_segment_rect, Rect};
use spider_core::Vec2;

#[derive(Debug, Clone)]
pub struct Arena {
    bounds: Rect,
    obstacles: Vec<Rect>,
    interests: Vec<Vec2>,
}

impl Arena {
    pub fn new(bounds: Rect, obstacles: Vec<Rect>, interests: Vec<Vec2>) -> Result<Self, String> {
        Rect::new(bounds.min, bounds.max)?;
        if obstacles.iter().any(|r| {
            Rect::new(r.min, r.max).is_err() || !bounds.contains(r.min) || !bounds.contains(r.max)
        }) || interests
            .iter()
            .any(|&p| !bounds.contains(p) || obstacles.iter().any(|r| r.contains(p)))
        {
            return Err("obstacle or interest outside free arena".into());
        }
        Ok(Self {
            bounds,
            obstacles,
            interests,
        })
    }

    pub fn obstacles(&self) -> &[Rect] {
        &self.obstacles
    }

    pub fn interests(&self) -> &[Vec2] {
        &self.interests
    }

    pub fn clear(&self, from: Vec2, to: Vec2, margin: f64) -> bool {
        margin.is_finite()
            && margin >= 0.0
            && self
                .bounds
                .inset(margin)
                .is_ok_and(|b| b.contains(from) && b.contains(to))
            && self.obstacles.iter().all(|r| {
                r.expanded(margin)
                    .is_ok_and(|r| clip_segment_rect(from, to, r).is_none())
            })
    }

    /// First point of a shortest visible route via expanded obstacle corners.
    pub fn waypoint(&self, from: Vec2, to: Vec2, margin: f64) -> Option<Vec2> {
        if self.clear(from, to, margin) {
            return Some(to);
        }
        if !self.clear(from, from, margin) || !self.clear(to, to, margin) {
            return None;
        }
        let mut nodes = vec![from, to];
        nodes.extend(
            self.obstacles
                .iter()
                .filter_map(|r| r.expanded(margin + 8.0).ok())
                .flat_map(Rect::corners)
                .filter(|&p| self.clear(p, p, margin)),
        );
        let mut distance = vec![f64::INFINITY; nodes.len()];
        let mut first = vec![None; nodes.len()];
        let mut seen = vec![false; nodes.len()];
        distance[0] = 0.0;
        while let Some(i) = (0..nodes.len())
            .filter(|&i| !seen[i] && distance[i].is_finite())
            .min_by(|&a, &b| distance[a].total_cmp(&distance[b]))
        {
            if i == 1 {
                return first[i];
            }
            seen[i] = true;
            for j in 1..nodes.len() {
                let cost = distance[i] + nodes[i].dist(nodes[j]);
                if !seen[j] && cost < distance[j] && self.clear(nodes[i], nodes[j], margin) {
                    distance[j] = cost;
                    first[j] = if i == 0 { Some(nodes[j]) } else { first[i] };
                }
            }
        }
        None
    }
}
