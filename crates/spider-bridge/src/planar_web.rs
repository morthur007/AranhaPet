//! Functional ground-web habitat. The historical vertical-plane laboratory is
//! deliberately kept separate. No motion, prey arrival or capture is scripted.
use crate::{
    procedural_gait::{GroundCommand, ProceduralGait, Species, DT},
    procedural_habitat::{Water, WaterMemory},
    procedural_needs, procedural_senses,
    procedural_web::{WebEvent, WebPhase},
};
use spider_brain::{
    experience::{Brain, Experience, Opportunity, Strategy},
    physiology::{Needs, Physiology},
    senses::{LandmarkKind, Observer, Perception, Visual, WebCue},
};
use spider_core::{biomechanics::Frame3D, rng::Pcg32, vec3::Vec3, Vec2};
use spider_eco::ground::{Kind, Prey, PreyState};
use spider_world::{
    arena::Arena,
    elastic_silk::{Anchor, Contact, ElasticWeb, Pull},
    silk::Material,
    Rect,
};
use std::{
    f64::consts::{PI, TAU},
    path::Path,
};

// Provisional ecological calibration, independent of the 240 Hz motor clock.
const METABOLISM: f64 = 0.20;
const CAPACITY: f64 = 12_000.0;
const MAX_POPULATION: usize = 18;
const SUPPORTS: usize = 4;
const TRAPS: usize = 5;

