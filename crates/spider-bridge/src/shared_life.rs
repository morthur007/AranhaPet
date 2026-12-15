//! I3: one authoritative physical arena, multiple independent hunters.
//! Canonical rigs stay unchanged. All ecology positions are millimetres.
use crate::{
    procedural_gait::{Species, DT},
    procedural_hunt::{Hunt, HuntPhase, SHARED_METABOLISM},
    procedural_life::Vitality,
    procedural_senses,
};
use serde::{Deserialize, Serialize};
use spider_brain::senses::{GroundPulse, Observer, Perception, Visual};
use spider_core::{rng::Pcg32, Vec2};
use spider_eco::ground::{Event, Kind, Prey, PreyState};
use spider_world::{arena::Arena, Rect};
use std::{fs, io::Write, path::Path};

pub const WIDTH_MM: f64 = 200.0;
pub const HEIGHT_MM: f64 = 140.0;
pub const ACTIVE_SPECIES: [Species; 2] = [Species::Phidippus, Species::Trochosa];
const POPULATION_CAP: usize = 18;
const START_POPULATION: usize = 10;
const TICKS_PER_SECOND: u64 = 240;
const CHECKPOINT_VERSION: u32 = 1;
// Replay-based persistence is exact within this version, but bounded.
const MAX_TICKS: u64 = 240 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub seed: u64,
    pub prey: bool,
    pub water: bool,
    pub prey_spacing: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            seed: 45,
            prey: true,
            water: true,
            prey_spacing: 1,
        }
    }
}

pub struct Animal {
    species: Species,
    hunt: Hunt,
    mm_per_u: f64,
    sense: Perception,
    target: Option<u64>,
    cooldown: Option<(u64, u64)>,
    vitality: Vitality,
    death_tick: Option<u64>,
    distance_mm: f64,
}

