//! Reduced planar tension network. Units are canonical u, seconds and a
//! deliberately uncalibrated force/mass scale. No compressive springs.
use crate::silk::Material;
use spider_core::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Fixed,
    Mobile,
    Sacrificial,
    Released,
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub position: Vec2,
    pub home: Vec2,
    pub anchor: Anchor,
    velocity: Vec2,
}

impl Node {
    fn fixed(self) -> bool {
        matches!(self.anchor, Anchor::Fixed | Anchor::Sacrificial)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub ends: [usize; 2],
    pub material: Material,
    pub rest: f64,
    pub stiffness: f64,
    pub strength: f64,
    pub tension: f64,
    pub intact: bool,
    pub gumfoot: Option<usize>,
    pub adhesive: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub edge: usize,
    pub fraction: f64,
    pub time: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Pull {
    pub contact: Contact,
    pub force: Vec2,
}

#[derive(Default, Debug)]
pub struct Changes {
    pub broken: Vec<usize>,
    pub released: Vec<usize>,
}

#[derive(Default, Debug)]
pub struct ElasticWeb {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
}

impl ElasticWeb {
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    pub fn node(&mut self, position: Vec2, anchor: Anchor) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            position,
            home: position,
            anchor,
            velocity: Vec2::ZERO,
        });
        id
    }

    /// A deposited strand has a movable junction. Only the substrate-side
    /// half of a gumfoot is sticky. The junction can receive subsequent ties.
    pub fn lay(&mut self, a: usize, b: usize, material: Material) -> Result<usize, String> {
        let x = self.nodes.get(a).ok_or("unknown source")?.position;
        let y = self.nodes.get(b).ok_or("unknown destination")?.position;
        if !x.is_finite() || !y.is_finite() || x.dist(y) < 8.0 {
            return Err("short silk strand".into());
        }
        let middle = self.node(x.lerp(y, 0.5), Anchor::Mobile);
        let gum = (self.nodes[b].anchor == Anchor::Sacrificial).then_some(b);
        self.segment(
            a,
            middle,
            material,
            gum,
            gum.is_none() && material == Material::Capture,
        );
        self.segment(middle, b, material, gum, material == Material::Capture);
        Ok(middle)
    }

    fn segment(
        &mut self,
        a: usize,
        b: usize,
        material: Material,
        gumfoot: Option<usize>,
        adhesive: bool,
    ) {
        let length = self.nodes[a].position.dist(self.nodes[b].position);
        let rest = length * if gumfoot.is_some() { 0.82 } else { 0.96 };
        let (ea, strength) = match material {
            Material::Support => (1800.0, 950.0),
            Material::Capture => (1000.0, 460.0),
        };
        self.edges.push(Edge {
            ends: [a, b],
            material,
            rest,
            stiffness: ea / rest,
            strength,
            tension: 0.0,
            intact: true,
            gumfoot,
            adhesive,
        });
    }

    pub fn point(&self, c: Contact) -> Vec2 {
        let [a, b] = self.edges[c.edge].ends;
        self.nodes[a]
            .position
            .lerp(self.nodes[b].position, c.fraction)
    }

    /// Earliest swept-disc hit, including stationary overlap. Flying prey
    /// are clipped to the interval at which their body touches ground level.
    pub fn sweep(&self, from: Vec2, to: Vec2, radius: f64) -> Option<Contact> {
        if !from.is_finite() || !to.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return None;
        }
        self.edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.intact && e.adhesive)
            .filter_map(|(edge, e)| {
                let [a, b] = e.ends.map(|i| self.nodes[i].position);
                swept_disc(from, to, a, b, radius).map(|(time, fraction)| Contact {
                    edge,
                    fraction,
                    time,
                })
            })
            .min_by(|a, b| a.time.total_cmp(&b.time))
    }

    /// Shortest connected path to a node contacted by the spider.
    pub fn signal_distance(&self, contact: Contact, receiver: usize) -> Option<f64> {
        let e = self.edges.get(contact.edge)?;
        if receiver >= self.nodes.len() || !e.intact {
            return None;
        }
        let p = self.point(contact);
        let mut d = vec![f64::INFINITY; self.nodes.len()];
        let mut seen = vec![false; self.nodes.len()];
        for i in e.ends {
            d[i] = self.nodes[i].position.dist(p);
        }
        while let Some(i) = (0..d.len())
            .filter(|&i| !seen[i] && d[i].is_finite())
            .min_by(|&a, &b| d[a].total_cmp(&d[b]))
        {
            if i == receiver {
                return Some(d[i]);
            }
            seen[i] = true;
            for edge in self
                .edges
                .iter()
                .filter(|e| e.intact && e.ends.contains(&i))
            {
                let j = if edge.ends[0] == i {
                    edge.ends[1]
                } else {
                    edge.ends[0]
                };
                d[j] = d[j].min(d[i] + self.nodes[i].position.dist(self.nodes[j].position));
            }
        }
        None
    }

    /// Damped semi-implicit spring integration. The force applied at a
    /// contact is shared by the endpoints using its barycentric coordinate.
    pub fn step(&mut self, dt: f64, pulls: &[Pull]) -> Changes {
        let mut changes = Changes::default();
        if !dt.is_finite() || dt <= 0.0 || dt > 1.0 / 120.0 {
            return changes;
        }
        let mut force = vec![Vec2::ZERO; self.nodes.len()];
        let mut loaded = vec![false; self.nodes.len()];
        for pull in pulls {
            let Some(edge) = self.edges.get(pull.contact.edge) else {
                continue;
            };
            if !edge.intact || !pull.force.is_finite() {
                continue;
            }
            let [a, b] = edge.ends;
            let t = pull.contact.fraction.clamp(0.0, 1.0);
            force[a] = force[a] + pull.force * (1.0 - t);
            force[b] = force[b] + pull.force * t;
            if let Some(i) = edge.gumfoot {
                loaded[i] = true;
            }
        }
        for (i, edge) in self.edges.iter_mut().enumerate() {
            if !edge.intact {
                continue;
            }
            let [a, b] = edge.ends;
            let delta = self.nodes[b].position - self.nodes[a].position;
            edge.tension = edge.stiffness * (delta.len() - edge.rest).max(0.0);
            if edge.tension > edge.strength {
                edge.intact = false;
                edge.tension = 0.0;
                changes.broken.push(i);
                continue;
            }
            let f = delta.normalized_or_zero() * edge.tension;
            force[a] = force[a] + f;
            force[b] = force[b] - f;
        }
        for (i, (node, f)) in self.nodes.iter_mut().zip(force).enumerate() {
            // Release by the resultant reaction at the sacrificial substrate
            // anchor, not by a prey timer. The base prestress (~220 in these
            // units) lies below the calibrated engineering threshold.
            if loaded[i] && node.anchor == Anchor::Sacrificial && f.len() > 250.0 {
                node.anchor = Anchor::Released;
                changes.released.push(i);
            }
            if !node.fixed() {
                node.velocity = (node.velocity + f * dt) * (-6.0 * dt).exp();
                node.position = node.position + node.velocity * dt;
            }
        }
        changes
    }

    /// Called only after the spider reaches the original substrate point.
    pub fn reanchor(&mut self, node: usize) {
        if self.nodes[node].anchor == Anchor::Released {
            self.nodes[node].position = self.nodes[node].home;
            self.nodes[node].velocity = Vec2::ZERO;
            self.nodes[node].anchor = Anchor::Sacrificial;
        }
    }

    /// A broken segment receives new silk at its actual endpoints.
    pub fn repair(&mut self, id: usize) -> Result<(), String> {
        let edge = self.edges.get_mut(id).ok_or("unknown broken segment")?;
        let [a, b] = edge.ends;
        let length = self.nodes[a].position.dist(self.nodes[b].position);
        if length < 1.0 {
            return Err("degenerate repair".into());
        }
        let ea = edge.stiffness * edge.rest;
        edge.rest = length * if edge.gumfoot.is_some() { 0.82 } else { 0.96 };
        edge.stiffness = ea / edge.rest;
        edge.intact = true;
        edge.tension = 0.0;
        Ok(())
    }
}