#[derive(Clone, Copy, Debug)]
struct SiteAnchor {
    point: Vec2,
    used: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobKind {
    Build(usize),
    Repair(usize),
    Rearm(usize),
}
#[derive(Clone, Copy, Debug)]
struct Job {
    source: usize,
    kind: JobKind,
    material: Material,
    heading: f64,
    laying: bool,
    paid: f64,
    last: Vec2,
    age: f64,
}

#[derive(Clone, Debug)]
pub struct Animal {
    pub id: u64,
    pub prey: Prey,
    pub contact: Option<Contact>,
    pub wrapping: f64,
    wear: f64,
    direction: Vec2,
    cooldown: f64,
    turn_in: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Statistics {
    pub spawned: u64,
    pub contacts: u64,
    pub captures: u64,
    pub escaped: u64,
    pub released: u64,
    pub broken: u64,
    pub repaired: u64,
    pub abandoned: u64,
    pub support: usize,
    pub traps: usize,
    pub silk_paid: f64,
    pub wrapped: f64,
    pub max_node_motion: f64,
}

pub struct PlanarWebSession {
    motor: ProceduralGait,
    arena: Arena,
    web: ElasticWeb,
    site: Vec2,
    anchors: Vec<SiteAnchor>,
    hub: Option<usize>,
    job: Option<Job>,
    blocked: Vec<JobKind>,
    phase: WebPhase,
    resume: WebPhase,
    rest_silk: f64,
    drink_resume: WebPhase,
    physiology: Physiology,
    perception: Perception,
    brain: Brain,
    population: Vec<Animal>,
    rng: Pcg32,
    terrain: Pcg32,
    next_id: u64,
    clock: f64,
    first_watch: Option<f64>,
    layout_evaluated: bool,
    active: Option<(u64, WebCue)>,
    response_start: f64,
    water: Option<Water>,
    events: Vec<WebEvent>,
    stats: Statistics,
    feeds: u32,
}

impl PlanarWebSession {
    pub fn load(root: &Path, seed: u64) -> Result<Self, String> {
        let motor = ProceduralGait::load(root, Species::Latrodectus)?;
        let l = motor.rig().body_length_u;
        let mut terrain = Pcg32::new(seed, 0x53495445);
        // Independent terrain patches, not a prescribed tour. Anchors are
        // substrate opportunities, not already laid silk.
        let sites = vec![
            Vec2::new(terrain.range(-100., 100.), terrain.range(-100., 100.)),
            Vec2::new(-4.2 * l, 2.5 * l),
            Vec2::new(4.0 * l, -2.5 * l),
        ];
        let arena = Arena::new(
            Rect::new(Vec2::new(-2100., -1800.), Vec2::new(2100., 1800.))?,
            vec![Rect::new(Vec2::new(820., -1050.), Vec2::new(990., -850.))?],
            sites,
        )?;
        let sense = procedural_senses::profile(Species::Latrodectus);
        Ok(Self {
            motor,
            arena,
            web: ElasticWeb::default(),
            site: Vec2::ZERO,
            anchors: Vec::new(),
            hub: None,
            job: None,
            blocked: Vec::new(),
            phase: WebPhase::Survey,
            resume: WebPhase::Survey,
            rest_silk: 0.,
            drink_resume: WebPhase::Survey,
            physiology: Physiology::new(sense, Some(CAPACITY))?,
            perception: Perception::new(sense, l)?,
            brain: Brain::new(sense, Experience::default()),
            population: Vec::new(),
            rng: Pcg32::new(seed, 0x50524559),
            terrain,
            next_id: 0,
            clock: 0.,
            first_watch: None,
            layout_evaluated: false,
            active: None,
            response_start: 0.,
            water: Some(Water::new(Vec2::new(-160., 120.))),
            events: Vec::new(),
            stats: Statistics::default(),
            feeds: 0,
        })
    }
    pub fn frame(&self) -> &Frame3D {
        self.motor.frame()
    }
    pub fn motor(&self) -> &ProceduralGait {
        &self.motor
    }
    pub fn web(&self) -> &ElasticWeb {
        &self.web
    }
    pub fn phase(&self) -> WebPhase {
        self.phase
    }
    pub fn needs(&self) -> Needs {
        self.physiology.state()
    }
    pub fn brain(&self) -> &Brain {
        &self.brain
    }
    pub fn perception(&self) -> &Perception {
        &self.perception
    }
    pub fn active_cue(&self) -> Option<WebCue> {
        self.active.map(|(_, cue)| cue)
    }
    pub fn events(&self) -> &[WebEvent] {
        &self.events
    }
    pub fn population(&self) -> &[Animal] {
        &self.population
    }
    pub fn stats(&self) -> Statistics {
        self.stats
    }
    pub fn feeds(&self) -> u32 {
        self.feeds
    }
    pub fn silk_remaining(&self) -> f64 {
        self.physiology.silk_available().unwrap_or(0.)
    }
    pub fn clock(&self) -> f64 {
        self.clock
    }
    pub fn with_initial_needs(mut self, initial: Needs) -> Result<Self, String> {
        self.physiology.restore(initial)?;
        Ok(self)
    }
    pub fn with_experience(mut self, experience: Experience) -> Self {
        self.brain = Brain::new(procedural_senses::profile(Species::Latrodectus), experience);
        self
    }
    pub(crate) fn continuous(mut self, water: bool) -> Self {
        if !water {
            self.water = None;
        }
        self
    }
    pub(crate) fn water_memory(&self) -> Option<WaterMemory> {
        self.water.as_ref().map(|w| w.snapshot(self.clock))
    }
    pub(crate) fn restore_water(&mut self, memory: Option<WaterMemory>) -> Result<(), String> {
        match (&mut self.water, memory) {
            (Some(w), Some(m)) => w.restore(m),
            (None, None) => Ok(()),
            _ => Err("water habitat mismatch".into()),
        }
    }
    pub(crate) fn restore_interests(&mut self, places: &[(usize, [f64; 2])]) -> Result<(), String> {
        if places.len() > 64 {
            return Err("too many landmarks".into());
        }
        for &(id, [x, y]) in places {
            let p = Vec2::new(x, y);
            if !p.is_finite() || !self.arena.clear(p, p, 0.) {
                return Err("invalid landmark".into());
            }
            self.perception
                .remember_place(LandmarkKind::Interest, id, p);
        }
        Ok(())
    }
    pub fn drawing(&self) -> Option<(Vec2, Vec2, Material)> {
        let job = self.job.filter(|j| j.laying)?;
        Some((
            self.web.nodes()[job.source].position,
            self.spinneret(),
            job.material,
        ))
    }
    fn spinneret(&self) -> Vec2 {
        let b = self.frame().body;
        b.origin.xy() + self.motor.rig().spinneret.rotate(b.yaw)
    }
    fn mouth(&self) -> Vec2 {
        let b = self.frame().body;
        b.origin.xy() + self.motor.rig().mouth.rotate(b.yaw)
    }

    /// Birth positions and headings depend on habitat RNG, not on the web.
    pub fn admit(&mut self, kind: Kind) {
        self.population
            .retain(|p| p.prey.state != PreyState::Consumed);
        if self.population.len() >= MAX_POPULATION {
            return;
        }
        for _ in 0..24 {
            let p = Vec2::new(self.rng.range(-1350., 1350.), self.rng.range(-1150., 1150.));
            if !self.arena.clear(p, p, 22.) {
                continue;
            }
            let dir = Vec2::from_angle(self.rng.range(-PI, PI));
            let l = self.motor.rig().body_length_u;
            self.population.push(Animal {
                id: self.next_id,
                prey: Prey::sized(
                    kind,
                    p,
                    dir,
                    l * match kind {
                        Kind::Ant => 0.035,
                        Kind::Fly => 0.05,
                        Kind::Cricket => 0.085,
                        Kind::Caterpillar => 0.065,
                    },
                ),
                contact: None,
                wrapping: 0.,
                wear: 0.,
                direction: dir,
                cooldown: 0.,
                turn_in: self.rng.range(1.5, 4.5),
            });
            self.next_id += 1;
            self.stats.spawned += 1;
            break;
        }
    }

