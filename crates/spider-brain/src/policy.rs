use crate::*;
use serde::{Deserialize, Serialize};
use spider_core::{rng::Pcg32, Vec2};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drives {
    pub hunger: f64,
    pub energy: f64,
    pub fear: f64,
    pub curiosity: f64,
    pub boredom: f64,
    pub alertness: f64,
    pub shelter_need: f64,
    pub silk: f64,
}
impl Default for Drives {
    fn default() -> Self {
        Self {
            hunger: 0.45,
            energy: 0.85,
            fear: 0.0,
            curiosity: 0.5,
            boredom: 0.3,
            alertness: 0.2,
            shelter_need: 0.2,
            silk: 1.0,
        }
    }
}
impl Drives {
    fn valid(&self) -> bool {
        [
            self.hunger,
            self.energy,
            self.fear,
            self.curiosity,
            self.boredom,
            self.alertness,
            self.shelter_need,
            self.silk,
        ]
        .iter()
        .all(|x| (0.0..=1.0).contains(x))
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PendingCapture {
    id: u64,
    nutrition: f64,
    tick: u64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brain {
    config: Temperament,
    radius: f64,
    seed: u64,
    next_tick: u64,
    decisions: u64,
    pub drives: Drives,
    pub tracks: Vec<Track>,
    pub visits: BTreeMap<String, u64>,
    pub action: Action,
    pub phase: Phase,
    since: u64,
    previous: Option<(Action, u64)>,
    target: Option<u64>,
    destination: Option<Candidate>,
    current: Goal,
    pending: Option<PendingCapture>,
    reflex: bool,
    #[serde(default)]
    danger: Option<u64>,
    last_feedback: Feedback,
    scores: Vec<Score>,
    trace: VecDeque<Decision>,
}
impl Brain {
    pub fn new(config: Temperament, seed: u64, radius: f64) -> Result<Self, String> {
        config.validate()?;
        if !radius.is_finite() || radius <= 0.0 {
            return Err("invalid canonical radius".into());
        }
        Ok(Self {
            config,
            radius,
            seed,
            next_tick: 0,
            decisions: 0,
            drives: Drives::default(),
            tracks: vec![],
            visits: BTreeMap::new(),
            action: Action::Rest,
            phase: Phase::Start,
            since: 0,
            previous: None,
            target: None,
            destination: None,
            current: Goal::Hold,
            pending: None,
            reflex: false,
            danger: None,
            last_feedback: Feedback::default(),
            scores: vec![],
            trace: VecDeque::new(),
        })
    }
    pub fn temperament(&self) -> &Temperament {
        &self.config
    }
    /// Currently selected stimulus, for the motor adapter only.
    pub fn target_id(&self) -> Option<u64> {
        self.target
    }
    pub fn trace(&self) -> &VecDeque<Decision> {
        &self.trace
    }
    pub fn save(&self) -> Result<String, String> {
        ron::ser::to_string(self).map_err(|e| e.to_string())
    }
    pub fn restore(config: Temperament, text: &str) -> Result<Self, String> {
        config.validate()?;
        let b: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        if config != b.config
            || !b.radius.is_finite()
            || b.radius <= 0.0
            || !b.drives.valid()
            || b.since > b.next_tick
            || b.previous.is_some_and(|(_, tick)| tick > b.next_tick)
            || b.trace.len() > 128
            || b.tracks.iter().any(|t| {
                !t.stimulus.valid()
                    || !(0.0..=1.0).contains(&t.confidence)
                    || t.last_seen >= b.next_tick
            })
            || b.destination.as_ref().is_some_and(|c| !c.valid())
            || b.pending
                .as_ref()
                .is_some_and(|c| !(0.0..=1.0).contains(&c.nutrition) || c.tick >= b.next_tick)
        {
            return Err("invalid or incompatible brain state".into());
        }
        Ok(b)
    }
    fn validate_input(&self, p: &Percept) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        if p.tick != self.next_tick
            || p.tick == u64::MAX
            || p.hour >= 24
            || !p.body.center.finite()
            || !p.body.eyes.finite()
            || !p.body.mouth.finite()
            || !p.body.heading.is_finite()
            || !p.body.speed.is_finite()
            || p.stimuli.iter().any(|s| !s.valid() || !ids.insert(s.id))
            || p.candidates.iter().any(|c| !c.valid())
            || !self.drives.valid()
        {
            return Err("invalid percept or nonsequential tick".into());
        }
        Ok(())
    }
    /// Pure canonical FOV; vibration is omnidirectional with linear attenuation.
    pub fn perceive(&self, p: &Percept) -> Vec<Stimulus> {
        let mut visible = Vec::new();
        let eyes = p.body.eyes.vec();
        let forward = Vec2::from_angle(p.body.heading);
        let fov = self.config.senses.half_fov_deg.to_radians().cos();
        let mut stimuli = p.stimuli.clone();
        stimuli.sort_by_key(|s| s.id);
        for mut s in stimuli {
            let offset = s.pos.vec() - eyes;
            let d = offset.len();
            let radius = self.radius;
            let visible_now = match s.kind {
                Kind::World => true,
                Kind::Vibration => {
                    let max = self.config.senses.vibration_radius * radius;
                    s.intensity *= linear(1.0 - p.body.center.distance(s.pos) / max);
                    s.intensity > 0.0
                }
                _ => {
                    d <= self.config.senses.visual_radius * radius
                        && (d == 0.0 || forward.dot(offset.normalized_or_zero()) >= fov)
                }
            };
            if visible_now {
                // Per-stimulus deterministic noise; independent of utility draw count.
                if self.config.senses.noise > 0.0 {
                    let mut rng = Pcg32::new(self.seed ^ p.tick, s.id);
                    s.intensity = linear(
                        s.intensity + (2.0 * rng.next_f64() - 1.0) * self.config.senses.noise,
                    );
                }
                visible.push(s);
            }
        }
        visible
    }
    fn remember(&mut self, visible: &[Stimulus], tick: u64) {
        for t in &mut self.tracks {
            t.confidence = linear(t.confidence - self.config.senses.track_decay * DT);
            t.stimulus.age += DT;
        }
        for s in visible {
            let track = Track {
                stimulus: s.clone(),
                confidence: 1.0,
                last_seen: tick,
            };
            if let Some(t) = self.tracks.iter_mut().find(|t| t.stimulus.id == s.id) {
                *t = track;
            } else {
                self.tracks.push(track);
            }
        }
        self.tracks.retain(|t| t.confidence > 0.0);
        self.tracks.sort_by_key(|t| t.stimulus.id);
    }
    // The reflex latches only an actually perceived dangerous entity. A
    // stationary lingering cursor remains dangerous; an unseen one is a
    // decaying memory, not omniscient access to the stimulus list.
    fn threat(&self, p: &Percept, visible: &[Stimulus]) -> Option<(Stimulus, f64, f64)> {
        let mut candidates: Vec<(Stimulus, f64)> = visible
            .iter()
            .filter(|s| matches!(s.kind, Kind::Cursor | Kind::Vibration))
            .cloned()
            .map(|s| (s, 1.0))
            .collect();
        let remembered = self
            .danger
            .filter(|id| !candidates.iter().any(|(s, _)| s.id == *id))
            .and_then(|id| self.tracks.iter().find(|t| t.stimulus.id == id));
        if let Some(t) = remembered {
            candidates.push((t.stimulus.clone(), t.confidence));
        }
        let mut best: Option<(Stimulus, f64, f64)> = None;
        for (s, confidence) in candidates {
            let distance = p.body.center.distance(s.pos);
            let proximity = linear(1.0 - distance / (self.radius * self.config.threat_radius));
            let toward = (p.body.center.vec() - s.pos.vec()).normalized_or_zero();
            let signed_closing = s.vel.vec().dot(toward);
            let closing = signed_closing.max(0.0);
            let lingering = self.danger == Some(s.id) && signed_closing >= 0.0;
            let speed_factor = if s.kind == Kind::Vibration || lingering {
                1.0
            } else {
                linear(closing / self.config.senses.motion_threshold.max(1e-9))
            };
            let strength = s.intensity * proximity * speed_factor * confidence;
            let arrival = if closing > 0.0 {
                distance / closing
            } else {
                f64::INFINITY
            };
            if best.as_ref().is_none_or(|(_, v, _)| strength > *v) {
                best = Some((s, strength, arrival));
            }
        }
        best
    }
    fn integrate(&mut self, p: &Percept, threat: f64, salience: f64) {
        let r = &self.config.rates;
        let d = &mut self.drives;
        let moving = linear(p.body.speed.abs() / self.config.motion.run);
        let resting = p.feedback.stopped
            && self.phase == Phase::Hold
            && matches!(self.action, Action::Rest | Action::Groom);
        d.hunger = linear(d.hunger + r.hunger * DT);
        d.energy = linear(
            d.energy
                + DT * (if resting {
                    r.energy_rest
                } else {
                    -r.energy_idle - r.energy_move * moving
                }),
        );
        d.fear = linear((d.fear - r.fear_decay * DT).max(threat));
        d.curiosity = linear(
            d.curiosity
                + DT * r.curiosity
                    * (if matches!(self.action, Action::Explore | Action::Investigate) {
                        -1.0
                    } else {
                        1.0
                    }),
        );
        d.boredom = linear(
            d.boredom
                + DT * r.boredom
                    * (if matches!(
                        self.action,
                        Action::Explore | Action::Hunt | Action::Investigate | Action::Groom
                    ) {
                        -1.0
                    } else {
                        1.0
                    }),
        );
        d.alertness = linear((d.alertness - r.alert_decay * DT).max(salience));
        d.shelter_need =
            linear(d.shelter_need + DT * r.shelter * (if resting { -1.0 } else { 1.0 }));
    }
    fn cost(&self, p: &Percept, c: &Candidate, pace: Pace) -> f64 {
        self.config
            .motion
            .travel_time(c.route_cost, c.heading_error, p.body.speed.abs(), pace)
    }
    fn prey_candidate(
        &self,
        p: &Percept,
        visible: &[Stimulus],
    ) -> Option<(Stimulus, Candidate, f64)> {
        p.candidates
            .iter()
            .filter_map(|c| {
                let id = c.stimulus?;
                let t = self.tracks.iter().find(|t| t.stimulus.id == id)?;
                let s = visible.iter().find(|s| s.id == id)?;
                if !s.edible() || s.size / self.radius >= self.config.max_prey_ratio {
                    return None;
                }
                let size = 1.0 - smoothstep(s.size / (self.radius * self.config.max_prey_ratio));
                let pace = if s.kind == Kind::Fly {
                    Pace::Walk
                } else {
                    Pace::Run
                };
                let cost = self.cost(p, c, pace);
                let value = linear(size * t.confidence / (1.0 + cost / 10.0));
                Some((s.clone(), c.clone(), value))
            })
            .max_by(|a, b| {
                a.2.total_cmp(&b.2)
                    .then_with(|| b.0.id.cmp(&a.0.id))
                    .then_with(|| b.1.rail.cmp(&a.1.rail))
                    .then_with(|| b.1.s.total_cmp(&a.1.s))
            })
    }
    // Conservative ETA to a *complete* escape waypoint, not the whole
    // distant refuge. The A2.3 measured ramp time is included on straight
    // departures too. This is a planning estimate, not a certified ETA.
    fn escape_eta(&self, p: &Percept, c: &Candidate) -> f64 {
        let motion = &self.config.motion;
        let turning = motion.turn_cost(c.heading_error, Pace::Run) > 0.0;
        let launch = if turning {
            0.0
        } else {
            motion.run_accel_time * linear(1.0 - p.body.speed.abs() / motion.run)
        };
        self.cost(p, c, Pace::Run) + launch + motion.run_accel_time
    }
    fn away(&self, p: &Percept, c: &Candidate, threat: &Stimulus) -> bool {
        let direction = Vec2::from_angle(p.body.heading + c.heading_error);
        let from_threat = p.body.center.vec() - threat.pos.vec();
        direction.dot(from_threat) > 0.0
            && c.point.distance(threat.pos) > from_threat.len() + self.config.goal_tolerance
    }
    fn refuge(&self, p: &Percept, threat: &Stimulus, arrival: f64) -> Option<Candidate> {
        p.candidates
            .iter()
            .filter(|c| {
                c.stimulus.is_none()
                    && c.route_cost > self.config.goal_tolerance
                    && self.away(p, c, threat)
                    && self.escape_eta(p, c) < arrival
            })
            .min_by(|a, b| {
                self.escape_eta(p, a)
                    .total_cmp(&self.escape_eta(p, b))
                    .then_with(|| a.rail.cmp(&b.rail))
                    .then_with(|| a.s.total_cmp(&b.s))
            })
            .cloned()
    }
    // Rest is not a long-distance locomotion goal. Five seconds is a
    // behavioural travel budget, not a mechanical limit. Quiet requests
    // hold locally; a non-quiet tired spider can choose a nearby refuge.
    fn rest_destination(&self, p: &Percept) -> Option<Candidate> {
        const MAX_REST_TRAVEL_SECONDS: f64 = 5.0;
        if p.quiet
            || p.candidates.iter().any(|c| {
                c.refuge
                    && c.stimulus.is_none()
                    && c.point.distance(p.body.center) <= self.config.goal_tolerance
            })
        {
            return None;
        }
        p.candidates
            .iter()
            .filter(|c| {
                c.refuge
                    && c.stimulus.is_none()
                    && c.route_cost > self.config.goal_tolerance
                    && self.cost(p, c, Pace::Walk) <= MAX_REST_TRAVEL_SECONDS
            })
            .min_by(|a, b| {
                self.cost(p, a, Pace::Walk)
                    .total_cmp(&self.cost(p, b, Pace::Walk))
                    .then_with(|| a.rail.cmp(&b.rail))
                    .then_with(|| a.s.total_cmp(&b.s))
            })
            .cloned()
    }
    fn exploration(&self, p: &Percept) -> Option<Candidate> {
        p.candidates
            .iter()
            .filter(|c| {
                c.refuge && c.stimulus.is_none() && c.route_cost > self.config.goal_tolerance
            })
            .min_by(|a, b| {
                self.visits
                    .get(&a.rail)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&self.visits.get(&b.rail).copied().unwrap_or(0))
                    .then_with(|| {
                        self.cost(p, a, Pace::Walk)
                            .total_cmp(&self.cost(p, b, Pace::Walk))
                    })
                    .then_with(|| a.rail.cmp(&b.rail))
                    .then_with(|| a.s.total_cmp(&b.s))
            })
            .cloned()
    }
    fn interest(&self, visible: &[Stimulus]) -> Option<Stimulus> {
        visible
            .iter()
            .filter(|s| s.kind != Kind::World)
            .max_by(|a, b| {
                a.salience()
                    .total_cmp(&b.salience())
                    .then_with(|| b.id.cmp(&a.id))
            })
            .cloned()
    }
    fn compute_scores(
        &self,
        p: &Percept,
        prey: f64,
        interest: f64,
        explore: bool,
        investigate: bool,
        escape: bool,
    ) -> Vec<Score> {
        let d = &self.drives;
        let circ = self.config.circadian[p.hour as usize];
        let active = if p.quiet { 0.1 } else { circ };
        let candidates = [
            (
                Action::Rest,
                vec![
                    linear((1.0 - d.energy).max(d.shelter_need).max(1.0 - active)),
                    1.0 - d.fear,
                ],
            ),
            (
                Action::Explore,
                vec![
                    d.curiosity.max(d.boredom),
                    d.energy,
                    1.0 - d.fear,
                    active,
                    if explore { 1.0 } else { 0.0 },
                ],
            ),
            (
                Action::Observe,
                vec![interest, d.alertness.max(0.2), 1.0 - d.fear],
            ),
            (
                Action::Hunt,
                vec![d.hunger, d.energy, 1.0 - d.fear, prey, active],
            ),
            (Action::Flee, vec![d.fear, if escape { 1.0 } else { 0.0 }]),
            (Action::Freeze, vec![d.fear, if escape { 0.0 } else { 1.0 }]),
            (
                Action::Investigate,
                vec![
                    interest,
                    d.curiosity,
                    1.0 - d.fear,
                    active,
                    if investigate { 1.0 } else { 0.0 },
                ],
            ),
            (
                Action::Groom,
                vec![
                    1.0 - d.fear,
                    1.0 - d.hunger,
                    d.energy,
                    1.0 - d.curiosity,
                    d.boredom,
                    active,
                ],
            ),
        ];
        let mut scores: Vec<_> = candidates
            .into_iter()
            .map(|(action, considerations)| Score {
                action,
                value: utility(self.config.weights.get(action), &considerations),
                considerations,
            })
            .collect();
        scores.sort_by(|a, b| {
            b.value
                .total_cmp(&a.value)
                .then_with(|| a.action.cmp(&b.action))
        });
        scores
    }
    fn start(
        &mut self,
        action: Action,
        tick: u64,
        target: Option<u64>,
        destination: Option<Candidate>,
    ) {
        if self.action != action {
            self.previous = Some((self.action, tick));
        }
        self.action = action;
        self.since = tick;
        self.phase = Phase::Start;
        self.target = target;
        self.destination = destination;
        self.current = Goal::Hold;
    }
    fn decide(
        &mut self,
        p: &Percept,
        visible: &[Stimulus],
        threat: Option<&(Stimulus, f64, f64)>,
        force: bool,
    ) {
        let prey = self.prey_candidate(p, visible);
        let interest = self.interest(visible);
        let explore = self.exploration(p);
        let investigate = interest.as_ref().and_then(|s| {
            p.candidates
                .iter()
                .filter(|c| c.stimulus == Some(s.id))
                .min_by(|a, b| {
                    self.cost(p, a, Pace::Creep)
                        .total_cmp(&self.cost(p, b, Pace::Creep))
                })
                .cloned()
        });
        let escape = threat.and_then(|(s, _, arrival)| self.refuge(p, s, *arrival));
        let strength = threat.map_or(0.0, |(_, v, _)| *v);
        let reflex = strength >= self.config.reflex_threshold
            || (self.reflex && self.drives.fear >= self.config.reflex_release)
            || p.feedback.support_released;
        self.scores = self.compute_scores(
            p,
            prey.as_ref().map_or(0.0, |(_, _, v)| *v),
            interest.as_ref().map_or(0.0, Stimulus::salience),
            explore.is_some(),
            investigate.is_some(),
            escape.is_some(),
        );
        // An escape already selected is committed until arrival, blockage,
        // disappearance of its route, or a newly unsafe direction. A
        // refreshed relative waypoint is not a reason to abandon it.
        if self.reflex
            && self.action == Action::Flee
            && self.phase == Phase::Approach
            && !p.feedback.blocked
            && !p.feedback.arrived
            && p.tick - self.since < self.config.max_action_ticks
            && self.destination.as_ref().is_some_and(|old| {
                let near = old.point.distance(p.body.center) <= self.config.goal_tolerance;
                let current = p.candidates.iter().find(|c| {
                    c.rail == old.rail
                        && (c.s - old.s).abs() <= self.config.goal_tolerance
                        && c.stimulus.is_none()
                });
                if near {
                    return true;
                }
                current.is_some_and(|c| {
                    threat.is_none_or(|(s, v, arrival)| {
                        *v < self.config.reflex_release
                            || (self.away(p, c, s) && self.escape_eta(p, c) < *arrival)
                    })
                })
            })
        {
            return;
        }
        if reflex {
            let destination = escape.or_else(|| {
                if p.feedback.support_released {
                    explore.clone()
                } else {
                    None
                }
            });
            let selected = if destination.is_some() {
                Action::Flee
            } else {
                Action::Freeze
            };
            if !self.reflex
                || self.action != selected
                || p.feedback.blocked
                || p.feedback.arrived
                || selected == Action::Flee
            {
                self.start(selected, p.tick, None, destination);
            }
            self.reflex = true;
            return;
        }
        self.danger = None;
        if p.feedback.blocked || p.quiet {
            self.reflex = false;
            if self.action != Action::Rest || self.phase != Phase::Hold {
                self.start(Action::Rest, p.tick, None, None);
                self.phase = Phase::Hold;
            }
            return;
        }
        let elapsed = p.tick - self.since;
        let ended = (elapsed >= self.config.max_action_ticks
            && !(self.action == Action::Rest && self.phase == Phase::Hold))
            || p.feedback.blocked
            || (matches!(self.phase, Phase::Hold | Phase::Eat)
                && self.action != Action::Rest
                && elapsed >= self.config.min_dwell_ticks);
        let old_valid = self
            .scores
            .iter()
            .find(|s| s.action == self.action)
            .is_some_and(|s| s.value > 0.0);
        if !force && !self.reflex && !ended && elapsed < self.config.min_dwell_ticks {
            return;
        }
        self.reflex = false;
        let mut choices = self
            .scores
            .iter()
            .filter(|s| {
                s.value > 0.0
                    && !self.previous.is_some_and(|(a, t)| {
                        a == s.action && p.tick - t < self.config.min_dwell_ticks
                    })
            })
            .map(|s| {
                (
                    s.action,
                    linear(
                        s.value
                            + if s.action == self.action && !ended && old_valid {
                                self.config.commitment
                            } else {
                                0.0
                            },
                    ),
                )
            })
            .collect::<Vec<_>>();
        choices.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut selected = choices.first().map_or(Action::Rest, |x| x.0);
        if let Some((_, best)) = choices.first().copied() {
            choices.retain(|(_, v)| best - *v <= self.config.epsilon);
            if choices.len() > 1 && self.config.impulsivity > 0.0 {
                let mut rng = Pcg32::new(self.seed, self.decisions);
                if rng.next_f64() < self.config.impulsivity {
                    let mut draw = rng.next_f64() * choices.iter().map(|x| x.1).sum::<f64>();
                    for (a, v) in choices {
                        draw -= v;
                        if draw <= 0.0 {
                            selected = a;
                            break;
                        }
                    }
                }
            }
        }
        self.decisions = self.decisions.wrapping_add(1);
        if selected != self.action || ended || self.phase == Phase::Start {
            let (target, dest) = match selected {
                Action::Hunt => prey.map_or((None, None), |(s, c, _)| (Some(s.id), Some(c))),
                Action::Observe => (interest.map(|s| s.id), None),
                Action::Investigate => (interest.map(|s| s.id), investigate),
                Action::Explore => (None, explore),
                Action::Rest => (None, self.rest_destination(p)),
                Action::Flee => (None, escape),
                _ => (None, None),
            };
            self.start(selected, p.tick, target, dest);
        }
    }
    fn advance(
        &mut self,
        p: &Percept,
        visible: &[Stimulus],
        arrived: bool,
        allow_capture: bool,
    ) -> Option<u64> {
        let tol = self.config.goal_tolerance;
        let current_target = self
            .target
            .and_then(|id| visible.iter().find(|s| s.id == id))
            .cloned();
        if self.phase == Phase::Eat {
            self.current = Goal::Hold;
            return None;
        }
        match self.action {
            Action::Freeze | Action::Groom => {
                self.phase = Phase::Hold;
                self.current = Goal::Hold;
            }
            Action::Rest | Action::Explore | Action::Flee => {
                if self.phase == Phase::Hold || (arrived && matches!(self.phase, Phase::Approach)) {
                    self.phase = Phase::Hold;
                    self.current = Goal::Hold;
                } else if let Some(c) = &self.destination {
                    self.phase = Phase::Approach;
                    let pace = if self.action == Action::Flee {
                        Pace::Run
                    } else {
                        Pace::Walk
                    };
                    self.current = c.goal(pace, tol);
                } else {
                    self.phase = Phase::Hold;
                    self.current = Goal::Hold;
                }
            }
            Action::Observe | Action::Investigate => {
                if self.phase == Phase::Hold
                    || (self.phase == Phase::Face
                        && p.feedback.arrived
                        && p.feedback.stopped
                        && matches!(self.current, Goal::Face { .. }))
                {
                    self.phase = Phase::Hold;
                    self.current = Goal::Hold;
                } else if self.action == Action::Investigate
                    && self.destination.is_some()
                    && matches!(self.phase, Phase::Start | Phase::Approach)
                    && !(self.phase == Phase::Approach && arrived)
                {
                    self.phase = Phase::Approach;
                    if let Some(c) = &self.destination {
                        self.current = c.goal(Pace::Creep, tol);
                    }
                } else if let Some(s) = current_target.or_else(|| {
                    self.target.and_then(|id| {
                        self.tracks
                            .iter()
                            .find(|t| t.stimulus.id == id)
                            .map(|t| t.stimulus.clone())
                    })
                }) {
                    self.phase = Phase::Face;
                    self.current = Goal::Face { target: s.pos };
                } else {
                    self.phase = Phase::Hold;
                    self.current = Goal::Hold;
                }
            }
            Action::Hunt => {
                let Some(s) = current_target.filter(Stimulus::edible) else {
                    self.phase = Phase::Hold;
                    self.current = Goal::Hold;
                    return None;
                };
                if s.size / self.radius >= self.config.max_prey_ratio {
                    self.phase = Phase::Hold;
                    self.current = Goal::Hold;
                    return None;
                }
                let distance = p.body.mouth.distance(s.pos);
                if distance <= self.config.capture_radius * self.radius {
                    self.phase = Phase::Strike;
                    self.current = Goal::Hold;
                    if !allow_capture {
                        return None;
                    }
                    self.pending = Some(PendingCapture {
                        id: s.id,
                        nutrition: s.nutrition(),
                        tick: p.tick,
                    });
                    return Some(s.id);
                }
                // A landed fly reacts to fast closing motion. Keep one Walk
                // profile throughout its ground approach, rather than switching
                // to Run exactly when we enter the fly's alert radius. At a
                // reachable standoff, turn the mouth toward the target instead
                // of issuing a new translation. Capture still uses the actual
                // pre-tick mouth and unchanged radius above.
                if s.kind == Kind::Fly
                    && (p.feedback.stopped || matches!(&self.current, Goal::Face { .. }))
                {
                    let mouth_offset = p.body.mouth.distance(p.body.center);
                    let center_distance = p.body.center.distance(s.pos);
                    if (center_distance - mouth_offset).abs()
                        <= self.config.capture_radius * self.radius
                    {
                        self.phase = Phase::Strike;
                        self.current = Goal::Face { target: s.pos };
                        return None;
                    }
                }
                // Preserve strike hysteresis across its entry threshold.
                // Loss/size and urgent reflex guards above remain immediate.
                // A moving ant can outrun Creep. Once pursuing a terrestrial
                // prey, keep the running approach across its endpoint turns.
                let pursue_ant = s.kind == Kind::Ant
                    && (self.phase == Phase::Approach
                        || s.vel.vec().len() >= self.config.motion.creep);
                let phase = if distance <= self.config.strike_radius * self.radius
                    || (self.phase == Phase::Strike
                        && distance <= self.config.stalk_radius * self.radius)
                {
                    Phase::Strike
                } else if distance <= self.config.stalk_radius * self.radius && !pursue_ant {
                    Phase::Stalk
                } else {
                    Phase::Approach
                };
                let pace = if s.kind == Kind::Fly {
                    Pace::Walk
                } else if phase == Phase::Stalk {
                    Pace::Creep
                } else {
                    Pace::Run
                };
                // Only refresh a moving target after a meaningful change; no reissue per tick.
                if self.phase != phase
                    || arrived
                    || (p.tick.is_multiple_of(self.config.min_dwell_ticks)
                        && p.tick - self.since >= self.config.min_dwell_ticks)
                {
                    let best = p
                        .candidates
                        .iter()
                        .filter(|c| c.stimulus == Some(s.id))
                        .min_by(|a, b| self.cost(p, a, pace).total_cmp(&self.cost(p, b, pace)))
                        .cloned();
                    if let Some(c) = best {
                        if self.destination.as_ref().is_none_or(|old| {
                            old.rail != c.rail || (old.s - c.s).abs() > tol || arrived
                        }) {
                            self.destination = Some(c);
                        }
                    } else {
                        self.destination = None;
                    }
                }
                self.phase = phase;
                self.current = self
                    .destination
                    .as_ref()
                    .map_or(Goal::Hold, |c| c.goal(pace, tol));
            }
        }
        None
    }
    pub fn tick(&mut self, p: &Percept) -> Result<Decision, String> {
        self.tick_with_capture_permission(p, true)
    }

    /// The same decision/integration clock, but no capture request or pending
    /// nutrition while the motor has no certified grounded mouth contact.
    pub fn tick_with_capture_permission(
        &mut self,
        p: &Percept,
        allow_capture: bool,
    ) -> Result<Decision, String> {
        self.validate_input(p)?;
        let arrived = p.feedback.arrived && !self.last_feedback.arrived;
        let accepted = self
            .pending
            .take()
            .filter(|c| p.feedback.captured == Some(c.id) && c.tick + 1 == p.tick);
        if let Some(c) = accepted {
            self.drives.hunger = linear(self.drives.hunger - c.nutrition);
            self.tracks.retain(|t| t.stimulus.id != c.id);
            self.phase = Phase::Eat;
            self.since = p.tick;
            self.current = Goal::Hold;
        }
        let mut visible = self.perceive(p);
        if self.phase == Phase::Eat {
            visible.retain(|s| Some(s.id) != self.target);
        }
        self.remember(&visible, p.tick);
        let threat = self.threat(p, &visible);
        if let Some((s, strength, _)) = &threat {
            if *strength >= self.config.reflex_threshold {
                self.danger = Some(s.id);
            }
        }
        let strength =
            threat
                .as_ref()
                .map_or(0.0, |(_, v, _)| *v)
                .max(if p.feedback.support_released {
                    self.config.reflex_threshold
                } else {
                    0.0
                });
        let salience = visible.iter().map(Stimulus::salience).fold(0.0, f64::max);
        self.integrate(p, strength, salience);
        if arrived {
            if let Some(c) = &self.destination {
                let count = self.visits.entry(c.rail.clone()).or_default();
                *count = count.saturating_add(1);
            }
        }
        let due = p.tick.is_multiple_of(DECISION_TICKS)
            || p.urgent
            || p.feedback.support_released
            || p.feedback.blocked
            || strength >= self.config.reflex_threshold;
        let old_action = self.action;
        let old_phase = self.phase;
        let old_goal = self.current.clone();
        if (due || (self.reflex && p.feedback.arrived))
            && !(self.phase == Phase::Eat
                && p.tick - self.since < self.config.min_dwell_ticks
                && strength < self.config.reflex_threshold
                && !p.feedback.support_released)
        {
            self.decide(p, &visible, threat.as_ref(), p.tick == 0);
        }
        let capture = self.advance(
            p,
            &visible,
            arrived && old_action == self.action && old_goal == self.current,
            allow_capture,
        );
        let result = Decision {
            tick: p.tick,
            action: self.action,
            phase: self.phase,
            goal: self.current.clone(),
            capture,
            reflex: self.reflex,
            scores: self.scores.clone(),
        };
        if due
            || old_action != self.action
            || old_phase != self.phase
            || old_goal != self.current
            || capture.is_some()
        {
            if self.trace.len() == 128 {
                self.trace.pop_front();
            }
            self.trace.push_back(result.clone());
        }
        self.last_feedback = p.feedback.clone();
        self.next_tick += 1;
        Ok(result)
    }
}
