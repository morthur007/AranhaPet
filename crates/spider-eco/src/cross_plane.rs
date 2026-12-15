//! Prey moving in vertical planes across the widow's flat habitat.
use crate::ground::Kind;
use spider_core::{vec3::Vec3, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisitorState {
    Crossing,
    Bypassed,
    Escaped,
    Retained,
    Immobilized,
    Consumed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Visitor {
    pub kind: Kind,
    pub position: Vec3,
    pub radius: f64,
    pub state: VisitorState,
    pub nutrition: f64,
    pub lane: [Vec3; 2],
    pub impact: f64,
    elapsed: f64,
    duration: f64,
    handling_time: f64,
    retained_for: f64,
}

impl Visitor {
    pub fn new(kind: Kind, center: Vec2, radius: f64, impact: f64, direction: f64) -> Self {
        let bottom = Vec3::new(center.x - 84.0, center.y, -94.0 * direction);
        let top = Vec3::new(center.x + 84.0, center.y, 94.0 * direction);
        Self {
            kind,
            position: bottom,
            radius,
            state: VisitorState::Crossing,
            nutrition: 0.0,
            lane: [bottom, top],
            impact,
            elapsed: 0.0,
            duration: 0.82,
            handling_time: 0.0,
            retained_for: 0.0,
        }
    }

    pub fn advance(&mut self, dt: f64) -> Option<(Vec3, Vec3)> {
        if !matches!(
            self.state,
            VisitorState::Crossing | VisitorState::Bypassed | VisitorState::Escaped
        ) || self.finished()
        {
            return None;
        }
        let before = self.position;
        self.elapsed = (self.elapsed + dt).min(self.duration);
        self.position =
            self.lane[0] + (self.lane[1] - self.lane[0]) * (self.elapsed / self.duration);
        Some((before, self.position))
    }

    pub fn finished(&self) -> bool {
        self.elapsed >= self.duration
    }

    pub fn retain(&mut self, at: Vec2) {
        self.state = VisitorState::Retained;
        self.position = Vec3::from_xy(at, 0.0);
    }

    pub fn strain_silk(&mut self, dt: f64) -> bool {
        if self.state != VisitorState::Retained {
            return false;
        }
        self.retained_for += dt;
        if self.retained_for < (6.0 / (0.5 + self.impact)).clamp(2.5, 9.0) {
            return false;
        }
        self.state = VisitorState::Escaped;
        // Exit along its lane on the next tick.
        true
    }

    pub fn release(&mut self) {
        if matches!(
            self.state,
            VisitorState::Retained | VisitorState::Immobilized
        ) {
            self.state = VisitorState::Escaped;
        }
    }

    pub fn handle(&mut self, dt: f64) {
        match self.state {
            VisitorState::Retained => {
                self.handling_time += dt;
                if self.handling_time >= 0.32 {
                    self.state = VisitorState::Immobilized;
                }
            }
            VisitorState::Immobilized => {
                self.nutrition = (self.nutrition + dt / 0.66).min(1.0);
                if self.nutrition >= 1.0 {
                    self.state = VisitorState::Consumed;
                }
            }
            _ => {}
        }
    }
}