    fn contact_pose(&self, point: Vec2, local: Vec2, preferred: f64) -> Option<(Vec2, f64)> {
        let origin = self.frame().body.origin.xy();
        let r = self.motor.rig().r_max;
        [0., 45., -45., 90., -90., 135., -135., 180.]
            .into_iter()
            .find_map(|offset: f64| {
                let yaw = preferred + offset.to_radians();
                let goal = point - local.rotate(yaw);
                self.arena.waypoint(origin, goal, r).map(|_| (goal, yaw))
            })
    }
    fn walk(
        &mut self,
        point: Vec2,
        local: Vec2,
        preferred: f64,
        throttle: f64,
    ) -> Result<bool, String> {
        let Some((goal, yaw)) = self.contact_pose(point, local, preferred) else {
            self.halt()?;
            return Ok(false);
        };
        let body = self.frame().body;
        let origin = body.origin.xy();
        let r = self.motor.rig().r_max;
        let waypoint = self
            .arena
            .waypoint(origin, goal, r)
            .ok_or("route changed during contact")?;
        let delta = waypoint - origin;
        let error = angle_error(yaw, body.yaw);
        let p = self.motor.profile();
        let speed = p.max_speed * throttle * (delta.len() / 45.).min(1.);
        let velocity = if origin.dist(goal) < 3.5 {
            Vec2::ZERO
        } else {
            delta.normalized_or_zero() * speed * (1. - 0.65 * (error.abs() / PI).min(1.))
        };
        self.motor.step_lab_in(
            GroundCommand {
                velocity,
                yaw_rate: if error.abs() < 0.035 {
                    0.
                } else {
                    (4. * error).clamp(-p.max_yaw, p.max_yaw)
                },
            },
            |a, b| self.arena.clear(a, b, r),
        )?;
        let body = self.frame().body;
        Ok((body.origin.xy() + local.rotate(body.yaw)).dist(point) < 8.
            && angle_error(yaw, body.yaw).abs() < 0.09
            && self.motor.actual().velocity.len() < p.max_speed * 0.04
            && self.motor.actual().yaw_rate.abs() < 0.15)
    }
    fn halt(&mut self) -> Result<(), String> {
        let r = self.motor.rig().r_max;
        let arena = &self.arena;
        self.motor
            .step_lab_in(GroundCommand::default(), |a, b| arena.clear(a, b, r))?;
        Ok(())
    }
    fn choose_site(&mut self) {
        let l = self.motor.rig().body_length_u;
        let needs = self.needs();
        let decision = self.brain.choose(Opportunity::WebSite, needs, 0.8);
        self.brain.begin();
        let focused = decision.is_some_and(|d| d.strategy == Strategy::FocusedWeb);
        let origin = self.frame().body.origin.xy();
        let mut sites = self.arena.interests().to_vec();
        sites.sort_by(|a, b| origin.dist(*a).total_cmp(&origin.dist(*b)));
        self.site = sites[usize::from(focused)];
        // Environment supplies irregular, sampled floor anchors. A different
        // seed or selected site changes the reachable set and final network.
        for _ in 0..80 {
            let angle = self.terrain.range(-PI, PI);
            let radius = l * self.terrain.range(
                if focused { 1.3 } else { 1.7 },
                if focused { 2.7 } else { 3.4 },
            );
            let p = self.site + Vec2::from_angle(angle) * radius;
            if self.anchors.iter().all(|a| a.point.dist(p) > 0.52 * l)
                && self
                    .contact_pose(p, self.motor.rig().spinneret, angle)
                    .is_some()
            {
                self.anchors.push(SiteAnchor {
                    point: p,
                    used: false,
                });
            }
            if self.anchors.len() >= 22 {
                break;
            }
        }
    }
    fn destination(&self, job: Job) -> Vec2 {
        match job.kind {
            JobKind::Build(i) => self.anchors[i].point,
            JobKind::Repair(i) => {
                let e = self.web.edges()[i];
                self.web.nodes()[e.ends[1]].position
            }
            JobKind::Rearm(i) => self.web.nodes()[i].home,
        }
    }
    fn plan(&self) -> Option<Job> {
        let hub = self.hub?;
        let origin = self.spinneret();
        // Repair only when no insect is attached to the affected strand.
        if let Some((id, e)) = self.web.edges().iter().enumerate().find(|(i, e)| {
            !e.intact
                && !self.blocked.contains(&JobKind::Repair(*i))
                && self
                    .population
                    .iter()
                    .all(|p| p.contact.is_none_or(|c| c.edge != *i))
        }) {
            let a = self.web.nodes()[e.ends[0]].position;
            let b = self.web.nodes()[e.ends[1]].position;
            if a.dist(b) > 8. {
                return Some(Job {
                    source: e.ends[0],
                    kind: JobKind::Repair(id),
                    material: e.material,
                    heading: (b - a).angle(),
                    laying: false,
                    paid: 0.,
                    last: origin,
                    age: 0.,
                });
            }
        }
        for (id, node) in self
            .web
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, n)| n.anchor == Anchor::Released)
        {
            if self.blocked.contains(&JobKind::Rearm(id))
                || self.population.iter().any(|p| {
                    p.contact
                        .is_some_and(|c| self.web.edges()[c.edge].gumfoot == Some(id))
                })
            {
                continue;
            }
            if let Some(edge) = self
                .web
                .edges()
                .iter()
                .find(|e| e.intact && e.ends.contains(&id))
            {
                let source = if edge.ends[0] == id {
                    edge.ends[1]
                } else {
                    edge.ends[0]
                };
                let a = self.web.nodes()[source].position;
                return Some(Job {
                    source,
                    kind: JobKind::Rearm(id),
                    material: Material::Capture,
                    heading: (node.home - a).angle(),
                    laying: false,
                    paid: 0.,
                    last: origin,
                    age: 0.,
                });
            }
        }
        let support = self.stats.support < SUPPORTS;
        if !support && self.stats.traps >= TRAPS {
            return None;
        }
        let l = self.motor.rig().body_length_u;
        let material = if support {
            Material::Support
        } else {
            Material::Capture
        };
        let mut best: Option<(f64, Job)> = None;
        for (source, node) in self.web.nodes().iter().enumerate() {
            let valid_source = if support {
                node.anchor == Anchor::Fixed
            } else {
                node.anchor == Anchor::Mobile
                    && self.web.edges().iter().any(|e| {
                        e.material == Material::Support && e.ends.contains(&source) && e.intact
                    })
            };
            if !valid_source || (self.stats.support == 0 && source != hub) {
                continue;
            }
            // Limit repeated branching from one junction; avoid filling a single sector.
            let degree = self
                .web
                .edges()
                .iter()
                .filter(|e| e.ends.contains(&source) && e.intact)
                .count();
            if degree >= 4 {
                continue;
            }
            for (i, candidate) in self.anchors.iter().enumerate().filter(|(_, a)| !a.used) {
                if self.blocked.contains(&JobKind::Build(i)) {
                    continue;
                }
                let dist = node.position.dist(candidate.point);
                if !(0.65 * l..=4.0 * l).contains(&dist) {
                    continue;
                }
                let heading = (candidate.point - node.position).angle();
                if !self.arena.clear(node.position, candidate.point, 0.) {
                    continue;
                }
                // Coverage rewards unused sectors and accessible paths, while
                // travel and production costs penalize needless detours.
                let separation = self
                    .anchors
                    .iter()
                    .filter(|a| a.used)
                    .map(|a| a.point.dist(candidate.point))
                    .fold(3. * l, f64::min);
                let cost = origin.dist(node.position) + dist;
                let score = separation * 1.3 + dist * 0.18 - cost * 0.52 - degree as f64 * l * 0.12;
                if best.as_ref().is_none_or(|(old, _)| score > *old) {
                    best = Some((
                        score,
                        Job {
                            source,
                            kind: JobKind::Build(i),
                            material,
                            heading,
                            laying: false,
                            paid: 0.,
                            last: origin,
                            age: 0.,
                        },
                    ));
                }
            }
        }
        best.map(|(_, j)| j)
    }
    fn spend(&mut self, amount: f64) -> bool {
        if self.physiology.spend_silk(amount) {
            self.stats.silk_paid += amount;
            self.brain.charge(amount / 20_000.);
            true
        } else {
            false
        }
    }
    fn rest(&mut self, silk: f64) {
        self.resume = self.phase;
        self.rest_silk = silk;
        self.phase = WebPhase::Rest;
    }
    fn build(&mut self) -> Result<(), String> {
        if self.job.is_none() {
            self.job = self.plan();
        }
        let Some(mut j) = self.job else {
            self.phase = WebPhase::Watch;
            self.first_watch.get_or_insert(self.clock);
            return self.halt();
        };
        j.age += DT;
        let source = self.web.nodes()[j.source].position;
        let destination = self.destination(j);
        let spinneret = self.motor.rig().spinneret;
        if j.age > 45.
            || self.contact_pose(source, spinneret, j.heading).is_none()
            || self
                .contact_pose(destination, spinneret, j.heading)
                .is_none()
        {
            self.blocked.push(j.kind);
            self.stats.abandoned += 1;
            self.job = None;
            self.phase = WebPhase::Watch;
            return self.halt();
        }
        if !j.laying {
            if self.walk(source, spinneret, j.heading, 0.75)? {
                j.laying = true;
                j.last = self.spinneret();
            }
            self.job = Some(j);
            return Ok(());
        }
        if self.silk_remaining() < 12. {
            self.job = Some(j);
            self.rest(80.);
            return self.halt();
        }
        let reached = self.walk(destination, spinneret, j.heading, 0.72)?;
        let now = self.spinneret();
        let amount = now.dist(j.last);
        if !self.spend(amount) {
            return Err("silk reserve exhausted during paid deposition".into());
        }
        j.paid += amount;
        j.last = now;
        if !reached {
            self.job = Some(j);
            return Ok(());
        }
        let extra = (source.dist(destination) - j.paid).max(0.);
        if !self.spend(extra) {
            self.job = Some(j);
            self.rest(extra + 12.);
            return Ok(());
        }
        match j.kind {
            JobKind::Build(i) => {
                let role = if j.material == Material::Support {
                    Anchor::Fixed
                } else {
                    Anchor::Sacrificial
                };
                let node = self.web.node(destination, role);
                self.web.lay(j.source, node, j.material)?;
                self.anchors[i].used = true;
                if role == Anchor::Fixed {
                    self.stats.support += 1;
                } else {
                    self.stats.traps += 1;
                }
                self.perception
                    .remember_place(LandmarkKind::SilkAnchor, node, destination);
                self.events.push(WebEvent::Laid);
            }
            JobKind::Repair(i) => {
                self.web.repair(i)?;
                self.stats.repaired += 1;
                self.events.push(WebEvent::Repaired);
            }
            JobKind::Rearm(i) => {
                self.web.reanchor(i);
                self.stats.repaired += 1;
                self.events.push(WebEvent::Repaired);
            }
        }
        self.job = None;
        Ok(())
    }

