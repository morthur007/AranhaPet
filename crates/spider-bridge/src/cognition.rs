//! I4: bounded individual spatial memory and event-based learning, in world mm.
use crate::social::Mode;
use spider_core::{rng::Pcg32, Vec2};
use std::collections::BTreeMap;

pub const CELL_MM: f64 = 12.0;
pub const DECISION_TICKS: u64 = 12;
pub const VISUAL_TICKS: u64 = 8;
pub const VIBRATION_TICKS: u64 = 4;
const MAX_CELLS: usize = 320;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Personality {
    pub boldness: f64,
    pub curiosity: f64,
    pub activity: f64,
    pub aggression: f64,
}
impl Default for Personality {
    fn default() -> Self {
        Self {
            boldness: 0.5,
            curiosity: 0.5,
            activity: 0.5,
            aggression: 0.5,
        }
    }
}
impl Personality {
    pub fn seeded(seed: u64, id: usize) -> Self {
        let mut rng = Pcg32::new(
            seed ^ (id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
            0x4934_5452,
        );
        Self {
            boldness: rng.range(0.25, 0.75),
            curiosity: rng.range(0.25, 0.75),
            activity: rng.range(0.25, 0.75),
            aggression: rng.range(0.25, 0.75),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Routine {
    #[default]
    None,
    Groom,
    Inspect,
    Shelter,
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Cell {
    visits: u32,
    last_visit: u64,
    risk: f64,
    risk_at: u64,
    food: f64,
    food_at: u64,
    water: bool,
    safe: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub position: Vec2,
    pub visits: u32,
    pub risk: f64,
    pub food: f64,
    pub water: bool,
    pub safety: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Record {
    pub attempts: u64,
    pub successes: u64,
}
impl Record {
    pub fn probability(self) -> f64 {
        (2.0 + self.successes as f64) / (4.0 + self.attempts as f64)
    }
    fn record(&mut self, success: bool) {
        self.attempts += 1;
        self.successes += u64::from(success);
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Learning {
    pub evade: Record,
    pub defend: Record,
    pub attack: Record,
    pub hunt: Record,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PeerHistory {
    pub encounters: u64,
    pub bites_received: u64,
    pub evade: Record,
    pub defend: Record,
    pub attack: Record,
}
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
struct Trial {
    peer: usize,
    mode: Mode,
    health: f64,
    separation: f64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Cognition {
    pub traits: Personality,
    pub learning: Learning,
    cells: BTreeMap<(i16, i16), Cell>,
    last_cell: Option<(i16, i16)>,
    peers: BTreeMap<usize, PeerHistory>,
    trial: Option<Trial>,
    hunt_attempt: bool,
    pub routine_entries: [u64; 3],
    last_routine: Routine,
}
fn key(p: Vec2) -> (i16, i16) {
    (
        (p.x / CELL_MM).floor() as i16,
        (p.y / CELL_MM).floor() as i16,
    )
}
fn center(k: (i16, i16)) -> Vec2 {
    Vec2::new(
        (f64::from(k.0) + 0.5) * CELL_MM,
        (f64::from(k.1) + 0.5) * CELL_MM,
    )
}
fn decay(value: f64, at: u64, now: u64, half: f64) -> f64 {
    value * (-std::f64::consts::LN_2 * now.saturating_sub(at) as f64 / (240.0 * half)).exp()
}
impl Cognition {
    pub fn new(traits: Personality) -> Self {
        Self {
            traits,
            learning: Learning::default(),
            cells: BTreeMap::new(),
            last_cell: None,
            peers: BTreeMap::new(),
            trial: None,
            hunt_attempt: false,
            routine_entries: [0; 3],
            last_routine: Routine::None,
        }
    }
    fn cell(&mut self, p: Vec2) -> &mut Cell {
        let k = key(p);
        if !self.cells.contains_key(&k) && self.cells.len() >= MAX_CELLS {
            if let Some(old) = self
                .cells
                .iter()
                .min_by_key(|(_, c)| c.last_visit.max(c.risk_at).max(c.food_at))
                .map(|(k, _)| *k)
            {
                self.cells.remove(&old);
            }
        }
        self.cells.entry(k).or_default()
    }
    pub fn visit(&mut self, p: Vec2, now: u64, safe: bool) {
        let k = key(p);
        let entered = self.last_cell != Some(k);
        self.last_cell = Some(k);
        let c = self.cell(p);
        if entered || now.saturating_sub(c.last_visit) >= 240 {
            c.visits = c.visits.saturating_add(1);
            c.last_visit = now;
        }
        if safe {
            c.safe = (c.safe + 0.002).min(1.0);
        }
    }
    pub fn danger(&mut self, p: Vec2, now: u64, severity: f64) {
        let c = self.cell(p);
        c.risk = (decay(c.risk, c.risk_at, now, 45.0) + severity.clamp(0.0, 1.0)).min(1.0);
        c.risk_at = now;
        c.safe *= 0.65;
    }
    pub fn food(&mut self, p: Vec2, now: u64, amount: f64) {
        let c = self.cell(p);
        c.food = (decay(c.food, c.food_at, now, 100.0) + amount).clamp(-1.0, 1.0);
        c.food_at = now;
    }
    pub fn water(&mut self, p: Vec2) {
        self.cell(p).water = true;
    }
    pub fn places(&self, now: u64) -> impl Iterator<Item = Place> + '_ {
        self.cells.iter().map(move |(&k, c)| Place {
            position: center(k),
            visits: c.visits,
            risk: decay(c.risk, c.risk_at, now, 45.0),
            food: decay(c.food, c.food_at, now, 100.0),
            water: c.water,
            safety: c.safe,
        })
    }
    pub fn risk(&self, p: Vec2, now: u64) -> f64 {
        let k = key(p);
        let mut risk: f64 = 0.0;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(c) = self.cells.get(&(k.0 + dx, k.1 + dy)) {
                    risk = risk.max(
                        decay(c.risk, c.risk_at, now, 45.0)
                            * (1.0 - p.dist(center((k.0 + dx, k.1 + dy))) / (CELL_MM * 2.0))
                                .clamp(0.0, 1.0),
                    );
                }
            }
        }
        risk
    }
    pub fn preference(&self, p: Vec2, now: u64, hunger: f64) -> f64 {
        let food = self
            .cells
            .get(&key(p))
            .map_or(0.0, |c| decay(c.food, c.food_at, now, 100.0));
        let risk = self.risk(p, now);
        food * hunger * 0.9 - risk * (1.5 - 0.5 * self.traits.boldness)
    }
    pub fn begin_social(&mut self, peer: usize, mode: Mode, health: f64, gap: f64) {
        self.peers.entry(peer).or_default().encounters += 1;
        self.trial = Some(Trial {
            peer,
            mode,
            health,
            separation: gap,
        });
    }
    pub fn peer_history(&self) -> impl Iterator<Item = (usize, PeerHistory)> + '_ {
        self.peers.iter().map(|(&id, &r)| (id, r))
    }
    pub fn bitten_by(&mut self, peer: usize) {
        self.peers.entry(peer).or_default().bites_received += 1;
    }
    pub fn peer_caution(&self, peer: usize) -> f64 {
        self.peers.get(&peer).map_or(0.0, |r| {
            ((r.bites_received as f64) * 0.06 + (0.5 - r.attack.probability()).max(0.0) * 0.10)
                .min(0.20)
        })
    }
    pub fn finish_social(&mut self, peer: usize, health: f64, gap: f64, kill: bool) {
        let Some(t) = self.trial.take() else {
            return;
        };
        if t.peer != peer {
            return;
        }
        let history = self.peers.entry(peer).or_default();
        match t.mode {
            Mode::Evade => {
                let ok = health >= t.health - 1e-8 && gap > t.separation + 2.0;
                self.learning.evade.record(ok);
                history.evade.record(ok);
            }
            Mode::Threat => {
                let ok = health >= t.health - 1e-8 && gap > t.separation + 1.0;
                self.learning.defend.record(ok);
                history.defend.record(ok);
            }
            Mode::Stalk | Mode::Ambush | Mode::Strike => {
                self.learning.attack.record(kill);
                history.attack.record(kill);
            }
            _ => {}
        }
    }
    pub fn attacked_insect(&mut self) {
        self.hunt_attempt = true;
    }
    pub fn finish_hunt(&mut self, success: bool) {
        if self.hunt_attempt {
            self.learning.hunt.record(success);
            self.hunt_attempt = false;
        }
    }
    pub fn approach_bias(&self) -> f64 {
        let r = self.learning.hunt;
        if r.attempts < 2 {
            0.0
        } else {
            ((0.6 - r.probability()) * 0.22).clamp(0.0, 0.12)
        }
    }
    pub fn hunger_bias(&self) -> f64 {
        let p = self.learning.attack.probability();
        ((self.traits.aggression - 0.5) * 0.10
            + (self.traits.boldness - 0.5) * 0.05
            + (p - 0.5) * 0.14)
            .clamp(-0.07, 0.05)
    }
    pub fn observe_routine(&mut self, routine: Routine) {
        if routine != self.last_routine {
            match routine {
                Routine::Groom => self.routine_entries[0] += 1,
                Routine::Inspect => self.routine_entries[1] += 1,
                Routine::Shelter => self.routine_entries[2] += 1,
                Routine::None => {}
            }
            self.last_routine = routine;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_is_local_and_decays() {
        let mut c = Cognition::new(Personality::default());
        let p = Vec2::new(6.0, 6.0);
        let q = Vec2::new(60.0, 60.0);
        assert_eq!(c.risk(p, 0), 0.0);
        c.visit(p, 0, true);
        c.danger(p, 0, 1.0);
        assert!(c.risk(p, 0) > 0.9);
        assert_eq!(c.risk(q, 0), 0.0);
        assert!((c.risk(p, 45 * 240) - 0.5).abs() < 1e-9);
        c.food(q, 0, 0.8);
        assert!(c.preference(q, 0, 0.9) > c.preference(p, 0, 0.9));
        assert_eq!(c.places(0).count(), 2);
    }
    #[test]
    fn outcomes_change_policy_only_after_events() {
        let mut c = Cognition::new(Personality::default());
        assert_eq!(c.learning.hunt.attempts, 0);
        c.finish_hunt(false);
        assert_eq!(c.learning.hunt.attempts, 0);
        for _ in 0..3 {
            c.attacked_insect();
            c.finish_hunt(false);
        }
        assert!(c.approach_bias() > 0.0);
        c.begin_social(1, Mode::Evade, 1.0, 20.0);
        c.finish_social(1, 1.0, 26.0, false);
        assert_eq!(c.learning.evade.successes, 1);
        c.begin_social(1, Mode::Stalk, 1.0, 20.0);
        c.finish_social(1, 1.0, 30.0, false);
        assert!(c.hunger_bias() < 0.0);
        assert_eq!(Personality::seeded(45, 0), Personality::seeded(45, 0));
        assert_ne!(Personality::seeded(45, 0), Personality::seeded(45, 1));
    }
}
