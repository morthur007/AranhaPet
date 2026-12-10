use serde::{Deserialize, Serialize};
use spider_core::Vec2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn vec(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
    pub fn finite(self) -> bool {
        self.vec().is_finite()
    }
    pub fn distance(self, other: Self) -> f64 {
        self.vec().dist(other.vec())
    }
}
impl From<Vec2> for Point {
    fn from(v: Vec2) -> Self {
        Self::new(v.x, v.y)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pace {
    Creep,
    Walk,
    Run,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Goal {
    GoTo {
        rail: String,
        s: f64,
        tol: f64,
        pace: Pace,
    },
    Follow {
        rail: String,
        dir: i8,
        pace: Pace,
    },
    Face {
        target: Point,
    },
    Hold,
    GoToPoint {
        target: Point,
        tol: f64,
        pace: Pace,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Cursor,
    Ant,
    Fly,
    Vibration,
    World,
}
impl Kind {
    pub fn prey(self) -> bool {
        matches!(self, Self::Ant | Self::Fly)
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stimulus {
    pub id: u64,
    pub kind: Kind,
    pub pos: Point,
    pub vel: Point,
    pub intensity: f64,
    pub novelty: f64,
    pub age: f64,
    pub size: f64,
    pub landed: bool,
}
impl Stimulus {
    pub fn edible(&self) -> bool {
        self.kind == Kind::Ant || (self.kind == Kind::Fly && self.landed)
    }
    pub fn salience(&self) -> f64 {
        self.intensity * self.novelty
    }
    pub fn nutrition(&self) -> f64 {
        match self.kind {
            Kind::Ant => 0.15,
            Kind::Fly => 0.08,
            _ => 0.0,
        }
    }
    pub(crate) fn valid(&self) -> bool {
        self.pos.finite()
            && self.vel.finite()
            && (0.0..=1.0).contains(&self.intensity)
            && (0.0..=1.0).contains(&self.novelty)
            && self.age.is_finite()
            && self.age >= 0.0
            && self.size.is_finite()
            && self.size >= 0.0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub center: Point,
    pub heading: f64,
    pub speed: f64,
    pub eyes: Point,
    pub mouth: Point,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub stimulus: Option<u64>,
    pub rail: String,
    pub s: f64,
    pub point: Point,
    pub route_cost: f64,
    pub heading_error: f64,
    pub refuge: bool,
}
impl Candidate {
    pub(crate) fn valid(&self) -> bool {
        !self.rail.is_empty()
            && self.point.finite()
            && self.s.is_finite()
            && self.s >= 0.0
            && self.route_cost.is_finite()
            && self.route_cost >= 0.0
            && self.heading_error.is_finite()
            && self.heading_error.abs() <= std::f64::consts::PI + 1e-12
    }
    pub(crate) fn goal(&self, pace: Pace, tol: f64) -> Goal {
        Goal::GoTo {
            rail: self.rail.clone(),
            s: self.s,
            tol,
            pace,
        }
    }
}

/// Stable spatial memory cell, not a locomotion constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Region {
    pub col: u8,
    pub row: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialCandidate {
    pub stimulus: Option<u64>,
    pub region: Region,
    pub point: Point,
    pub route_cost: f64,
    pub heading_error: f64,
    /// A rest/exploration waypoint. No physical shelter is implied.
    pub rest_site: bool,
}

/// Shared policy vocabulary. The legacy candidate retains its exact rail/s
/// semantics; a spatial candidate compares actual XY distances.
#[doc(hidden)]
pub trait CandidateTarget: Clone {
    fn valid(&self) -> bool;
    fn goal(&self, pace: Pace, tol: f64) -> Goal;
    fn stimulus(&self) -> Option<u64>;
    fn point(&self) -> Point;
    fn route_cost(&self) -> f64;
    fn heading_error(&self) -> f64;
    fn refuge(&self) -> bool;
    fn memory_key(&self) -> String;
    fn cmp_location(&self, other: &Self) -> std::cmp::Ordering;
    fn same_destination(&self, other: &Self, tol: f64) -> bool;
}

impl CandidateTarget for Candidate {
    fn valid(&self) -> bool {
        Candidate::valid(self)
    }
    fn goal(&self, pace: Pace, tol: f64) -> Goal {
        Candidate::goal(self, pace, tol)
    }
    fn stimulus(&self) -> Option<u64> {
        self.stimulus
    }
    fn point(&self) -> Point {
        self.point
    }
    fn route_cost(&self) -> f64 {
        self.route_cost
    }
    fn heading_error(&self) -> f64 {
        self.heading_error
    }
    fn refuge(&self) -> bool {
        self.refuge
    }
    fn memory_key(&self) -> String {
        self.rail.clone()
    }
    fn cmp_location(&self, other: &Self) -> std::cmp::Ordering {
        self.rail
            .cmp(&other.rail)
            .then_with(|| self.s.total_cmp(&other.s))
    }
    fn same_destination(&self, other: &Self, tol: f64) -> bool {
        self.rail == other.rail && (self.s - other.s).abs() <= tol
    }
}

impl CandidateTarget for SpatialCandidate {
    fn valid(&self) -> bool {
        self.point.finite()
            && self.route_cost.is_finite()
            && self.route_cost >= 0.0
            && self.heading_error.is_finite()
            && self.heading_error.abs() <= std::f64::consts::PI + 1e-12
    }
    fn goal(&self, pace: Pace, tol: f64) -> Goal {
        Goal::GoToPoint {
            target: self.point,
            tol,
            pace,
        }
    }
    fn stimulus(&self) -> Option<u64> {
        self.stimulus
    }
    fn point(&self) -> Point {
        self.point
    }
    fn route_cost(&self) -> f64 {
        self.route_cost
    }
    fn heading_error(&self) -> f64 {
        self.heading_error
    }
    fn refuge(&self) -> bool {
        self.rest_site
    }
    fn memory_key(&self) -> String {
        format!("ground:{}:{}", self.region.col, self.region.row)
    }
    fn cmp_location(&self, other: &Self) -> std::cmp::Ordering {
        self.region
            .cmp(&other.region)
            .then_with(|| self.point.x.total_cmp(&other.point.x))
            .then_with(|| self.point.y.total_cmp(&other.point.y))
    }
    fn same_destination(&self, other: &Self, tol: f64) -> bool {
        self.point.distance(other.point) <= tol
    }
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Feedback {
    pub stopped: bool,
    pub arrived: bool,
    pub blocked: bool,
    pub support_released: bool,
    pub captured: Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Percept<C = Candidate> {
    pub tick: u64,
    pub hour: u8,
    pub body: Pose,
    pub stimuli: Vec<Stimulus>,
    pub candidates: Vec<C>,
    pub feedback: Feedback,
    pub urgent: bool,
    pub quiet: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Action {
    Rest,
    Explore,
    Observe,
    Hunt,
    Flee,
    Freeze,
    Investigate,
    Groom,
}
pub const ACTIONS: [Action; 8] = [
    Action::Rest,
    Action::Explore,
    Action::Observe,
    Action::Hunt,
    Action::Flee,
    Action::Freeze,
    Action::Investigate,
    Action::Groom,
];
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Start,
    Approach,
    Stalk,
    Strike,
    Eat,
    Face,
    Hold,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub action: Action,
    pub value: f64,
    pub considerations: Vec<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub tick: u64,
    pub action: Action,
    pub phase: Phase,
    pub goal: Goal,
    pub capture: Option<u64>,
    pub reflex: bool,
    pub scores: Vec<Score>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub stimulus: Stimulus,
    pub confidence: f64,
    pub last_seen: u64,
}
