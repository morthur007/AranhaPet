//! Autonomous planar cobweb construction, signal-driven response and repair.
use crate::procedural_gait::{GroundCommand, ProceduralGait, Species};
use crate::{
    procedural_habitat::{Water, WaterMemory},
    procedural_needs, procedural_senses,
};
use spider_brain::experience::{Brain, Decision, Experience, Opportunity, Outcome, Strategy};
use spider_brain::physiology::{Needs, Physiology};
use spider_brain::senses::{LandmarkKind, Observer, Perception, Visual, WebCue};
use spider_core::{biomechanics::Frame3D, Vec2};
use spider_eco::{
    cross_plane::{Visitor, VisitorState},
    ground::Kind,
};
use spider_world::{
    arena::Arena,
    silk::{Crossing, Material, Web},
    Rect,
};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebPhase {
    Survey,
    Rest,
    Drink,
    Weave,
    Watch,
    Respond,
    Wrap,
    Feed,
    Repair,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebEvent {
    Laid,
    Crossed,
    Bypassed,
    Snared,
    Escaped,
    Broken,
    Vibration,
    Repaired,
    Immobilized,
    Fed,
}

#[derive(Clone, Copy)]
struct Visit {
    node: usize,
    material: Option<Material>,
}

// A structural perimeter and four spokes support an irregular sticky ring.
const OFFSETS: [[f64; 2]; 9] = [
    [0.0, 0.0],
    [-220.0, -145.0],
    [240.0, -125.0],
    [200.0, 170.0],
    [-190.0, 200.0],
    [-118.0, -72.0],
    [126.0, -58.0],
    [106.0, 98.0],
    [-102.0, 112.0],
];

const TOUR: [(usize, bool); 21] = [
    (5, true),
    (1, true),
    (2, true),
    (3, true),
    (4, true),
    (1, true),
    (5, false),
    (6, true),
    (2, true),
    (6, false),
    (0, true),
    (7, true),
    (3, true),
    (7, false),
    (8, true),
    (4, true),
    (8, false),
    (0, true),
    (5, false),
    (8, true),
    (0, false),
];
// The inner ring is completed by 5–6, 7–8, 8–5 and 6–7. The final link is
// approached from the hub via the existing spokes.
const LINK: [(usize, bool); 3] = [(6, false), (7, true), (0, false)];

const WAVES: [(f64, Kind, Vec2, f64, f64); 3] = [
    (0.16, Kind::Fly, Vec2::new(-32.0, 266.0), 0.24, 1.0),
    (1.22, Kind::Cricket, Vec2::new(4.0, -65.0), 1.45, -1.0),
    (4.10, Kind::Ant, Vec2::new(2.0, 105.0), 0.29, 1.0),
];

#[derive(Clone, Copy)]
struct Signal {
    due: f64,
    crossing: Crossing,
    prey: usize,
    strength: f64,
}

#[derive(Clone, Copy)]
struct Response {
    cue: WebCue,
    prey: usize,
}

pub struct WebSession {
    motor: ProceduralGait,
    arena: Arena,
    web: Web,
    phase: WebPhase,
    site: Vec2,
    layout: Option<Decision>,
    layout_outcome: Option<Outcome>,
    visits: Vec<Visit>,
    nodes: [Option<usize>; 9],
    last_node: usize,
    next_visit: usize,
    physiology: Physiology,
    brain: Brain,
    rest_resume: Option<(WebPhase, f64)>,
    events: Vec<WebEvent>,
    visitors: Vec<Visitor>,
    signals: Vec<Signal>,
    active: Option<Response>,
    perception: Perception,
    repair_end: bool,
    clock: f64,
    first_watch: Option<f64>,
    next_wave: usize,
    feeds: u32,
    continuous: bool,
    water: Option<Water>,
    drink_resume: WebPhase,
    response_started: f64,
}

impl WebSession {
    pub fn load(root: &Path) -> Result<Self, String> {
        let motor = ProceduralGait::load(root, Species::Latrodectus)?;
        let arena = Arena::new(
            Rect::new(Vec2::new(-1850.0, -1550.0), Vec2::new(1850.0, 1550.0))?,
            vec![Rect::new(
                Vec2::new(670.0, -820.0),
                Vec2::new(840.0, -650.0),
            )?],
            vec![Vec2::ZERO, Vec2::new(30.0, 18.0)],
        )?;
        let radius = motor.rig().r_max;
        let perception = Perception::new(
            procedural_senses::profile(Species::Latrodectus),
            motor.rig().body_length_u,
        )?;
        for (&site, strategy) in arena
            .interests()
            .iter()
            .zip([Strategy::WideWeb, Strategy::FocusedWeb])
        {
            if (0..OFFSETS.len()).any(|node| {
                let p = site + Self::offset(node, strategy) - motor.rig().spinneret;
                arena
                    .waypoint(motor.frame().body.origin.xy(), p, radius)
                    .is_none()
            }) {
                return Err("no route to a web anchor in the laboratory layout".into());
            }
        }
        let site = arena.interests()[0];
        let mut visits = Vec::new();
        let mut from = 0;
        for (node, weave) in TOUR.into_iter().chain(LINK) {
            let capture = from >= 5 && node >= 5;
            let material = weave.then_some(if capture {
                Material::Capture
            } else {
                Material::Support
            });
            visits.push(Visit { node, material });
            from = node;
        }
        Ok(Self {
            motor,
            arena,
            web: Web::new(),
            phase: WebPhase::Survey,
            site,
            layout: None,
            layout_outcome: None,
            visits,
            nodes: [None; 9],
            last_node: 0,
            next_visit: 0,
            physiology: Physiology::new(
                procedural_senses::profile(Species::Latrodectus),
                Some(7_000.0),
            )?,
            brain: Brain::new(
                procedural_senses::profile(Species::Latrodectus),
                Experience::default(),
            ),
            rest_resume: None,
            events: Vec::new(),
            visitors: Vec::new(),
            signals: Vec::new(),
            active: None,
            perception,
            repair_end: false,
            clock: 0.0,
            first_watch: None,
            next_wave: 0,
            feeds: 0,
            continuous: false,
            water: None,
            drink_resume: WebPhase::Survey,
            response_started: 0.0,
        })
    }

    pub fn with_initial_needs(mut self, initial: Needs) -> Result<Self, String> {
        self.physiology.restore(initial)?;
        Ok(self)
    }

    pub fn needs(&self) -> Needs {
        self.physiology.state()
    }

    pub fn with_experience(mut self, experience: Experience) -> Self {
        self.brain = Brain::new(procedural_senses::profile(Species::Latrodectus), experience);
        self
    }

    pub fn brain(&self) -> &Brain {
        &self.brain
    }

    pub fn frame(&self) -> &Frame3D {
        self.motor.frame()
    }
    pub fn perception(&self) -> &Perception {
        &self.perception
    }
    pub fn active_cue(&self) -> Option<WebCue> {
        self.active
            .and_then(|response| self.perception.web_cue(response.cue.edge))
    }
    pub fn motor(&self) -> &ProceduralGait {
        &self.motor
    }
    pub fn web(&self) -> &Web {
        &self.web
    }
    pub fn phase(&self) -> WebPhase {
        self.phase
    }
    pub fn arena(&self) -> &Arena {
        &self.arena
    }
    pub fn visitors(&self) -> &[Visitor] {
        &self.visitors
    }
    pub fn events(&self) -> &[WebEvent] {
        &self.events
    }
    pub fn feeds(&self) -> u32 {
        self.feeds
    }
    pub fn silk_remaining(&self) -> f64 {
        self.physiology.silk_available().unwrap_or(0.0)
    }

    pub fn layout_feedback(&self) -> Option<(Decision, Outcome)> {
        Some((self.layout?, self.layout_outcome?))
    }

    fn offset(node: usize, strategy: Strategy) -> Vec2 {
        let [x, y] = OFFSETS[node];
        match (strategy, node) {
            (Strategy::FocusedWeb, 1..=4) => Vec2::new(0.87 * x, 0.88 * y),
            (Strategy::FocusedWeb, 5..=8) => Vec2::new(0.72 * x, 0.84 * y),
            _ => Vec2::new(x, y),
        }
    }

    fn node_point(&self, node: usize) -> Vec2 {
        let strategy = self
            .layout
            .map_or(Strategy::WideWeb, |choice| choice.strategy);
        self.site + Self::offset(node, strategy)
    }

    fn choose_layout(&mut self) {
        let needs = self.needs();
        self.site = self.arena.interests()[0];
        self.layout = self.brain.choose(Opportunity::WebSite, needs, 0.90);
        if self
            .layout
            .is_some_and(|choice| choice.strategy == Strategy::FocusedWeb)
        {
            self.site = self.arena.interests()[1];
        }
        self.brain.begin();
    }

    fn assess_layout(&mut self, capture: bool) {
        if self.layout_outcome.is_none() {
            self.layout_outcome = self.brain.finish(capture, if capture { 1.0 } else { 0.0 });
        }
    }

    fn spinneret(&self) -> Vec2 {
        self.frame().body.origin.xy() + self.motor.rig().spinneret.rotate(self.frame().body.yaw)
    }

    pub fn drawing(&self) -> Option<(Vec2, Vec2, Material)> {
        let visit = self.visits.get(self.next_visit);
        match self.phase {
            WebPhase::Weave => Some((
                self.node_point(self.last_node),
                self.spinneret(),
                visit?.material?,
            )),
            WebPhase::Repair if self.repair_end => {
                let edge = self.active?.cue.edge;
                let thread = self.web.threads()[edge];
                Some((
                    self.web.nodes()[thread.ends[0]],
                    self.spinneret(),
                    thread.material,
                ))
            }
            _ => None,
        }
    }

    fn heading_to(&self, point: Vec2) -> f64 {
        let body = self.frame().body;
        let delta = point - body.origin.xy();
        if delta.len() < 6.0 {
            body.yaw
        } else {
            delta.angle()
        }
    }

    /// Choose a reachable body pose without changing the requested contact point.
    /// Candidate headings are ordered by deviation from the preferred heading.
    fn contact_pose(&self, point: Vec2, local: Vec2, preferred: f64) -> Option<(Vec2, f64)> {
        let radius = self.motor.rig().r_max;
        [0.0_f64, 45.0, -45.0, 90.0, -90.0, 135.0, -135.0, 180.0]
            .into_iter()
            .find_map(|offset| {
                let heading = preferred + offset.to_radians();
                let goal = point - local.rotate(heading);
                self.arena
                    .clear(goal, goal, radius)
                    .then_some((goal, heading))
            })
    }

    fn walk_contact(
        &mut self,
        point: Vec2,
        local: Vec2,
        heading: f64,
        throttle: f64,
    ) -> Result<bool, String> {
        let (goal, heading) = self
            .contact_pose(point, local, heading)
            .ok_or_else(|| format!("no admissible body pose for web contact {point:?}"))?;
        let settled = self.walk(goal, throttle, Some(heading))?;
        let body = self.frame().body;
        Ok(settled && (body.origin.xy() + local.rotate(body.yaw)).dist(point) < 9.0)
    }

    fn walk(&mut self, goal: Vec2, throttle: f64, heading: Option<f64>) -> Result<bool, String> {
        let body = self.frame().body;
        let origin = body.origin.xy();
        let radius = self.motor.rig().r_max;
        let arrived = origin.dist(goal) < 4.0;
        // A missing route is an explicit error, never an endless zero command.
        let waypoint = self.arena.waypoint(origin, goal, radius).ok_or_else(|| {
            format!("no web route from {origin:?} to {goal:?} (margin {radius:.2})")
        })?;
        let desired = heading.unwrap_or_else(|| {
            if arrived {
                body.yaw
            } else {
                self.heading_to(waypoint)
            }
        });
        let angle_error = |yaw: f64| (desired - yaw).sin().atan2((desired - yaw).cos());
        let error = angle_error(body.yaw);
        let p = self.motor.profile();
        let velocity = if !arrived && error.abs() < 0.4 {
            let delta = waypoint - origin;
            delta.normalized_or_zero() * (p.max_speed * throttle * (delta.len() / 78.0).min(1.0))
        } else {
            Vec2::ZERO
        };
        self.motor.step_lab_in(
            GroundCommand {
                velocity,
                yaw_rate: if error.abs() < 0.03 {
                    0.0
                } else {
                    (error * 5.0).clamp(-p.max_yaw, p.max_yaw)
                },
            },
            |from, to| self.arena.clear(from, to, radius),
        )?;
        let body = self.frame().body;
        Ok(body.origin.xy().dist(goal) < 4.0
            && angle_error(body.yaw).abs() < 0.065
            && self.motor.actual().velocity.len() < p.max_speed * 0.02
            && self.motor.actual().yaw_rate.abs() < 0.10)
    }

    fn rest_until(&mut self, silk: f64) {
        self.rest_resume = Some((self.phase, silk));
        self.phase = WebPhase::Rest;
    }

    fn visit(&mut self) -> Result<(), String> {
        let Some(visit) = self.visits.get(self.next_visit).copied() else {
            self.phase = WebPhase::Watch;
            return Ok(());
        };
        let at = self.node_point(visit.node);
        let from = self.node_point(self.last_node);
        let heading = if self.next_visit + 1 == self.visits.len() {
            0.0 // Last visit returns to the observation posture at the hub.
        } else {
            (at - from).angle()
        };
        if self.walk_contact(at, self.motor.rig().spinneret, heading, 0.60)? {
            if let Some(material) = visit.material {
                let from = self.nodes[self.last_node].ok_or("silk source not installed")?;
                let length = self.web.nodes()[from].dist(at);
                if !self.physiology.spend_silk(length) {
                    self.rest_until(length);
                    return Ok(());
                }
                let to = self.web.anchor(at)?;
                self.web.connect(from, to, material)?;
                self.brain.charge(length / 9_000.0);
                self.nodes[visit.node] = Some(to);
                self.perception
                    .remember_place(LandmarkKind::SilkAnchor, to, at);
                self.events.push(WebEvent::Laid);
            }
            self.last_node = visit.node;
            self.next_visit += 1;
        }
        Ok(())
    }

    pub(crate) fn restore_interests(&mut self, places: &[(usize, [f64; 2])]) -> Result<(), String> {
        if places.len() > 64 {
            return Err("too many habitat landmarks".into());
        }
        for &(id, [x, y]) in places {
            let point = Vec2::new(x, y);
            if !point.is_finite() || !self.arena.clear(point, point, 0.0) {
                return Err("invalid habitat landmark".into());
            }
            self.perception
                .remember_place(LandmarkKind::Interest, id, point);
        }
        Ok(())
    }

    pub(crate) fn water_memory(&self) -> Option<WaterMemory> {
        self.water.as_ref().map(|water| water.snapshot(self.clock))
    }

    pub(crate) fn restore_water(&mut self, memory: Option<WaterMemory>) -> Result<(), String> {
        match (&mut self.water, memory) {
            (Some(water), Some(memory)) => water.restore(memory),
            (None, None) => Ok(()),
            _ => Err("water source does not match saved habitat".into()),
        }
    }

    pub(crate) fn continuous(mut self, water: bool) -> Self {
        self.continuous = true;
        self.water = water.then(|| Water::new(Vec2::new(-135.0, 110.0)));
        self
    }

    pub(crate) fn admit_visitor(&mut self, lane: usize) {
        const LANES: [(Kind, Vec2, f64, f64); 6] = [
            (Kind::Fly, Vec2::new(-32.0, 266.0), 0.24, 1.0),
            (Kind::Cricket, Vec2::new(4.0, -65.0), 1.45, -1.0),
            (Kind::Ant, Vec2::new(2.0, 105.0), 0.29, 1.0),
            (Kind::Fly, Vec2::new(28.0, 101.0), 0.32, -1.0),
            (Kind::Ant, Vec2::new(-81.0, 117.0), 0.25, 1.0),
            (Kind::Cricket, Vec2::new(-99.0, -73.0), 0.80, -1.0),
        ];
        let (kind, point, impact, direction) = LANES[lane % LANES.len()];
        let visitor = Visitor::new(kind, point, 8.0, impact, direction);
        if let Some(id) = self.visitors.iter().enumerate().position(|(id, prey)| {
            (prey.finished() || prey.state == VisitorState::Consumed)
                && !self.signals.iter().any(|signal| signal.prey == id)
                && self.active.is_none_or(|response| response.prey != id)
        }) {
            self.perception.forget_target(id as u64);
            self.visitors[id] = visitor;
        } else if self.visitors.len() < 24 {
            self.visitors.push(visitor);
        }
    }

    fn relocate(&mut self) {
        self.assess_layout(false);
        self.layout = None;
        self.layout_outcome = None;
        self.web = Web::new();
        self.perception.forget_web();
        for visitor in &mut self.visitors {
            visitor.release();
        }
        self.nodes = [None; 9];
        self.last_node = 0;
        self.next_visit = 0;
        self.first_watch = None;
        self.signals.clear();
        self.active = None;
        self.phase = WebPhase::Survey;
    }

    fn environment(&mut self, dt: f64) {
        self.web.relax(dt);
        if let Some(start) = self.first_watch.filter(|_| !self.continuous) {
            while let Some(&(time, kind, at, force, direction)) = WAVES.get(self.next_wave) {
                if self.clock - start < time {
                    break;
                }
                self.visitors
                    .push(Visitor::new(kind, at, 8.0, force, direction));
                self.next_wave += 1;
            }
        }
        for (prey_id, prey) in self.visitors.iter_mut().enumerate() {
            if self.continuous && prey.strain_silk(dt) {
                self.events.push(WebEvent::Escaped);
                self.signals.retain(|signal| {
                    signal.prey != prey_id || !matches!(signal.crossing, Crossing::Caught { .. })
                });
            }
            let Some((from, to)) = prey.advance(dt) else {
                continue;
            };
            if prey.state != VisitorState::Crossing
                || from.z == 0.0
                || (to.z != 0.0 && from.z.signum() == to.z.signum())
            {
                continue;
            }
            self.events.push(WebEvent::Crossed);
            let Some(crossing) = self.web.cross(from, to, prey.radius, prey.impact) else {
                prey.state = VisitorState::Bypassed;
                self.events.push(WebEvent::Bypassed);
                continue;
            };
            let point = match crossing {
                Crossing::Caught { point, .. } => {
                    prey.retain(point);
                    self.events.push(WebEvent::Snared);
                    point
                }
                Crossing::Broken { point, .. } => {
                    prey.state = VisitorState::Escaped;
                    self.events.extend([WebEvent::Broken, WebEvent::Escaped]);
                    point
                }
                Crossing::Slipped { .. } => {
                    prey.state = VisitorState::Escaped;
                    self.events.push(WebEvent::Escaped);
                    continue;
                }
            };
            if let Some(distance) =
                self.nodes[0].and_then(|hub| self.web.signal_distance(crossing.edge(), hub, point))
            {
                let strength = prey.impact / (1.0 + distance / 420.0);
                if strength > 0.09 {
                    self.signals.push(Signal {
                        due: self.clock + 0.025 + distance / 1400.0,
                        crossing,
                        prey: prey_id,
                        strength,
                    });
                }
            }
        }
    }

    pub fn step(&mut self) -> Result<(), String> {
        self.events.clear();
        if self.phase == WebPhase::Done {
            return Ok(());
        }
        let dt = self.motor.lab_tick_seconds();
        self.clock += dt;
        self.environment(dt);
        let body = self.frame().body;
        let visual = self
            .visitors
            .iter()
            .enumerate()
            .filter_map(|(id, visitor)| {
                (visitor.position.z >= 0.0
                    && visitor.state != VisitorState::Consumed
                    && !visitor.finished())
                .then_some(Visual {
                    id: id as u64,
                    position: visitor.position,
                    velocity: Vec2::ZERO,
                    class: procedural_senses::prey_class(visitor.kind),
                })
            })
            .collect::<Vec<_>>();
        self.perception.sample(
            self.clock,
            Observer {
                center: body.origin.xy(),
                heading: body.yaw,
            },
            &visual,
            &[],
            |a, b| self.arena.clear(a, b, 0.0),
        )?;
        if self.physiology.needs_rest()
            && matches!(
                self.phase,
                WebPhase::Survey | WebPhase::Weave | WebPhase::Watch | WebPhase::Repair
            )
        {
            self.rest_until(0.0);
        }
        if self.continuous {
            if let Some(water) = &mut self.water {
                let origin = body.origin.xy();
                if origin.dist(water.point) < 3.0 * self.motor.rig().body_length_u
                    && self.arena.clear(origin, water.point, 0.0)
                {
                    water.observe();
                    self.perception
                        .remember_place(LandmarkKind::Interest, 200, water.point);
                }
            }
            if matches!(
                self.phase,
                WebPhase::Survey | WebPhase::Weave | WebPhase::Watch | WebPhase::Rest
            ) && self.needs().hydration < 0.51
                && self
                    .water
                    .as_ref()
                    .is_some_and(|water| water.available(self.clock))
            {
                self.drink_resume = self.phase;
                self.phase = WebPhase::Drink;
            }
            if matches!(
                self.phase,
                WebPhase::Respond | WebPhase::Wrap | WebPhase::Feed
            ) && self.active.is_some_and(|response| {
                self.visitors[response.prey].state == VisitorState::Escaped
                    || self.clock - self.response_started > 18.0
            }) {
                if let Some(response) = self.active.take() {
                    self.visitors[response.prey].release();
                }
                self.brain.finish(false, 0.0);
                self.phase = WebPhase::Watch;
            }
        }
        let action = self.phase;
        let food_before = self.visitors.iter().map(|prey| prey.nutrition).sum::<f64>();
        match action {
            WebPhase::Drink => {
                let point = self.water.as_ref().ok_or("missing water source")?.point;
                if self.walk(point, 0.43, None)? {
                    let portion = self
                        .water
                        .as_mut()
                        .ok_or("missing water source")?
                        .take(self.clock);
                    self.physiology.drink(portion)?;
                    self.phase = self.drink_resume;
                }
            }
            WebPhase::Rest => {
                let radius = self.motor.rig().r_max;
                let arena = &self.arena;
                self.motor
                    .step_lab_in(GroundCommand::default(), |a, b| arena.clear(a, b, radius))?;
                if let Some((resume, silk)) = self.rest_resume {
                    if self.physiology.rested() && self.silk_remaining() >= silk {
                        self.phase = resume;
                        self.rest_resume = None;
                    }
                }
            }
            WebPhase::Survey => {
                if self.layout.is_none() {
                    self.choose_layout();
                }
                if self.walk_contact(self.site, self.motor.rig().spinneret, 0.0, 0.50)? {
                    let hub = self.web.anchor(self.site)?;
                    self.nodes[0] = Some(hub);
                    self.perception
                        .remember_place(LandmarkKind::SilkAnchor, hub, self.site);
                    self.phase = WebPhase::Weave;
                }
            }
            WebPhase::Weave => self.visit()?,
            WebPhase::Watch => {
                let settled =
                    self.walk_contact(self.site, self.motor.rig().spinneret, 0.0, 0.50)?;
                if settled && self.first_watch.is_none() {
                    self.first_watch = Some(self.clock);
                }
                if settled && self.layout_outcome.is_none() {
                    let cue = self.signals.iter().find_map(|signal| {
                        if signal.due > self.clock {
                            return None;
                        }
                        let Crossing::Caught { edge, point } = signal.crossing else {
                            return None;
                        };
                        let ends = self.web.threads()[edge]
                            .ends
                            .map(|node| self.web.nodes()[node]);
                        self.perception.hear_web(edge, ends, point, signal.strength)
                    });
                    if cue.is_some() {
                        self.assess_layout(true);
                    }
                }
                if let Some(i) = self.signals.iter().position(|signal| {
                    signal.due <= self.clock
                        && (!matches!(signal.crossing, Crossing::Caught { .. })
                            || self.physiology.wants_food() && self.physiology.can_strike())
                }) {
                    if settled {
                        let signal = self.signals.remove(i);
                        let edge = signal.crossing.edge();
                        let ends = self.web.threads()[edge]
                            .ends
                            .map(|node| self.web.nodes()[node]);
                        let (point, next) = match signal.crossing {
                            Crossing::Broken { point, .. } => (point, WebPhase::Repair),
                            Crossing::Caught { point, .. } => (point, WebPhase::Respond),
                            Crossing::Slipped { .. } => return Ok(()),
                        };
                        if let Some(cue) =
                            self.perception.hear_web(edge, ends, point, signal.strength)
                        {
                            self.events.push(WebEvent::Vibration);
                            if next == WebPhase::Repair {
                                self.physiology.alarm((cue.confidence * 0.70).min(1.0))?;
                            } else {
                                self.brain
                                    .choose(Opportunity::Silk, self.needs(), cue.confidence);
                                self.brain.begin();
                            }
                            self.response_started = self.clock;
                            self.active = Some(Response {
                                cue,
                                prey: signal.prey,
                            });
                            self.repair_end = false;
                            self.phase = next;
                        }
                    }
                }
                if self.phase == WebPhase::Watch
                    && self.first_watch.is_some_and(|start| {
                        self.clock - start > if self.continuous { 52.0 } else { 7.0 }
                    })
                    && self.signals.is_empty()
                {
                    if !self.continuous {
                        self.assess_layout(false);
                        self.phase = WebPhase::Done;
                    } else if self.layout_outcome.is_none()
                        && self.physiology.wants_food()
                        && self.silk_remaining() > 3_600.0
                    {
                        self.relocate();
                    }
                }
            }
            WebPhase::Repair => {
                let edge = self.active.ok_or("missing repair signal")?.cue.edge;
                let strand = self.web.threads()[edge];
                let endpoint = strand.ends[usize::from(self.repair_end)];
                let heading =
                    (self.web.nodes()[strand.ends[1]] - self.web.nodes()[strand.ends[0]]).angle();
                if self.walk_contact(
                    self.web.nodes()[endpoint],
                    self.motor.rig().spinneret,
                    heading,
                    0.60,
                )? {
                    if self.repair_end {
                        if self.physiology.spend_silk(strand.length) {
                            self.web.repair(edge)?;
                            if self.layout_outcome.is_none() {
                                self.brain.charge(strand.length / 9_000.0 + 0.08);
                            }
                            self.events.push(WebEvent::Repaired);
                            self.active = None;
                            self.phase = WebPhase::Watch;
                        } else {
                            self.rest_until(strand.length);
                        }
                    } else {
                        self.repair_end = true;
                    }
                }
            }
            WebPhase::Respond => {
                let response = self.active.ok_or("missing capture signal")?;
                let goal = response.cue.position;
                let heading =
                    (response.cue.position - (self.site - self.motor.rig().spinneret)).angle();
                let speed = if self
                    .brain
                    .decision()
                    .is_some_and(|d| d.strategy == Strategy::DeliberateWrap)
                {
                    0.25
                } else {
                    0.42
                };
                if self.walk_contact(goal, self.motor.rig().mouth, heading, speed)? {
                    self.phase = WebPhase::Wrap;
                }
            }
            WebPhase::Wrap | WebPhase::Feed => {
                let response = self.active.ok_or("missing feeding signal")?;
                let id = response.prey;
                let goal = self
                    .perception
                    .live(id as u64)
                    .filter(|evidence| {
                        evidence.uncertainty <= 0.15 * self.motor.rig().body_length_u
                    })
                    .map_or(response.cue.position, |evidence| evidence.position);
                let heading =
                    (response.cue.position - (self.site - self.motor.rig().spinneret)).angle();
                let reached = self.walk_contact(goal, self.motor.rig().mouth, heading, 0.12)?;
                let body = self.frame().body;
                let mouth = body.origin.xy() + self.motor.rig().mouth.rotate(body.yaw);
                if reached
                    && mouth.dist(self.visitors[id].position.xy())
                        < 0.15 * self.motor.rig().body_length_u
                {
                    self.visitors[id].handle(dt);
                    match (self.phase, self.visitors[id].state) {
                        (WebPhase::Wrap, VisitorState::Immobilized) => {
                            self.events.push(WebEvent::Immobilized);
                            self.phase = WebPhase::Feed;
                        }
                        (WebPhase::Feed, VisitorState::Consumed) => {
                            self.feeds += 1;
                            self.events.push(WebEvent::Fed);
                            self.phase = if self.continuous {
                                WebPhase::Watch
                            } else {
                                WebPhase::Done
                            };
                            self.active = None;
                        }
                        _ => {}
                    }
                }
            }
            WebPhase::Done => {}
        }
        let measured = procedural_needs::effort(&self.motor, body, self.frame().body);
        let floor: f64 = match action {
            WebPhase::Weave | WebPhase::Repair => 0.16,
            WebPhase::Wrap | WebPhase::Feed => 0.12,
            _ => 0.0,
        };
        let resting = matches!(action, WebPhase::Rest | WebPhase::Watch) && measured < 0.06;
        self.physiology.advance(dt, measured.max(floor), resting)?;
        let food_after = self.visitors.iter().map(|prey| prey.nutrition).sum::<f64>();
        self.physiology.meal(food_after - food_before)?;
        let cost_time = if self.layout_outcome.is_none() {
            dt * 0.12
        } else {
            dt
        };
        self.brain.advance(cost_time, measured.max(floor));
        if self.events.contains(&WebEvent::Fed) {
            self.brain.finish(true, 1.0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_spinneret_contact_avoids_inflated_obstacle() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let session = WebSession::load(&root).unwrap();
        let local = session.motor.rig().spinneret;
        let radius = session.motor.rig().r_max;
        // Recorded stall after the seventh strand: node 6 -> node 2.
        let point = session.node_point(2);
        let heading = (point - session.node_point(6)).angle();
        let old_goal = point - local.rotate(heading);
        assert!(!session.arena.clear(old_goal, old_goal, radius));
        let (goal, yaw) = session
            .contact_pose(point, local, heading)
            .expect("alternate heading");
        assert!(session.arena.clear(goal, goal, radius));
        assert!((goal + local.rotate(yaw)).dist(point) < 1e-8);
        assert!(session
            .arena
            .waypoint(Vec2::new(249.64, -49.96), goal, radius)
            .is_some());
        // Every prescribed approach has a legal endpoint in either legacy layout.
        for (&site, strategy) in session
            .arena
            .interests()
            .iter()
            .zip([Strategy::WideWeb, Strategy::FocusedWeb])
        {
            let mut from = site;
            for (node, _) in TOUR.into_iter().chain(LINK) {
                let point = site + WebSession::offset(node, strategy);
                let preferred = (point - from).angle();
                let (goal, yaw) = session
                    .contact_pose(point, local, preferred)
                    .expect("reachable web anchor");
                assert!(session.arena.clear(goal, goal, radius));
                assert!((goal + local.rotate(yaw)).dist(point) < 1e-8);
                from = point;
            }
        }
    }

    #[test]
    fn empty_capture_window_records_only_layout_failure() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut first = WebSession::load(&root).unwrap();
        first.next_wave = WAVES.len();
        for _ in 0..43_200 {
            first.step().unwrap();
            if first.phase() == WebPhase::Done {
                break;
            }
        }
        let (decision, result) = first.layout_feedback().expect("evaluated web site");
        assert_eq!(decision.strategy, Strategy::WideWeb);
        assert!(!result.success && result.cost > 0.0);
        assert_eq!(first.feeds(), 0);
        assert_eq!(
            first
                .brain
                .experience()
                .record(Opportunity::Silk, Strategy::SwiftWrap)
                .attempts,
            0
        );
        let mut second = WebSession::load(&root)
            .unwrap()
            .with_experience(first.brain.experience().clone());
        second.step().unwrap();
        assert_eq!(
            second.brain.decision().unwrap().strategy,
            Strategy::FocusedWeb
        );
        assert_ne!(first.node_point(0), second.node_point(0));
        assert_ne!(
            first.node_point(5) - first.node_point(0),
            second.node_point(5) - second.node_point(0)
        );
    }
}