fn swept_disc(from: Vec2, to: Vec2, a: Vec2, b: Vec2, r: f64) -> Option<(f64, f64)> {
    let v = to - from;
    let axis = b - a;
    let l2 = axis.dot(axis);
    if l2 < 1e-12 {
        return None;
    }
    let fraction = |p: Vec2| ((p - a).dot(axis) / l2).clamp(0.0, 1.0);
    let mut best = f64::INFINITY;
    let mut candidate = |t: f64| {
        if (0.0..=1.0).contains(&t) && t < best {
            let p = from + v * t;
            if p.dist(a + axis * fraction(p)) <= r + 1e-7 {
                best = t;
            }
        }
    };
    candidate(0.0);
    let vv = v.dot(v);
    if vv > 1e-12 {
        for end in [a, b] {
            let p = from - end;
            let half = p.dot(v);
            let disc = half * half - vv * (p.dot(p) - r * r);
            if disc >= 0.0 {
                candidate((-half - disc.sqrt()) / vv);
            }
        }
        let normal = Vec2::new(-axis.y, axis.x) * l2.sqrt().recip();
        let speed = v.dot(normal);
        if speed.abs() > 1e-12 {
            for side in [-r, r] {
                candidate((side - (from - a).dot(normal)) / speed);
            }
        }
    }
    best.is_finite().then(|| (best, fraction(from + v * best)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn planar_sweep_detects_fast_crossing_and_rejects_miss() {
        let mut web = ElasticWeb::default();
        let a = web.node(Vec2::new(-100., 0.), Anchor::Fixed);
        let b = web.node(Vec2::new(100., 0.), Anchor::Sacrificial);
        web.lay(a, b, Material::Capture).unwrap();
        assert!(web
            .sweep(Vec2::new(50., -100.), Vec2::new(50., 100.), 3.)
            .is_some());
        assert!(web
            .sweep(Vec2::new(150., -100.), Vec2::new(150., 100.), 3.)
            .is_none());
        assert!(web
            .sweep(Vec2::new(-50., -100.), Vec2::new(-50., 100.), 3.)
            .is_none());
    }
    #[test]
    fn gumfoot_retracts_and_transmits_load() {
        let mut web = ElasticWeb::default();
        let a = web.node(Vec2::ZERO, Anchor::Fixed);
        let b = web.node(Vec2::new(100., 0.), Anchor::Sacrificial);
        let m = web.lay(a, b, Material::Capture).unwrap();
        let c = Contact {
            edge: 1,
            fraction: 0.6,
            time: 0.,
        };
        let before = web.point(c);
        let changes = web.step(
            1. / 240.,
            &[Pull {
                contact: c,
                force: Vec2::new(-110., 0.),
            }],
        );
        assert_eq!(changes.released, vec![b]);
        for _ in 0..120 {
            web.step(1. / 240., &[]);
        }
        assert_eq!(web.nodes()[a].position, Vec2::ZERO);
        assert!(web.nodes()[b].position.x < 99.);
        assert!(web.nodes()[m].position.dist(Vec2::new(50., 0.)) > 0.1);
        assert!(web.point(c).dist(before) > 0.1);
        assert!(web.signal_distance(c, a).is_some());
    }
}