impl Animal {
    pub fn species(&self) -> Species {
        self.species
    }
    pub fn hunt(&self) -> &Hunt {
        &self.hunt
    }
    pub fn mm_per_u(&self) -> f64 {
        self.mm_per_u
    }
    pub fn body_mm(&self) -> f64 {
        self.hunt.motor().rig().body_length_u * self.mm_per_u
    }
    pub fn center(&self) -> Vec2 {
        self.hunt.frame().body.origin.xy() * self.mm_per_u
    }
    pub fn body_radius_mm(&self) -> f64 {
        self.hunt.motor().rig().body_extent * self.mm_per_u
    }
    pub fn target(&self) -> Option<u64> {
        self.target
    }
    pub fn vitality(&self) -> Vitality {
        self.vitality
    }
    pub fn death_seconds(&self) -> Option<f64> {
        self.death_tick.map(|tick| tick as f64 * DT)
    }
    pub fn meals(&self) -> u64 {
        self.hunt.meals()
    }
    pub fn distance_mm(&self) -> f64 {
        self.distance_mm
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Insect {
    pub id: u64,
    pub prey: Prey,
    // An attempt reservation is NOT a capture. Free insects continue moving.
    pub owner: Option<usize>,
    turn_at: u64,
    pulse: Option<Event>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub spawned: u64,
    pub captures: u64,
    pub escapes: u64,
    pub consumed: u64,
    pub carcasses: u64,
    pub attempts: u64,
    pub drinks: u64,
}

#[derive(Serialize, Deserialize)]
struct Save {
    version: u32,
    config: Config,
    tick: u64,
    fingerprint: u64,
}

pub struct SharedLife {
    config: Config,
    arena: Arena,
    water: Option<Vec2>,
    water_ready: f64,
    animals: Vec<Animal>,
    insects: Vec<Insect>,
    rng: Pcg32,
    next_id: u64,
    tick: u64,
    totals: Totals,
}

fn bounds() -> Result<Rect, String> {
    Rect::new(
        Vec2::new(-WIDTH_MM / 2.0, -HEIGHT_MM / 2.0),
        Vec2::new(WIDTH_MM / 2.0, HEIGHT_MM / 2.0),
    )
}

fn scaled_rect(rect: Rect, factor: f64) -> Result<Rect, String> {
    Rect::new(rect.min * factor, rect.max * factor)
}

fn profile(kind: Kind) -> (f64, f64) {
    // Radius (mm), nominal physical speed (mm/s). Engineering values,
    // not experimentally calibrated prey morphologies.
    match kind {
        Kind::Ant => (0.65, 11.0),
        Kind::Fly => (0.90, 65.0),
        Kind::Cricket => (1.35, 32.0),
        Kind::Caterpillar => (1.15, 4.0),
    }
}

fn free(state: PreyState) -> bool {
    matches!(
        state,
        PreyState::Free | PreyState::Escaped | PreyState::Detected | PreyState::Attacked
    )
}

impl SharedLife {
    pub fn new(root: &Path, config: Config) -> Result<Self, String> {
        if !(1..=6).contains(&config.prey_spacing) {
            return Err("prey spacing must be 1–6".into());
        }
        let base = bounds()?;
        let obstacles = vec![Rect::new(Vec2::new(13.0, -52.0), Vec2::new(27.0, -38.0))?];
        let empty = Arena::new(base, obstacles.clone(), Vec::new())?;
        let water = config.water.then_some(Vec2::new(0.0, 12.0));
        let mut terrain_rng = Pcg32::new(config.seed, 0x5445_5252);
        let mut points = Vec::new();
        for _ in 0..200 {
            let p = Vec2::new(
                terrain_rng.range(-67.0, 67.0),
                terrain_rng.range(-43.0, 43.0),
            );
            if empty.clear(p, p, 20.0) && points.iter().all(|&q: &Vec2| p.dist(q) > 12.0) {
                points.push(p);
                if points.len() == 14 {
                    break;
                }
            }
        }
        if points.len() < 4 {
            return Err("too few exploration locations".into());
        }
        let arena = Arena::new(base, obstacles.clone(), points.clone())?;
        let mut animals = Vec::new();
        for (species, origin) in ACTIVE_SPECIES
            .into_iter()
            .zip([Vec2::new(-44.0, -13.0), Vec2::new(44.0, 22.0)])
        {
            let hunt = Hunt::load(root, species, Kind::Ant)?;
            let mm_per_u = hunt.motor().rig().units.mm_to_u(1.0)?.recip();
            let factor = mm_per_u.recip();
            let local = Arena::new(
                scaled_rect(base, factor)?,
                obstacles
                    .iter()
                    .map(|&r| scaled_rect(r, factor))
                    .collect::<Result<_, _>>()?,
                points.iter().map(|&p| p * factor).collect(),
            )?;
            let hunt = hunt.in_shared_world(local, origin * factor, water.map(|p| p * factor))?;
            let body_mm = hunt.motor().rig().body_length_u * mm_per_u;
            animals.push(Animal {
                species,
                hunt,
                mm_per_u,
                sense: Perception::new(procedural_senses::profile(species), body_mm)?,
                target: None,
                cooldown: None,
                vitality: Vitality {
                    health: 1.0,
                    death: None,
                },
                death_tick: None,
                distance_mm: 0.0,
            });
        }
        let mut world = Self {
            config,
            arena,
            water,
            water_ready: 0.0,
            animals,
            insects: Vec::new(),
            rng: Pcg32::new(config.seed, 0x5052_4559),
            next_id: 1,
            tick: 0,
            totals: Totals::default(),
        };
        if config.prey {
            for _ in 0..START_POPULATION {
                world.spawn()?;
            }
        }
        world.validate()?;
        Ok(world)
    }

    pub fn config(&self) -> Config {
        self.config
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn elapsed(&self) -> f64 {
        self.tick as f64 * DT
    }
    pub fn arena(&self) -> &Arena {
        &self.arena
    }
    pub fn animals(&self) -> &[Animal] {
        &self.animals
    }
    pub fn insects(&self) -> &[Insect] {
        &self.insects
    }
    pub fn water(&self) -> Option<Vec2> {
        self.water
    }
    pub fn water_ready(&self) -> bool {
        self.water.is_some() && self.elapsed() >= self.water_ready
    }
    pub fn totals(&self) -> Totals {
        self.totals
    }

    fn spawn(&mut self) -> Result<(), String> {
        if self.insects.len() >= POPULATION_CAP {
            return Ok(());
        }
        let kind = Kind::ALL[(self.rng.next_u32() as usize) % Kind::ALL.len()];
        let (radius, _) = profile(kind);
        for _ in 0..40 {
            let p = Vec2::new(
                self.rng
                    .range(-WIDTH_MM / 2.0 + radius, WIDTH_MM / 2.0 - radius),
                self.rng
                    .range(-HEIGHT_MM / 2.0 + radius, HEIGHT_MM / 2.0 - radius),
            );
            if !self.arena.clear(p, p, radius)
                || self
                    .animals
                    .iter()
                    .any(|a| a.center().dist(p) < 1.3 * a.body_mm())
                || self
                    .insects
                    .iter()
                    .any(|i| i.prey.position.xy().dist(p) < radius + i.prey.radius())
            {
                continue;
            }
            let direction = Vec2::from_angle(self.rng.range(0.0, std::f64::consts::TAU));
            let turn_at = self.tick + (self.rng.range(0.6, 3.2) / DT).ceil() as u64;
            self.insects.push(Insect {
                id: self.next_id,
                prey: Prey::sized(kind, p, direction, radius),
                owner: None,
                turn_at,
                pulse: None,
            });
            self.next_id = self
                .next_id
                .checked_add(1)
                .ok_or("insect identity exhausted")?;
            self.totals.spawned += 1;
            break;
        }
        Ok(())
    }

    fn move_insects(&mut self) {
        let arena = &self.arena;
        let animals = &self.animals;
        for insect in &mut self.insects {
            insect.pulse = None;
            if !free(insect.prey.state) {
                continue;
            }
            if self.tick >= insect.turn_at {
                let angle = self.rng.range(-1.15, 1.15);
                insect
                    .prey
                    .redirect(Vec2::from_angle(insect.prey.heading() + angle));
                insect.turn_at = self.tick + (self.rng.range(0.6, 3.2) / DT).ceil() as u64;
            }
            let p = insect.prey.position.xy();
            let hunter = animals
                .iter()
                .filter(|a| a.vitality.death.is_none())
                .map(Animal::center)
                .min_by(|a, b| a.dist(p).total_cmp(&b.dist(p)))
                .unwrap_or(Vec2::new(1e6, 1e6));
            let (radius, speed) = profile(insect.prey.kind);
            insect.pulse =
                insect
                    .prey
                    .advance_scaled(DT, hunter, speed / insect.prey.kind.speed(), |a, b| {
                        arena.clear(a, b, radius)
                    });
        }
    }

    fn sample(&mut self, index: usize) -> Result<(), String> {
        let now = self.elapsed();
        let arena = &self.arena;
        let animal = &mut self.animals[index];
        let visual = self
            .insects
            .iter()
            .filter(|i| free(i.prey.state))
            .map(|i| Visual {
                id: i.id,
                position: i.prey.position,
                velocity: i.prey.velocity,
                class: procedural_senses::prey_class(i.prey.kind),
            })
            .collect::<Vec<_>>();
        let pulses = self
            .insects
            .iter()
            .filter(|i| i.pulse == Some(Event::Vibration))
            .map(|i| GroundPulse {
                id: i.id,
                position: i.prey.position.xy(),
                amplitude: 1.0,
            })
            .collect::<Vec<_>>();
        let observer = Observer {
            center: animal.center(),
            heading: animal.hunt.frame().body.yaw,
        };
        animal
            .sense
            .sample(now, observer, &visual, &pulses, |a, b| {
                arena.clear(a, b, 0.0)
            })
    }

    fn acquire(&mut self, index: usize) {
        let a = &self.animals[index];
        if a.target.is_some() || !matches!(a.hunt.phase(), HuntPhase::Observe | HuntPhase::Explore)
        {
            return;
        }
        let candidate = self
            .insects
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                i.owner.is_none()
                    && free(i.prey.state)
                    && !a
                        .cooldown
                        .is_some_and(|(id, until)| id == i.id && self.tick < until)
            })
            .filter_map(|(slot, i)| {
                let cue = a.sense.live(i.id)?;
                if !a.hunt.hunt_motivation(cue) {
                    return None;
                }
                // Rank only the sensed estimate, never the true unseen pose.
                let score = cue.confidence / (1.0 + cue.position.dist(a.center()) / a.body_mm());
                Some((slot, score))
            })
            .max_by(|(ia, sa), (ib, sb)| sa.total_cmp(sb).then_with(|| ib.cmp(ia)));
        if let Some((slot, _)) = candidate {
            let id = self.insects[slot].id;
            self.insects[slot].owner = Some(index);
            self.animals[index].target = Some(id);
            self.totals.attempts += 1;
        }
    }

    fn release(&mut self, index: usize) {
        let a = &mut self.animals[index];
        if let Some(id) = a.target.take() {
            a.cooldown = Some((id, self.tick + 2 * TICKS_PER_SECOND));
            if let Some(i) = self.insects.iter_mut().find(|i| i.id == id) {
                i.owner = None;
                if i.prey.state == PreyState::Held {
                    let _ = i.prey.escape();
                    self.totals.escapes += 1;
                }
            }
        }
        a.hunt.shared_target(None, None);
    }

    fn animal_step(&mut self, index: usize) -> Result<(), String> {
        if self.animals[index].vitality.death.is_some() {
            return Ok(());
        }
        self.sample(index)?;
        self.acquire(index);
        let scale = self.animals[index].mm_per_u;
        // Both animals share collision avoidance, including a planned leap corridor.
        let own_radius = self.animals[index].body_radius_mm();
        let peers = self
            .animals
            .iter()
            .enumerate()
            .filter(|(id, _)| *id != index)
            .map(|(_, other)| {
                let gap = (own_radius + other.body_radius_mm()) / scale;
                if other.vitality.death.is_some() {
                    let p = other.center() * scale.recip();
                    (p, p, gap)
                } else {
                    let (p, q) = other.hunt.shared_corridor();
                    (
                        p * (other.mm_per_u / scale),
                        q * (other.mm_per_u / scale),
                        gap,
                    )
                }
            })
            .collect();
        let slot = self.animals[index]
            .target
            .and_then(|id| self.insects.iter().position(|i| i.id == id));
        let source = slot.map(|s| self.insects[s].prey.rescaled(scale.recip()));
        let pulse = slot.and_then(|s| self.insects[s].pulse);
        let a = &mut self.animals[index];
        let before = a.center();
        a.hunt.shared_peers(peers);
        a.hunt.shared_water(self.water_ready);
        a.hunt.shared_target(source, pulse);
        a.hunt
            .step()
            .map_err(|e| format!("{} tick {}: {e}", a.species.id(), self.tick))?;
        a.distance_mm += before.dist(a.center());
        if let Some(ready) = a.hunt.shared_water_ready() {
            if ready > self.water_ready + 1e-8 {
                self.totals.drinks += 1;
                self.water_ready = ready;
            }
        }
        // Only a successful local contact may move a free insect into ownership.
        // While free, its pose/direction/age remain entirely ecosystem-owned.
        let mut release = a.hunt.prey().is_empty()
            || matches!(a.hunt.phase(), HuntPhase::Rest | HuntPhase::Drink)
                && a.hunt.prey().first().is_some_and(|p| free(p.state));
        if let Some(slot) = slot {
            if let Some(local) = a.hunt.prey().first() {
                let i = &mut self.insects[slot];
                let old = i.prey.state;
                if matches!(
                    local.state,
                    PreyState::Held | PreyState::Immobilized | PreyState::Consumed
                ) || !free(old) && local.state == PreyState::Escaped
                {
                    i.prey = local.rescaled(scale);
                    if free(old) && !free(local.state) {
                        self.totals.captures += 1;
                    }
                    if old != PreyState::Escaped && local.state == PreyState::Escaped {
                        self.totals.escapes += 1;
                        release = true;
                    }
                    if old != PreyState::Consumed && local.state == PreyState::Consumed {
                        self.totals.consumed += 1;
                        release = true;
                    }
                }
            }
        }
        a.vitality.advance(a.hunt.needs(), DT * SHARED_METABOLISM);
        if a.vitality.death.is_some() {
            a.death_tick = Some(self.tick);
            release = true;
        }
        // Do not abandon a flight mid-air, even if its prey escapes.
        if (release
            && !matches!(
                a.hunt.phase(),
                HuntPhase::Prepare | HuntPhase::Impulse | HuntPhase::Flight | HuntPhase::Land
            ))
            || a.vitality.death.is_some()
        {
            self.release(index);
        }
        Ok(())
    }

    pub fn step(&mut self) -> Result<(), String> {
        if self.tick >= MAX_TICKS {
            return Err("shared world replay checkpoint limit reached (3600 s)".into());
        }
        self.tick += 1;
        let interval = 12 * TICKS_PER_SECOND * u64::from(self.config.prey_spacing);
        if self.config.prey && self.tick.is_multiple_of(interval) {
            self.spawn()?;
        }
        self.move_insects();
        // Rotate arbitration priority each tick; independent of call batching.
        let count = self.animals.len();
        let first = (self.tick % count as u64) as usize;
        for offset in 0..count {
            self.animal_step((first + offset) % count)?;
        }
        self.insects.retain(|i| {
            let carcass = i.owner.is_none() && i.prey.state == PreyState::Immobilized;
            if carcass {
                self.totals.carcasses += 1;
            }
            !carcass && i.prey.state != PreyState::Consumed
        });
        self.validate()
    }

    pub fn advance_ticks(&mut self, ticks: u64) -> Result<(), String> {
        if ticks > MAX_TICKS - self.tick {
            return Err("shared world tick limit exceeded".into());
        }
        for _ in 0..ticks {
            self.step()?;
        }
        Ok(())
    }

    /// World invariants; a failed skill/geometry is never converted to food.
    pub fn validate(&self) -> Result<(), String> {
        if self.insects.len() > POPULATION_CAP
            || self.totals.spawned
                != self.insects.len() as u64 + self.totals.consumed + self.totals.carcasses
        {
            return Err("population conservation failed".into());
        }
        for (index, a) in self.animals.iter().enumerate() {
            if !a.center().is_finite()
                || !a.hunt.frame().issues.is_empty()
                || !self.arena.clear(a.center(), a.center(), 0.0)
            {
                return Err(format!("invalid shared pose for {}", a.species.id()));
            }
            if self
                .insects
                .iter()
                .filter(|i| i.owner == Some(index))
                .count()
                != usize::from(a.target.is_some())
                || a.target.is_some_and(|id| {
                    !self
                        .insects
                        .iter()
                        .any(|i| i.id == id && i.owner == Some(index))
                })
            {
                return Err("inconsistent target reservation".into());
            }
        }
        for i in &self.insects {
            if !i.prey.position.is_finite()
                || i.prey.position.z < 0.0
                || !self
                    .arena
                    .clear(i.prey.position.xy(), i.prey.position.xy(), 0.0)
                || !free(i.prey.state) && i.owner.is_none()
            {
                return Err("invalid shared insect pose or ownership".into());
            }
        }
        for (i, a) in self.animals.iter().enumerate() {
            for b in &self.animals[i + 1..] {
                if a.center().dist(b.center()) + 1e-6 < a.body_radius_mm() + b.body_radius_mm() {
                    return Err("shared body clearance violated".into());
                }
            }
        }
        Ok(())
    }

    /// Fingerprint visible physical state, ecology, needs and learned outcomes.
    /// Reconstruction additionally replays hidden motor/sense/RNG state.
    pub fn fingerprint(&self) -> u64 {
        let mut text = format!(
            "{:?}|{}|{:?}|{}|{}|{:?}|{:?}",
            self.config,
            self.tick,
            self.totals,
            self.water_ready,
            self.next_id,
            self.rng,
            self.insects
        );
        use std::fmt::Write as _;
        for a in &self.animals {
            write!(
                &mut text,
                "|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}|{:?}|{:?}",
                a.species,
                a.target,
                a.cooldown,
                a.vitality,
                a.death_tick,
                a.hunt.needs(),
                a.hunt.brain().experience(),
                a.meals(),
                a.distance_mm,
                a.hunt.phase(),
                a.hunt.frame()
            )
            .expect("write to String");
        }
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let data = ron::to_string(&Save {
            version: CHECKPOINT_VERSION,
            config: self.config,
            tick: self.tick,
            fingerprint: self.fingerprint(),
        })
        .map_err(|e| e.to_string())?;
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&name)
            .map_err(|e| e.to_string())?;
        let result = file
            .write_all(data.as_bytes())
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&name, path));
        if result.is_err() {
            let _ = fs::remove_file(&name);
        }
        result.map_err(|e| e.to_string())
    }

    pub fn load(root: &Path, path: &Path) -> Result<Self, String> {
        let save: Save = ron::from_str(&fs::read_to_string(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if save.version != CHECKPOINT_VERSION || save.tick > MAX_TICKS {
            return Err("unsupported shared world checkpoint".into());
        }
        let mut world = Self::new(root, save.config)?;
        world.advance_ticks(save.tick)?;
        if world.fingerprint() != save.fingerprint {
            return Err("checkpoint replay mismatch: code/rig/config changed".into());
        }
        Ok(world)
    }
}