    fn environment(&mut self) {
        let hunter = self.frame().body.origin.xy();
        let arena = &self.arena;
        let mut pulls = Vec::new();
        for animal in &mut self.population {
            let prey = &mut animal.prey;
            animal.cooldown = (animal.cooldown - DT).max(0.);
            if let Some(c) = animal.contact {
                if prey.state == PreyState::Held {
                    let magnitude =
                        struggle(prey.kind) / (1. + animal.wrapping / (prey.radius() * TAU));
                    let direction = animal
                        .direction
                        .rotate(0.65 * (self.clock * 9. + animal.id as f64).sin());
                    pulls.push(Pull {
                        contact: c,
                        force: direction * magnitude,
                    });
                }
                continue;
            }
            animal.turn_in -= DT;
            if animal.turn_in <= 0. {
                animal.turn_in = self.rng.range(1.5, 4.5);
                prey.redirect(Vec2::from_angle(prey.heading() + self.rng.range(-1.2, 1.2)));
            }
            let before = prey.position;
            let margin = prey.radius();
            let _ = prey.advance(DT, hunter, |a, b| arena.clear(a, b, margin));
            let after = prey.position;
            if animal.cooldown > 0. || prey.state == PreyState::Consumed {
                continue;
            }
            let radius = prey.radius();
            if let Some((a, b)) = ground_sweep(before, after, radius) {
                if let Some(c) = self.web.sweep(a, b, radius) {
                    self.stats.contacts += 1;
                    self.events.extend([WebEvent::Crossed, WebEvent::Snared]);
                    self.stats.captures += 1;
                    animal.direction = if prey.velocity.len() > 1e-6 {
                        prey.velocity.normalized_or_zero()
                    } else {
                        animal.direction
                    };
                    animal.contact = Some(c);
                    animal.wear = 0.;
                    animal.wrapping = 0.;
                    prey.state = PreyState::Held;
                    prey.position = Vec3::from_xy(self.web.point(c), 0.);
                    prey.velocity = Vec2::ZERO;
                }
            }
        }
        let changes = self.web.step(DT, &pulls);
        self.stats.released += changes.released.len() as u64;
        self.stats.broken += changes.broken.len() as u64;
        for _ in changes.broken {
            self.events.push(WebEvent::Broken);
        }
        for node in self.web.nodes() {
            self.stats.max_node_motion = self
                .stats
                .max_node_motion
                .max(node.position.dist(node.home));
        }
        for animal in &mut self.population {
            let Some(c) = animal.contact else {
                continue;
            };
            if animal.prey.state == PreyState::Consumed {
                animal.contact = None;
                continue;
            }
            let edge = self.web.edges()[c.edge];
            let previous = animal.prey.position.xy();
            let p = self.web.point(c);
            animal.prey.position = Vec3::from_xy(p, 0.);
            animal.prey.velocity = (p - previous) * DT.recip();
            if animal.prey.state == PreyState::Held {
                let adhesion = 250. + animal.wrapping * 2.;
                let load = (struggle(animal.prey.kind) + edge.tension * 0.25) / adhesion;
                animal.wear += DT * (0.025 + 0.26 * load * load + (load - 1.).max(0.));
            }
            if !edge.intact || animal.wear >= 1. {
                animal.contact = None;
                animal.prey.state = PreyState::Escaped;
                animal.cooldown = 0.6;
                self.stats.escaped += 1;
                self.events.push(WebEvent::Escaped);
            }
        }
    }

