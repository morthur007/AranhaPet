//! Canonical prey and contact stages for the procedural flat-world session.
use spider_core::{vec3::Vec3, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Ant,
    Fly,
    Cricket,
    Caterpillar,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Ant, Self::Fly, Self::Cricket, Self::Caterpillar];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Ant => "ant",
            Self::Fly => "fly",
            Self::Cricket => "cricket",
            Self::Caterpillar => "caterpillar",
        }
    }
    pub fn speed(self) -> f64 {
        match self {
            Self::Ant => 64.0,
            Self::Fly => 140.0,
            Self::Cricket => 185.0,
            Self::Caterpillar => 23.0,
        }
    }
    fn handling(self) -> f64 {
        match self {
            Self::Ant => 0.23,
            Self::Fly => 0.32,
            Self::Cricket => 0.42,
            Self::Caterpillar => 0.28,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PreyState {
    Free,
    Detected,
    Attacked,
    Held,
    Immobilized,
    Escaped,
    Consumed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    Landed,
    TookOff,
    Vibration,
    Detected,
    Attacked,
    Held,
    Escaped,
    Immobilized,
    Consumed,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prey {
    pub kind: Kind,
    pub position: Vec3,
    pub velocity: Vec2,
    pub state: PreyState,
    pub nutrition: f64,
    age: f64,
    stage_time: f64,
    direction: Vec2,
    size: f64,
}

impl Prey {
    pub fn new(kind: Kind, position: Vec2, direction: Vec2, body_length: f64) -> Self {
        Self::sized(kind, position, direction, 0.09 * body_length)
    }

    /// Shared ground entity with an explicitly selected ecological body radius.
    pub fn sized(kind: Kind, position: Vec2, direction: Vec2, radius: f64) -> Self {
        Self {
            kind,
            position: Vec3::from_xy(position, 0.0),
            velocity: Vec2::ZERO,
            state: PreyState::Free,
            nutrition: 0.0,
            age: 0.0,
            stage_time: 0.0,
            direction: direction.normalized_or_zero(),
            size: radius,
        }
    }

    /// Change the intended travel direction, without moving the entity.
    pub fn redirect(&mut self, direction: Vec2) {
        if direction.is_finite() && direction.len() > 1e-8 {
            self.direction = direction.normalized_or_zero();
        }
    }

    /// Convert spatial quantities only; behavioral clocks and direction are unchanged.
    pub fn rescaled(&self, factor: f64) -> Self {
        let mut prey = self.clone();
        prey.position = prey.position * factor;
        prey.velocity = prey.velocity * factor;
        prey.size *= factor;
        prey
    }

    pub fn heading(&self) -> f64 {
        self.direction.angle()
    }

    pub fn radius(&self) -> f64 {
        self.size
    }

    fn enter(&mut self, state: PreyState, event: Event) -> Event {
        self.state = state;
        self.stage_time = 0.0;
        event
    }

    pub fn detect(&mut self) -> Option<Event> {
        matches!(self.state, PreyState::Free | PreyState::Escaped)
            .then(|| self.enter(PreyState::Detected, Event::Detected))
    }

    pub fn attack(&mut self) -> Option<Event> {
        (self.state == PreyState::Detected)
            .then(|| self.enter(PreyState::Attacked, Event::Attacked))
    }

    pub fn contact(&mut self, grasp: Vec3, reach: f64) -> Option<Event> {
        if self.state != PreyState::Attacked || self.position.dist(grasp) > reach + self.size {
            return None;
        }
        self.velocity = Vec2::ZERO;
        Some(self.enter(PreyState::Held, Event::Held))
    }

    pub fn escape(&mut self) -> Option<Event> {
        matches!(self.state, PreyState::Held | PreyState::Attacked)
            .then(|| self.enter(PreyState::Escaped, Event::Escaped))
    }

    pub fn handle(&mut self, dt: f64, grasp: Vec3, reach: f64, feed: bool) -> Option<Event> {
        self.handle_for(dt, grasp, reach, feed, 0.6)
    }

    pub fn handle_for(
        &mut self,
        dt: f64,
        grasp: Vec3,
        reach: f64,
        feed: bool,
        feeding_seconds: f64,
    ) -> Option<Event> {
        if !feeding_seconds.is_finite() || feeding_seconds <= 0.0 {
            return None;
        }
        let close = self.position.dist(grasp) <= reach + self.size;
        match self.state {
            PreyState::Held if !close => self.escape(),
            PreyState::Held => {
                self.position = grasp;
                self.stage_time += dt;
                (self.stage_time >= self.kind.handling())
                    .then(|| self.enter(PreyState::Immobilized, Event::Immobilized))
            }
            PreyState::Immobilized if feed && close => {
                self.nutrition = (self.nutrition + dt / feeding_seconds).min(1.0);
                (self.nutrition >= 1.0).then(|| self.enter(PreyState::Consumed, Event::Consumed))
            }
            _ => None,
        }
    }

    pub fn advance(
        &mut self,
        dt: f64,
        hunter: Vec2,
        clear: impl FnMut(Vec2, Vec2) -> bool,
    ) -> Option<Event> {
        self.advance_scaled(dt, hunter, 1.0, clear)
    }

    /// Explicit speed conversion for a shared physical world, without changing
    /// the legacy canonical-speed laboratory.
    pub fn advance_scaled(
        &mut self,
        dt: f64,
        hunter: Vec2,
        speed_factor: f64,
        mut clear: impl FnMut(Vec2, Vec2) -> bool,
    ) -> Option<Event> {
        if !dt.is_finite() || dt <= 0.0 || !speed_factor.is_finite() || speed_factor <= 0.0 {
            return None;
        }
        if matches!(
            self.state,
            PreyState::Held | PreyState::Immobilized | PreyState::Consumed
        ) {
            return None;
        }
        let from = self.position.xy();
        let old_age = self.age;
        self.age += dt;
        let away = from - hunter;
        let altitude = self.position.z;
        let mut z = 0.0;
        let speed = match self.kind {
            Kind::Ant if away.len() < self.size * 12.0 => {
                self.direction = away.normalized_or_zero();
                self.kind.speed()
            }
            Kind::Fly => {
                // A smooth takeoff and landing in each deterministic flight.
                let phase = (self.age + 3.25).rem_euclid(3.6);
                if phase < 1.5 {
                    z = 5.0 * self.size * (std::f64::consts::PI * phase / 1.5).sin();
                    self.direction = self.direction.rotate(1.3 * dt);
                    self.kind.speed()
                } else {
                    0.0
                }
            }
            Kind::Cricket if self.age.rem_euclid(0.65) < 0.45 => self.kind.speed(),
            Kind::Cricket => self.kind.speed() * 0.16,
            _ => self.kind.speed() * 0.6,
        };
        let proposed = from + self.direction * (speed * speed_factor * dt);
        let to = if clear(from, proposed) {
            proposed
        } else {
            self.direction = -self.direction;
            from
        };
        self.position = Vec3::from_xy(to, z);
        self.velocity = (to - from) * dt.recip();
        if altitude <= 0.0 && z > 0.0 {
            Some(Event::TookOff)
        } else if altitude > 0.0 && z <= 0.0 {
            Some(Event::Landed)
        } else if self.kind == Kind::Cricket
            && (old_age / 0.18).floor() != (self.age / 0.18).floor()
            && self.velocity.len() > 0.0
        {
            Some(Event::Vibration)
        } else {
            None
        }
    }
}
