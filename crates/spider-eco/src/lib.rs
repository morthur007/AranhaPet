//! Deterministic prey ecology in physical desktop units. No dependency on the brain or motor.
#![forbid(unsafe_code)]
mod continuous;
pub mod cross_plane;
pub mod ground;

use serde::Deserialize;
use spider_core::{rng::Pcg32, Vec2};
use std::collections::BTreeSet;

pub const DT: f64 = 1.0 / 60.0;
/// Reserve this namespace for prey; external stimuli use smaller identifiers.
pub const FIRST_PREY_ID: u64 = 1 << 32;
const ON_SPAN_EPS_PX: f64 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPoint(Vec2);
impl ScreenPoint {
    pub const fn new(x: f64, y: f64) -> Self {
        Self(Vec2::new(x, y))
    }
    pub fn xy(self) -> (f64, f64) {
        (self.0.x, self.0.y)
    }
    pub fn distance(self, other: Self) -> f64 {
        self.0.dist(other.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub id: String,
    pub a: ScreenPoint,
    pub b: ScreenPoint,
}
impl Span {
    fn length(&self) -> f64 {
        self.a.distance(self.b)
    }
    fn at(&self, fraction: f64) -> ScreenPoint {
        ScreenPoint(self.a.0.lerp(self.b.0, fraction))
    }
    fn projection(&self, point: ScreenPoint) -> (f64, f64) {
        let delta = self.b.0 - self.a.0;
        let fraction = ((point.0 - self.a.0).dot(delta) / delta.dot(delta)).clamp(0.0, 1.0);
        (fraction, point.distance(self.at(fraction)))
    }
    fn contains(&self, point: ScreenPoint) -> bool {
        self.projection(point).1 <= ON_SPAN_EPS_PX
    }
}

#[derive(Debug, Clone)]
pub struct Habitat {
    min: ScreenPoint,
    max: ScreenPoint,
    spans: Vec<Span>,
    continuous: bool,
}
impl Habitat {
    pub fn new(min: ScreenPoint, max: ScreenPoint, mut spans: Vec<Span>) -> Result<Self, String> {
        if !min.0.is_finite()
            || !max.0.is_finite()
            || min.0.x >= max.0.x
            || min.0.y >= max.0.y
            || [min.0.x, min.0.y, max.0.x, max.0.y]
                .iter()
                .any(|v| v.abs() > 1e9)
        {
            return Err("invalid physical desktop bounds".into());
        }
        spans.sort_by(|a, b| a.id.cmp(&b.id));
        let habitat = Self {
            min,
            max,
            spans,
            continuous: false,
        };
        let mut ids = BTreeSet::new();
        for s in &habitat.spans {
            if s.id.is_empty()
                || !ids.insert(&s.id)
                || !habitat.contains(s.a)
                || !habitat.contains(s.b)
                || !s.length().is_finite()
                || s.length() <= ON_SPAN_EPS_PX
            {
                return Err(format!("invalid or duplicate prey span {}", s.id));
            }
        }
        Ok(habitat)
    }
    /// The entire physical rectangle is ground, even with no visible spans.
    pub fn continuous(min: ScreenPoint, max: ScreenPoint) -> Result<Self, String> {
        let mut habitat = Self::new(min, max, Vec::new())?;
        habitat.continuous = true;
        Ok(habitat)
    }
    pub fn is_continuous(&self) -> bool {
        self.continuous
    }
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }
    pub fn contains(&self, p: ScreenPoint) -> bool {
        p.0.is_finite()
            && p.0.x >= self.min.0.x
            && p.0.x <= self.max.0.x
            && p.0.y >= self.min.0.y
            && p.0.y <= self.max.0.y
    }
    fn span(&self, id: &str) -> Option<&Span> {
        self.spans.iter().find(|s| s.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EcoConfig {
    pub ant_size_px: f64,
    pub fly_size_px: f64,
    pub ant_speed_px_s: f64,
    pub ant_flee_speed_px_s: f64,
    pub fly_speed_px_s: f64,
    pub ant_alert_px: f64,
    pub fly_alert_px: f64,
    pub fly_takeoff_speed_px_s: f64,
    pub fly_dwell_min_s: f64,
    pub fly_dwell_max_s: f64,
    pub ant_spawn_per_s: f64,
    pub fly_spawn_per_s: f64,
    pub max_ants: usize,
    pub max_flies: usize,
    pub novelty_s: f64,
}
impl EcoConfig {
    pub fn load(text: &str) -> Result<Self, String> {
        let value: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        value.validate()?;
        Ok(value)
    }
    pub fn validate(&self) -> Result<(), String> {
        let positive = [
            self.ant_size_px,
            self.fly_size_px,
            self.ant_speed_px_s,
            self.ant_flee_speed_px_s,
            self.fly_speed_px_s,
            self.ant_alert_px,
            self.fly_alert_px,
            self.fly_takeoff_speed_px_s,
            self.novelty_s,
        ];
        if positive
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0 || *v > 1e6)
            || self.ant_flee_speed_px_s < self.ant_speed_px_s
            || !(3.0..=12.0).contains(&self.fly_dwell_min_s)
            || !(self.fly_dwell_min_s..=12.0).contains(&self.fly_dwell_max_s)
            || [self.ant_spawn_per_s, self.fly_spawn_per_s]
                .iter()
                .any(|v| !(0.0..=60.0).contains(v))
            || self.max_ants > 128
            || self.max_flies > 128
        {
            return Err("invalid ecological configuration".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreyKind {
    Ant,
    Fly,
}
#[derive(Debug, Clone, PartialEq)]
enum Mode {
    Ant {
        span: String,
        direction: i8,
    },
    Flying {
        target: ScreenPoint,
        landing: Option<String>,
    },
    Perched {
        span: String,
        until: u64,
    },
    GroundAnt {
        direction: Vec2,
    },
    GroundFlying {
        target: ScreenPoint,
    },
    GroundPerched {
        until: u64,
    },
}
impl Mode {
    fn is_continuous(&self) -> bool {
        matches!(
            self,
            Self::GroundAnt { .. } | Self::GroundFlying { .. } | Self::GroundPerched { .. }
        )
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Prey {
    pub id: u64,
    pub kind: PreyKind,
    pub pos: ScreenPoint,
    pub velocity: ScreenPoint,
    pub size_px: f64,
    born: u64,
    mode: Mode,
}
impl Prey {
    pub fn landed(&self) -> bool {
        !matches!(self.mode, Mode::Flying { .. } | Mode::GroundFlying { .. })
    }
    pub fn age_s(&self, tick: u64) -> f64 {
        tick.saturating_sub(self.born) as f64 * DT
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Spider {
    pub center: ScreenPoint,
    pub mouth: ScreenPoint,
    pub velocity: ScreenPoint,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcoEvent {
    Spawned(u64, PreyKind),
    Landed(u64),
    TookOff(u64),
    LostSupport(u64),
    Captured(u64, PreyKind),
}
#[derive(Debug, Clone, Copy)]
pub struct CaptureQuery {
    pub id: u64,
    pub mouth: ScreenPoint,
    pub radius_px: f64,
    pub max_size_px: f64,
}

pub struct Eco {
    config: EcoConfig,
    rng: Pcg32,
    next_id: u64,
    tick: u64,
    ants_credit: f64,
    flies_credit: f64,
    prey: Vec<Prey>,
}
impl Eco {
    pub fn new(config: EcoConfig, seed: u64) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            config,
            rng: Pcg32::new(seed, 0x0045_434f),
            next_id: FIRST_PREY_ID,
            tick: 0,
            ants_credit: 0.0,
            flies_credit: 0.0,
            prey: Vec::new(),
        })
    }
    pub fn config(&self) -> &EcoConfig {
        &self.config
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn prey(&self) -> &[Prey] {
        &self.prey
    }
    pub fn novelty(&self, p: &Prey) -> f64 {
        (1.0 - p.age_s(self.tick) / self.config.novelty_s).clamp(0.2, 1.0)
    }
    fn count(&self, kind: PreyKind) -> usize {
        self.prey.iter().filter(|p| p.kind == kind).count()
    }
    fn capacity(&self, kind: PreyKind) -> usize {
        match kind {
            PreyKind::Ant => self.config.max_ants,
            PreyKind::Fly => self.config.max_flies,
        }
    }
    fn id(&mut self) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or("prey id exhausted")?;
        Ok(id)
    }
    fn dwell_ticks(&mut self) -> u64 {
        (self
            .rng
            .range(self.config.fly_dwell_min_s, self.config.fly_dwell_max_s)
            / DT)
            .ceil() as u64
    }
    /// Controlled introduction, also used by autonomous ant spawning. No hidden teleport.
    pub fn introduce_on_span(
        &mut self,
        habitat: &Habitat,
        kind: PreyKind,
        span: &str,
        fraction: f64,
        direction: i8,
    ) -> Result<u64, String> {
        self.check_habitat(habitat)?;
        if !(0.0..=1.0).contains(&fraction)
            || !matches!(direction, -1 | 1)
            || self.count(kind) >= self.capacity(kind)
        {
            return Err("invalid introduction or population cap".into());
        }
        let segment = habitat.span(span).ok_or("missing prey span")?;
        let mode = match kind {
            PreyKind::Ant => Mode::Ant {
                span: span.into(),
                direction,
            },
            PreyKind::Fly => Mode::Perched {
                span: span.into(),
                until: self.tick.saturating_add(self.dwell_ticks()),
            },
        };
        let id = self.id()?;
        self.prey.push(Prey {
            id,
            kind,
            pos: segment.at(fraction),
            velocity: ScreenPoint(Vec2::ZERO),
            size_px: match kind {
                PreyKind::Ant => self.config.ant_size_px,
                PreyKind::Fly => self.config.fly_size_px,
            },
            born: self.tick,
            mode,
        });
        Ok(id)
    }
    fn random_point(&mut self, habitat: &Habitat) -> ScreenPoint {
        ScreenPoint::new(
            self.rng.range(habitat.min.0.x, habitat.max.0.x),
            self.rng.range(habitat.min.0.y, habitat.max.0.y),
        )
    }
    fn choose_flight(&mut self, habitat: &Habitat) -> Mode {
        if habitat.continuous {
            return Mode::GroundFlying {
                target: self.random_point(habitat),
            };
        }
        if habitat.spans.is_empty() {
            return Mode::Flying {
                target: self.random_point(habitat),
                landing: None,
            };
        }
        let index = self.rng.next_u32() as usize % habitat.spans.len();
        let span = &habitat.spans[index];
        Mode::Flying {
            target: span.at(self.rng.range(0.05, 0.95)),
            landing: Some(span.id.clone()),
        }
    }
    pub fn introduce_fly(&mut self, habitat: &Habitat, point: ScreenPoint) -> Result<u64, String> {
        self.check_habitat(habitat)?;
        if !habitat.contains(point) || self.count(PreyKind::Fly) >= self.capacity(PreyKind::Fly) {
            return Err("invalid fly introduction or population cap".into());
        }
        let mode = self.choose_flight(habitat);
        let id = self.id()?;
        self.prey.push(Prey {
            id,
            kind: PreyKind::Fly,
            pos: point,
            velocity: ScreenPoint(Vec2::ZERO),
            size_px: self.config.fly_size_px,
            born: self.tick,
            mode,
        });
        Ok(id)
    }
    fn advance_prey(
        &mut self,
        prey: &mut Prey,
        habitat: &Habitat,
        spider: Spider,
        events: &mut Vec<EcoEvent>,
    ) -> bool {
        let previous = prey.pos;
        if !habitat.contains(previous) {
            events.push(EcoEvent::LostSupport(prey.id));
            return false;
        }
        match prey.mode.clone() {
            Mode::Ant {
                span,
                mut direction,
            } => {
                let Some(segment) = habitat.span(&span).filter(|s| s.contains(previous)) else {
                    events.push(EcoEvent::LostSupport(prey.id));
                    return false;
                };
                let (fraction, _) = segment.projection(previous);
                let away = previous.0 - spider.mouth.0;
                let alerted = away.len() <= self.config.ant_alert_px;
                let tangent = (segment.b.0 - segment.a.0).normalized_or_zero();
                if alerted && away.dot(tangent) != 0.0 {
                    direction = if away.dot(tangent) > 0.0 { 1 } else { -1 };
                }
                let speed = if alerted {
                    self.config.ant_flee_speed_px_s
                } else {
                    self.config.ant_speed_px_s
                };
                // Reflect at segment endpoints; even on a very short span the
                // travelled displacement never exceeds speed*DT.
                let raw = fraction + f64::from(direction) * speed * DT / segment.length();
                let folded = raw.rem_euclid(2.0);
                let next = if folded <= 1.0 { folded } else { 2.0 - folded };
                if folded > 1.0 {
                    direction = -direction;
                }
                if next == 0.0 {
                    direction = 1;
                } else if next == 1.0 {
                    direction = -1;
                }
                prey.pos = segment.at(next);
                prey.mode = Mode::Ant { span, direction };
            }
            Mode::Perched { span, until } => {
                let supported = habitat.span(&span).is_some_and(|s| s.contains(previous));
                let offset = previous.0 - spider.mouth.0;
                let closing = spider.velocity.0.dot(offset.normalized_or_zero());
                if !supported
                    || self.tick >= until
                    || (offset.len() <= self.config.fly_alert_px
                        && closing >= self.config.fly_takeoff_speed_px_s)
                {
                    prey.mode = self.choose_flight(habitat);
                    events.push(EcoEvent::TookOff(prey.id));
                }
            }
            Mode::Flying { target, landing } => {
                if landing
                    .as_deref()
                    .is_some_and(|id| !habitat.span(id).is_some_and(|s| s.contains(target)))
                    || !habitat.contains(target)
                {
                    prey.mode = self.choose_flight(habitat);
                } else {
                    let offset = target.0 - previous.0;
                    let limit = self.config.fly_speed_px_s * DT;
                    if offset.len() <= limit {
                        prey.pos = target;
                        if let Some(span) = landing {
                            prey.mode = Mode::Perched {
                                span,
                                until: self.tick.saturating_add(self.dwell_ticks()),
                            };
                            events.push(EcoEvent::Landed(prey.id));
                        } else {
                            prey.mode = self.choose_flight(habitat);
                        }
                    } else {
                        prey.pos = ScreenPoint(previous.0 + offset.normalized_or_zero() * limit);
                    }
                }
            }
            mode @ (Mode::GroundAnt { .. }
            | Mode::GroundFlying { .. }
            | Mode::GroundPerched { .. }) => {
                self.advance_ground(prey, habitat, spider, events, mode);
            }
        }
        prey.velocity = ScreenPoint((prey.pos.0 - previous.0) * (1.0 / DT));
        true
    }
    /// Exactly one ecosystem tick. The observer uses the pre-motor pose.
    pub fn advance(&mut self, habitat: &Habitat, spider: Spider) -> Result<Vec<EcoEvent>, String> {
        if !spider.center.0.is_finite()
            || !spider.mouth.0.is_finite()
            || !spider.velocity.0.is_finite()
            || self.tick == u64::MAX
        {
            return Err("invalid ecological tick input".into());
        }
        self.check_habitat(habitat)?;
        let mut events = Vec::new();
        let old = std::mem::take(&mut self.prey);
        for mut prey in old {
            if self.advance_prey(&mut prey, habitat, spider, &mut events) {
                self.prey.push(prey);
            }
        }
        // A credit is capped at one while the population is full; no burst on capture.
        self.ants_credit = (self.ants_credit + self.config.ant_spawn_per_s * DT).min(1.0);
        self.flies_credit = (self.flies_credit + self.config.fly_spawn_per_s * DT).min(1.0);
        if habitat.continuous
            && self.ants_credit >= 1.0
            && self.count(PreyKind::Ant) < self.capacity(PreyKind::Ant)
        {
            let point = self.random_point(habitat);
            let heading = self.rng.range(0.0, std::f64::consts::TAU);
            let id = self.introduce_on_ground(habitat, PreyKind::Ant, point, heading)?;
            self.ants_credit = 0.0;
            events.push(EcoEvent::Spawned(id, PreyKind::Ant));
        }
        if self.ants_credit >= 1.0
            && self.count(PreyKind::Ant) < self.capacity(PreyKind::Ant)
            && !habitat.spans.is_empty()
        {
            let span = &habitat.spans[self.rng.next_u32() as usize % habitat.spans.len()];
            let fraction = self.rng.range(0.05, 0.95);
            let direction = if self.rng.next_u32().is_multiple_of(2) {
                1
            } else {
                -1
            };
            let id =
                self.introduce_on_span(habitat, PreyKind::Ant, &span.id, fraction, direction)?;
            self.ants_credit = 0.0;
            events.push(EcoEvent::Spawned(id, PreyKind::Ant));
        }
        if self.flies_credit >= 1.0 && self.count(PreyKind::Fly) < self.capacity(PreyKind::Fly) {
            let point = self.random_point(habitat);
            let id = self.introduce_fly(habitat, point)?;
            self.flies_credit = 0.0;
            events.push(EcoEvent::Spawned(id, PreyKind::Fly));
        }
        self.tick += 1;
        Ok(events)
    }
    /// The sole capture authority. Invalid or duplicate requests are harmless.
    pub fn capture(&mut self, query: CaptureQuery) -> Option<EcoEvent> {
        if !query.mouth.0.is_finite()
            || !query.radius_px.is_finite()
            || query.radius_px <= 0.0
            || !query.max_size_px.is_finite()
            || query.max_size_px <= 0.0
        {
            return None;
        }
        let index = self.prey.iter().position(|p| {
            p.id == query.id
                && p.landed()
                && p.size_px < query.max_size_px
                && p.pos.distance(query.mouth) <= query.radius_px
        })?;
        let prey = self.prey.remove(index);
        Some(EcoEvent::Captured(query.id, prey.kind))
    }
}