    fn observe(&mut self) -> Result<(), String> {
        let b = self.frame().body;
        let visual = self
            .population
            .iter()
            .filter(|p| p.prey.state != PreyState::Consumed)
            .map(|p| Visual {
                id: p.id,
                position: p.prey.position,
                velocity: p.prey.velocity,
                class: procedural_senses::prey_class(p.prey.kind),
            })
            .collect::<Vec<_>>();
        self.perception.sample(
            self.clock,
            Observer {
                center: b.origin.xy(),
                heading: b.yaw,
            },
            &visual,
            &[],
            |a, b| self.arena.clear(a, b, 0.),
        )
    }
    fn signal(&mut self) -> Option<(u64, WebCue)> {
        let l = self.motor.rig().body_length_u;
        let mut receivers = Vec::new();
        for leg in self.frame().legs.iter().filter(|leg| leg.stance) {
            let foot = leg.target.xy();
            for edge in self.web.edges().iter().filter(|e| e.intact) {
                let [a, b] = edge.ends.map(|i| self.web.nodes()[i].position);
                let axis = b - a;
                let l2 = axis.dot(axis);
                if l2 < 1e-8 {
                    continue;
                }
                let t = ((foot - a).dot(axis) / l2).clamp(0., 1.);
                let on = a.lerp(b, t);
                // Tactile proximity proxy for a foot contacting a thin filament.
                if foot.dist(on) < 0.09 * l {
                    receivers.push((edge.ends[0], on.dist(a)));
                    receivers.push((edge.ends[1], on.dist(b)));
                }
            }
        }
        if receivers.is_empty() {
            return None;
        }
        let (id, c, d) = self
            .population
            .iter()
            .filter_map(|p| {
                let c = p.contact?;
                (p.prey.state == PreyState::Held).then_some(())?;
                let d = receivers
                    .iter()
                    .filter_map(|&(receiver, offset)| {
                        self.web.signal_distance(c, receiver).map(|d| d + offset)
                    })
                    .min_by(f64::total_cmp)?;
                Some((p.id, c, d))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        let edge = self.web.edges()[c.edge];
        let ends = edge.ends.map(|i| self.web.nodes()[i].position);
        let cue =
            self.perception
                .hear_web(c.edge, ends, self.web.point(c), 1. / (1. + d / (5. * l)))?;
        Some((id, cue))
    }
    fn assess_layout(&mut self, success: bool) {
        if !self.layout_evaluated {
            self.brain.finish(success, if success { 1. } else { 0. });
            self.layout_evaluated = true;
        }
    }
    fn respond(&mut self) -> Result<(), String> {
        let Some((id, cue)) = self.active else {
            self.phase = WebPhase::Watch;
            return self.halt();
        };
        let Some(index) = self
            .population
            .iter()
            .position(|p| p.id == id && p.contact.is_some())
        else {
            if self.layout_evaluated {
                self.brain.finish(false, 0.);
            }
            self.active = None;
            self.phase = WebPhase::Watch;
            return self.halt();
        };
        if self.clock - self.response_start > 25. {
            if self.layout_evaluated {
                self.brain.finish(false, 0.);
            }
            self.active = None;
            self.phase = WebPhase::Watch;
            return self.halt();
        }
        let target = self
            .perception
            .live(id)
            .map_or(cue.position, |e| e.position);
        let deliberate = self
            .brain
            .decision()
            .is_some_and(|d| d.strategy == Strategy::DeliberateWrap);
        let body = self.frame().body;
        let delta = target - body.origin.xy();
        let mouth = self.motor.rig().mouth;
        let heading = if delta.len() > 5. {
            delta.angle()
        } else {
            body.yaw
        };
        let radius = self.population[index].prey.radius();
        let close = self.mouth().dist(self.population[index].prey.position.xy())
            < radius + 0.15 * self.motor.rig().body_length_u;
        if self.phase == WebPhase::Respond || !close {
            let reached =
                self.walk(target, mouth, heading, if deliberate { 0.48 } else { 0.67 })?;
            if close && self.phase == WebPhase::Respond {
                self.phase = WebPhase::Wrap;
            } else if reached {
                // A local scan uses perception, not the true target coordinate.
                let yaw = body.yaw + 0.35;
                self.active = Some((
                    id,
                    WebCue {
                        position: target + Vec2::from_angle(yaw) * cue.uncertainty.min(24.),
                        ..cue
                    },
                ));
            }
            return Ok(());
        }
        self.halt()?;
        if self.phase == WebPhase::Wrap {
            let required = TAU * radius * if deliberate { 3.0 } else { 2.4 };
            let amount = ((if deliberate { 85. } else { 110. }) * DT)
                .min((required - self.population[index].wrapping).max(0.));
            if !self.spend(amount) {
                self.active = None;
                self.phase = WebPhase::Watch;
                return Ok(());
            }
            self.population[index].wrapping += amount;
            self.stats.wrapped += amount;
            if self.population[index].wrapping >= required - 1e-8 {
                self.population[index].prey.state = PreyState::Immobilized;
                self.phase = WebPhase::Feed;
                self.events.push(WebEvent::Immobilized);
            }
        } else if self.phase == WebPhase::Feed {
            let prey = &mut self.population[index].prey;
            let portion = (DT / feeding_time(prey.kind)).min(1. - prey.nutrition);
            prey.nutrition = (prey.nutrition + portion).min(1.);
            self.physiology.meal(portion * nutrition(prey.kind))?;
            if prey.nutrition >= 1. - 1e-8 {
                prey.nutrition = 1.;
                prey.state = PreyState::Consumed;
                self.population[index].contact = None;
                self.feeds += 1;
                self.events.push(WebEvent::Fed);
                if self.layout_evaluated {
                    self.brain.finish(true, 1.);
                } else {
                    self.assess_layout(true);
                }
                self.active = None;
                self.phase = WebPhase::Watch;
            }
        }
        Ok(())
    }

    pub fn step(&mut self) -> Result<(), String> {
        self.events.clear();
        self.clock += DT;
        self.environment();
        self.observe()?;
        let before = self.frame().body;
        if let Some(w) = &mut self.water {
            if before.origin.xy().dist(w.point) < 3. * self.motor.rig().body_length_u
                && self.arena.clear(before.origin.xy(), w.point, 0.)
            {
                w.observe();
                self.perception
                    .remember_place(LandmarkKind::Interest, 200, w.point);
            }
        }
        if matches!(
            self.phase,
            WebPhase::Survey | WebPhase::Weave | WebPhase::Watch | WebPhase::Repair
        ) && self.physiology.needs_rest()
        {
            self.rest(0.);
        }
        if matches!(
            self.phase,
            WebPhase::Survey | WebPhase::Watch | WebPhase::Rest
        ) && self.needs().hydration < 0.50
            && self.water.as_ref().is_some_and(|w| w.available(self.clock))
        {
            self.drink_resume = self.phase;
            self.phase = WebPhase::Drink;
        }
        let action = self.phase;
        match action {
            WebPhase::Survey => {
                if self.anchors.is_empty() {
                    self.choose_site();
                }
                let point = self.site;
                let heading = 0.;
                if self.walk(point, self.motor.rig().spinneret, heading, 0.65)? {
                    let hub = self.web.node(point, Anchor::Fixed);
                    self.hub = Some(hub);
                    self.perception
                        .remember_place(LandmarkKind::SilkAnchor, hub, point);
                    self.phase = WebPhase::Weave;
                }
            }
            WebPhase::Weave | WebPhase::Repair => {
                if self.job.is_none()
                    && self.physiology.wants_food()
                    && self.physiology.can_strike()
                {
                    if let Some((id, cue)) = self.signal() {
                        self.active = Some((id, cue));
                        self.response_start = self.clock;
                        self.events.push(WebEvent::Vibration);
                        if self.layout_evaluated {
                            let needs = self.needs();
                            self.brain.choose(Opportunity::Silk, needs, cue.confidence);
                            self.brain.begin();
                        }
                        self.phase = WebPhase::Respond;
                        self.halt()?;
                    } else {
                        self.build()?;
                    }
                } else {
                    self.build()?;
                }
            }
            WebPhase::Watch => {
                if self.physiology.wants_food() && self.physiology.can_strike() {
                    if let Some((id, cue)) = self.signal() {
                        self.active = Some((id, cue));
                        self.response_start = self.clock;
                        self.events.push(WebEvent::Vibration);
                        if self.layout_evaluated {
                            let needs = self.needs();
                            self.brain.choose(Opportunity::Silk, needs, cue.confidence);
                            self.brain.begin();
                        }
                        self.phase = WebPhase::Respond;
                        self.halt()?;
                        // The current tick still accounts for its physiological cost.
                    }
                }
                if self.phase == WebPhase::Watch {
                    if self.job.is_none() {
                        self.job = self.plan();
                    }
                    if self.job.is_some() {
                        self.phase = WebPhase::Repair;
                        self.halt()?;
                    } else {
                        self.first_watch.get_or_insert(self.clock);
                        let hub = self.hub.ok_or("watch without web hub")?;
                        let point = self.web.nodes()[hub].position;
                        // Put one foot near the hub, rather than waiting with only the spinneret near it.
                        let foot = self.motor.rig().legs[0].home;
                        self.walk(point, foot, 0., 0.65)?;
                        if self.first_watch.is_some_and(|t| self.clock - t > 100.) {
                            self.assess_layout(false);
                        }
                    }
                }
            }
            WebPhase::Respond | WebPhase::Wrap | WebPhase::Feed => self.respond()?,
            WebPhase::Rest => {
                self.halt()?;
                if self.physiology.rested() && self.silk_remaining() >= self.rest_silk {
                    self.phase = self.resume;
                }
            }
            WebPhase::Drink => {
                let point = self.water.as_ref().ok_or("missing water")?.point;
                if self.walk(
                    point,
                    self.motor.rig().mouth,
                    (point - before.origin.xy()).angle(),
                    0.65,
                )? {
                    let amount = self.water.as_mut().ok_or("missing water")?.take(self.clock);
                    self.physiology.drink(amount)?;
                    self.phase = self.drink_resume;
                }
            }
            WebPhase::Done => self.halt()?,
        }
        let effort = procedural_needs::effort(&self.motor, before, self.frame().body);
        let floor: f64 = match action {
            WebPhase::Weave | WebPhase::Repair => 0.14,
            WebPhase::Wrap | WebPhase::Feed => 0.12,
            _ => 0.,
        };
        self.physiology.advance(
            DT * METABOLISM,
            effort.max(floor),
            matches!(action, WebPhase::Rest | WebPhase::Watch) && effort < 0.06,
        )?;
        self.brain.advance(
            DT * if self.layout_evaluated { 1.0 } else { 0.12 },
            effort.max(floor),
        );
        Ok(())
    }
}

fn angle_error(a: f64, b: f64) -> f64 {
    (a - b).sin().atan2((a - b).cos())
}
fn struggle(kind: Kind) -> f64 {
    match kind {
        Kind::Ant => 112.,
        Kind::Fly => 92.,
        Kind::Cricket => 285.,
        Kind::Caterpillar => 70.,
    }
}
fn feeding_time(kind: Kind) -> f64 {
    match kind {
        Kind::Ant => 1.8,
        Kind::Fly => 2.1,
        Kind::Cricket => 3.2,
        Kind::Caterpillar => 3.8,
    }
}
fn nutrition(kind: Kind) -> f64 {
    match kind {
        Kind::Ant => 0.55,
        Kind::Fly => 0.65,
        Kind::Cricket => 0.95,
        Kind::Caterpillar => 1.,
    }
}

/// Ground and low flying bodies are eligible. A fly well above the planar
/// thread never collides; no insect ever needs a negative altitude.
fn ground_sweep(a: Vec3, b: Vec3, r: f64) -> Option<(Vec2, Vec2)> {
    if a.z > r && b.z > r {
        return None;
    }
    if a.z <= r && b.z <= r {
        return Some((a.xy(), b.xy()));
    }
    let t = ((r - a.z) / (b.z - a.z)).clamp(0., 1.);
    let p = a.xy().lerp(b.xy(), t);
    if a.z > r {
        Some((p, b.xy()))
    } else {
        Some((a.xy(), p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ground_and_low_flight_share_contact_geometry() {
        let a = Vec3::new(-10., 0., 0.);
        let b = Vec3::new(10., 0., 0.);
        assert_eq!(ground_sweep(a, b, 2.), Some((a.xy(), b.xy())));
        assert!(ground_sweep(Vec3::new(-10., 0., 12.), Vec3::new(10., 0., 12.), 2.).is_none());
        assert!(ground_sweep(Vec3::new(-10., 0., 12.), b, 2.).is_some());
    }
}
