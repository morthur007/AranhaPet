//! Reduced planar silk mechanics. Free prey can strike strands only at Z=0.
use spider_core::{geometry::point_segment_distance, vec3::Vec3, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    Support,
    Capture,
}

impl Material {
    fn properties(self) -> (f64, f64, f64, f64) {
        // Engineering coefficients in arena units: modulus, area, breaking
        // force and adhesion. The thinner capture strand is the sticky one.
        match self {
            Self::Support => (28.0, 0.3, 3.2, 0.0),
            Self::Capture => (17.0, 0.18, 1.25, 0.92),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Support => "support",
            Self::Capture => "capture",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thread {
    pub ends: [usize; 2],
    pub material: Material,
    pub length: f64,
    pub stiffness: f64,
    pub tension: f64,
    pub strength: f64,
    pub adhesion: f64,
    pub condition: f64,
}

impl Thread {
    const PRESTRAIN: f64 = 0.035;

    pub fn intact(self) -> bool {
        self.condition > 0.0
    }

    fn resting_tension(self) -> f64 {
        self.stiffness * self.length * Self::PRESTRAIN
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Crossing {
    Caught { edge: usize, point: Vec2 },
    Broken { edge: usize, point: Vec2 },
    Slipped { edge: usize, point: Vec2 },
}

impl Crossing {
    pub fn edge(self) -> usize {
        match self {
            Self::Caught { edge, .. } | Self::Broken { edge, .. } | Self::Slipped { edge, .. } => {
                edge
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Web {
    nodes: Vec<Vec2>,
    threads: Vec<Thread>,
}

impl Web {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn nodes(&self) -> &[Vec2] {
        &self.nodes
    }

    pub fn threads(&self) -> &[Thread] {
        &self.threads
    }

    pub fn anchor(&mut self, at: Vec2) -> Result<usize, String> {
        if !at.is_finite() {
            return Err("nonfinite silk anchor".into());
        }
        if let Some(existing) = self.nodes.iter().position(|p| p.dist(at) <= 1e-8) {
            return Ok(existing);
        }
        self.nodes.push(at);
        Ok(self.nodes.len() - 1)
    }

    pub fn connect(&mut self, a: usize, b: usize, material: Material) -> Result<usize, String> {
        let start = self.nodes.get(a).ok_or("unknown silk anchor")?;
        let end = self.nodes.get(b).ok_or("unknown silk anchor")?;
        let length = start.dist(*end);
        if !length.is_finite()
            || length <= 1e-8
            || self
                .threads
                .iter()
                .any(|t| t.ends == [a, b] || t.ends == [b, a])
        {
            return Err("degenerate or duplicate silk strand".into());
        }
        let (modulus, area, strength, adhesion) = material.properties();
        let mut thread = Thread {
            ends: [a, b],
            material,
            length,
            stiffness: modulus * area / length,
            strength,
            adhesion,
            condition: 1.0,
            tension: 0.0,
        };
        thread.tension = thread.resting_tension();
        self.threads.push(thread);
        Ok(self.threads.len() - 1)
    }

    pub fn repair(&mut self, edge: usize) -> Result<(), String> {
        let strand = self.threads.get_mut(edge).ok_or("unknown silk strand")?;
        strand.condition = 1.0;
        strand.tension = strand.resting_tension();
        Ok(())
    }

    pub fn relax(&mut self, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for strand in self.threads.iter_mut().filter(|strand| strand.intact()) {
            let rest = strand.resting_tension();
            strand.tension = rest + (strand.tension - rest) * (-14.0 * dt).exp();
        }
    }

    /// Sweep a trajectory through Z=0, then look for a real strand within
    /// the projected contact radius. A sample already on Z=0 is not a new hit.
    pub fn cross(&mut self, from: Vec3, to: Vec3, radius: f64, impact: f64) -> Option<Crossing> {
        if !from.is_finite()
            || !to.is_finite()
            || from.z == 0.0
            || !radius.is_finite()
            || radius < 0.0
            || !impact.is_finite()
            || impact < 0.0
            || (to.z != 0.0 && from.z.is_sign_positive() == to.z.is_sign_positive())
        {
            return None;
        }
        let t = from.z.abs() / (from.z.abs() + to.z.abs());
        let point = from.xy().lerp(to.xy(), t);
        let (edge, distance) = self
            .threads
            .iter()
            .enumerate()
            .filter(|(_, s)| s.intact())
            .map(|(i, s)| {
                (
                    i,
                    point_segment_distance(point, self.nodes[s.ends[0]], self.nodes[s.ends[1]]),
                )
            })
            .filter(|(_, d)| *d <= radius)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))?;
        let strand = &mut self.threads[edge];
        strand.tension += impact + strand.stiffness * (radius - distance);
        if strand.tension >= strand.condition * strand.strength {
            strand.tension = 0.0;
            strand.condition = 0.0;
            return Some(Crossing::Broken { edge, point });
        }
        let catches = strand.adhesion * strand.condition > impact;
        strand.condition = (strand.condition - impact * 0.045).max(0.05);
        if catches {
            Some(Crossing::Caught { edge, point })
        } else {
            Some(Crossing::Slipped { edge, point })
        }
    }

    /// Shortest signal path via intact strands, starting at an endpoint of
    /// the struck strand. A break pulse can leave through either endpoint.
    pub fn signal_distance(&self, edge: usize, receiver: usize, impact: Vec2) -> Option<f64> {
        let strand = self.threads.get(edge)?;
        let mut distance = vec![f64::INFINITY; self.nodes.len()];
        let mut seen = vec![false; self.nodes.len()];
        for node in strand.ends {
            distance[node] = self.nodes[node].dist(impact);
        }
        while let Some(i) = (0..self.nodes.len())
            .filter(|&i| !seen[i] && distance[i].is_finite())
            .min_by(|&a, &b| distance[a].total_cmp(&distance[b]))
        {
            if i == receiver {
                return Some(distance[i]);
            }
            seen[i] = true;
            for strand in self
                .threads
                .iter()
                .filter(|strand| strand.intact() && strand.ends.contains(&i))
            {
                let next = if strand.ends[0] == i {
                    strand.ends[1]
                } else {
                    strand.ends[0]
                };
                distance[next] = distance[next].min(distance[i] + strand.length);
            }
        }
        None
    }
}
