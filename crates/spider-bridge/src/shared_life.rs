//! I3: one authoritative physical arena, multiple independent hunters.
//! Canonical rigs stay unchanged. All ecology positions are millimetres.
use crate::biology::{BioState, Taxon};
use crate::{
    cognition::{Cognition, Personality, DECISION_TICKS, VIBRATION_TICKS, VISUAL_TICKS},
    procedural_gait::{GroundCommand, Species, DT},
    procedural_hunt::{Hunt, HuntPhase, SHARED_METABOLISM},
    procedural_life::Vitality,
    procedural_senses,
    social::{self, Assessment, Channel, Cue, Mode},
};
use serde::{Deserialize, Serialize};
use spider_brain::senses::{GroundPulse, Observer, Perception, Visual};
use spider_core::{rng::Pcg32, vec3::Vec3, Vec2};
use spider_eco::ground::{Event, Kind, Prey, PreyState};
use spider_world::{arena::Arena, Rect};
use std::{fs, io::Write, path::Path};

pub const WIDTH_MM: f64 = 200.0;
pub const HEIGHT_MM: f64 = 140.0;
pub const ACTIVE_SPECIES: [Species; 2] = [Species::Phidippus, Species::Trochosa];
const POPULATION_CAP: usize = 18;
const START_POPULATION: usize = 10;
const TICKS_PER_SECOND: u64 = 240;
const CHECKPOINT_VERSION: u32 = 4;
pub const MAX_ANIMALS: usize = 8;
fn one() -> u8 {
    1
}
// Direct snapshots do not require replay; cap numerical horizon at ten simulated years.
const MAX_TICKS: u64 = 240 * 86_400 * 365 * 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encounter {
    #[default]
    Normal,
    Face,
    Jump,
    Wolf,
    Corner,
    Courtship,
    Ambush,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub seed: u64,
    pub prey: bool,
    pub water: bool,
    pub prey_spacing: u8,
    #[serde(default)]
    pub encounter: Encounter,
    #[serde(default = "one")]
    pub phidippus: u8,
    #[serde(default = "one")]
    pub trochosa: u8,
    #[serde(default, skip_serializing_if = "zero")]
    pub maratus: u8,
    #[serde(default, skip_serializing_if = "zero")]
    pub maratus_females: u8,
    #[serde(default, skip_serializing_if = "zero")]
    pub misumena: u8,
    /// Optional physical habitat size for a fresh desktop session (mm).
    /// None preserves the original research arena and checkpoint signatures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_mm: Option<[u16; 2]>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            seed: 45,
            prey: true,
            water: true,
            prey_spacing: 1,
            encounter: Encounter::Normal,
            phidippus: 1,
            trochosa: 1,
            maratus: 0,
            maratus_females: 0,
            misumena: 0,
            desktop_mm: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Social {
    mode: Mode,
    peer: Option<usize>,
    cue: Option<Cue>,
    goal: Option<Vec2>,
    since: u64,
    until: u64,
    jumped: bool,
    touch: Option<Vec3>,
    next_bite: u64,
    gripped_until: u64,
    feed: f64,
}

pub struct Animal {
    species: Species,
    bio: BioState,
    hunt: Hunt,
    mm_per_u: f64,
    sense: Perception,
    target: Option<u64>,
    cooldown: Option<(u64, u64)>,
    vitality: Vitality,
    death_tick: Option<u64>,
    distance_mm: f64,
    social: Social,
    cognition: Cognition,
    peer_cues: Vec<Option<Cue>>,
    peer_meals: u64,
    carcass_consumed: bool,
}

impl Animal {
    /// Legacy controller family, kept for regression APIs. Use taxon for biological identity.
    pub fn taxon(&self) -> Taxon {
        self.hunt.taxon()
    }
    pub fn biology(&self) -> BioState {
        self.bio
    }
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
    pub fn social_mode(&self) -> Mode {
        self.social.mode
    }
    pub fn social_peer(&self) -> Option<usize> {
        self.social.peer
    }
    pub fn cognition(&self) -> &Cognition {
        &self.cognition
    }
    pub fn social_cue(&self) -> Option<Cue> {
        self.social.cue
    }
    pub fn peer_meals(&self) -> u64 {
        self.peer_meals
    }
    pub fn carcass_consumed(&self) -> bool {
        self.carcass_consumed
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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
    pub encounters: u64,
    pub evades: u64,
    pub displays: u64,
    pub peer_attacks: u64,
    pub peer_jumps: u64,
    pub peer_bites: u64,
    pub peer_kills: u64,
    pub peer_meals: u64,
}

#[derive(Serialize, Deserialize)]
struct LegacySave {
    version: u32,
    config: Config,
    tick: u64,
    fingerprint: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AnimalSnapshot {
    species: Species,
    #[serde(default, skip_serializing_if = "BioState::is_default")]
    bio: BioState,
    hunt: crate::procedural_hunt::HuntSnapshot,
    mm_per_u: f64,
    sense: Perception,
    target: Option<u64>,
    cooldown: Option<(u64, u64)>,
    vitality: Vitality,
    death_tick: Option<u64>,
    distance_mm: f64,
    social: Social,
    cognition: Cognition,
    peer_cues: Vec<Option<Cue>>,
    peer_meals: u64,
    carcass_consumed: bool,
}

impl Animal {
    fn snapshot(&self) -> AnimalSnapshot {
        AnimalSnapshot {
            species: self.species,
            bio: self.bio,
            hunt: self.hunt.snapshot(),
            mm_per_u: self.mm_per_u,
            sense: self.sense.clone(),
            target: self.target,
            cooldown: self.cooldown,
            vitality: self.vitality,
            death_tick: self.death_tick,
            distance_mm: self.distance_mm,
            social: self.social,
            cognition: self.cognition.clone(),
            peer_cues: self.peer_cues.clone(),
            peer_meals: self.peer_meals,
            carcass_consumed: self.carcass_consumed,
        }
    }

    fn restore_snapshot(&mut self, state: AnimalSnapshot) -> Result<(), String> {
        if self.species != state.species
            || self.mm_per_u.to_bits() != state.mm_per_u.to_bits()
            || !state.distance_mm.is_finite()
            || state.distance_mm < 0.0
            || (state.vitality.death.is_some() != state.death_tick.is_some())
            || (state.vitality.health == 0.0) != state.vitality.death.is_some()
        {
            return Err("invalid snapshot animal identity or vitality".into());
        }
        self.hunt.restore_snapshot(state.hunt)?;
        self.bio = state.bio;
        self.sense = state.sense;
        self.target = state.target;
        self.cooldown = state.cooldown;
        self.vitality = state.vitality;
        self.death_tick = state.death_tick;
        self.distance_mm = state.distance_mm;
        self.social = state.social;
        self.cognition = state.cognition;
        self.peer_cues = state.peer_cues;
        self.peer_meals = state.peer_meals;
        self.carcass_consumed = state.carcass_consumed;
        Ok(())
    }
}

// Static geometry is rebuilt once from the saved configuration and verified.
// The payload stores all mutable simulation state, not just visible poses.
#[derive(Serialize, Deserialize)]
struct WorldSnapshot {
    tick: u64,
    water_ready: f64,
    animals: Vec<AnimalSnapshot>,
    insects: Vec<Insect>,
    rng: Pcg32,
    next_id: u64,
    totals: Totals,
}

#[derive(Serialize, Deserialize)]
struct SnapshotFile {
    version: u32,
    config: Config,
    static_signature: u64,
    checksum: u64,
    payload: String,
}

const MAX_SAVE_BYTES: u64 = 16 * 1024 * 1024;
const LEGACY_MAX_TICKS: u64 = 240 * 3600;

fn hash_bytes(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

fn snapshot_checksum(config: Config, signature: u64, payload: &str) -> u64 {
    hash_bytes(format!("{config:?}|{signature}|{payload}").bytes())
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

fn zero(x: &u8) -> bool {
    *x == 0
}
impl Config {
    pub fn expanded(self) -> bool {
        self.maratus > 0 || self.maratus_females > 0 || self.misumena > 0
    }
    pub fn dimensions(self) -> (f64, f64) {
        if let Some([w, h]) = self.desktop_mm {
            return (f64::from(w), f64::from(h));
        }
        self.reference_dimensions()
    }
    fn reference_dimensions(self) -> (f64, f64) {
        if self.expanded() {
            (250.0, 175.0)
        } else {
            (WIDTH_MM, HEIGHT_MM)
        }
    }
    // Scale only habitat landmarks, never an animal, radius or speed.
    fn terrain_point(self, p: Vec2) -> Vec2 {
        if self.desktop_mm.is_none() {
            return p;
        }
        let (w, h) = self.dimensions();
        let (rw, rh) = self.reference_dimensions();
        Vec2::new(p.x * w / rw, p.y * h / rh)
    }
    fn population_cap(self) -> usize {
        if self.expanded() {
            28
        } else {
            POPULATION_CAP
        }
    }
    fn start_population(self) -> usize {
        if self.expanded() {
            15
        } else {
            START_POPULATION
        }
    }
}
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Config");
        d.field("seed", &self.seed)
            .field("prey", &self.prey)
            .field("water", &self.water)
            .field("prey_spacing", &self.prey_spacing)
            .field("encounter", &self.encounter)
            .field("phidippus", &self.phidippus)
            .field("trochosa", &self.trochosa);
        if self.expanded() {
            d.field("maratus", &self.maratus)
                .field("maratus_females", &self.maratus_females)
                .field("misumena", &self.misumena);
        }
        if let Some(size) = self.desktop_mm {
            d.field("desktop_mm", &size);
        }
        d.finish()
    }
}
fn flower_patches(config: Config) -> [crate::biology::Patch; 4] {
    use crate::biology::Patch;
    [
        Patch {
            center: Vec2::new(-75.0, -36.0),
            radius: 12.0,
            yellow: 0.0,
        },
        Patch {
            center: Vec2::new(68.0, -36.0),
            radius: 12.0,
            yellow: 1.0,
        },
        Patch {
            center: Vec2::new(-65.0, 43.0),
            radius: 12.0,
            yellow: 1.0,
        },
        Patch {
            center: Vec2::new(67.0, 44.0),
            radius: 12.0,
            yellow: 0.0,
        },
    ]
    .map(|mut patch| {
        patch.center = config.terrain_point(patch.center);
        patch
    })
}
fn bounds(config: Config) -> Result<Rect, String> {
    let (w, h) = config.dimensions();
    Rect::new(Vec2::new(-w / 2.0, -h / 2.0), Vec2::new(w / 2.0, h / 2.0))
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
        if config.desktop_mm.is_some_and(|[w, h]| {
            !(160..=1000).contains(&w)
                || !(96..=1000).contains(&h)
                || config.encounter != Encounter::Normal
        }) {
            return Err("desktop habitat must be 160–1000 × 96–1000 mm, normal encounter".into());
        }
        let population = [
            config.phidippus,
            config.trochosa,
            config.maratus,
            config.maratus_females,
            config.misumena,
        ]
        .into_iter()
        .map(usize::from)
        .sum::<usize>();
        if !(1..=MAX_ANIMALS).contains(&population)
            || (config.encounter != Encounter::Normal
                && match config.encounter {
                    Encounter::Normal => false,
                    Encounter::Courtship => {
                        config.maratus != 1 || config.maratus_females != 1 || population != 2
                    }
                    Encounter::Ambush => config.misumena != 1 || population != 1,
                    _ => config.phidippus != 1 || config.trochosa != 1 || config.expanded(),
                })
        {
            return Err(
                "shared population must be 1–8; encounter fixtures require one of each species"
                    .into(),
            );
        }
        let base = bounds(config)?;
        let obstacles = vec![Rect::new(
            config.terrain_point(Vec2::new(13.0, -52.0)),
            config.terrain_point(Vec2::new(27.0, -38.0)),
        )?];
        let empty = Arena::new(base, obstacles.clone(), Vec::new())?;
        let water = config
            .water
            .then_some(config.terrain_point(Vec2::new(0.0, 12.0)));
        let mut terrain_rng = Pcg32::new(config.seed, 0x5445_5252);
        let mut points = Vec::new();
        let expansion = if config.expanded() { 1.25 } else { 1.0 };
        for _ in 0..200 {
            let p = config.terrain_point(Vec2::new(
                terrain_rng.range(-67.0 * expansion, 67.0 * expansion),
                terrain_rng.range(-43.0 * expansion, 43.0 * expansion),
            ));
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
        if config.expanded() {
            points.extend(flower_patches(config).iter().map(|p| p.center));
        }
        let arena = Arena::new(base, obstacles.clone(), points.clone())?;
        let mut animals: Vec<Animal> = Vec::new();
        // Stable IDs are slots; dead/consumed spiders are never removed or reused.
        let mut species_list = Vec::with_capacity(population);
        for round in 0..config.phidippus.max(config.trochosa) {
            if round < config.phidippus {
                species_list.push(Taxon::Phidippus);
            }
            if round < config.trochosa {
                species_list.push(Taxon::Trochosa);
            }
        }
        species_list.extend(std::iter::repeat_n(
            Taxon::MaratusMale,
            usize::from(config.maratus),
        ));
        species_list.extend(std::iter::repeat_n(
            Taxon::MaratusFemale,
            usize::from(config.maratus_females),
        ));
        species_list.extend(std::iter::repeat_n(
            Taxon::Misumena,
            usize::from(config.misumena),
        ));
        for (id, taxon) in species_list.into_iter().enumerate() {
            let species = taxon.controller();
            let origin = config.terrain_point(if species == Species::Phidippus {
                Vec2::new(-44.0, -13.0)
            } else {
                Vec2::new(44.0, 22.0)
            });
            let hunt =
                Hunt::load_taxon(root, taxon, Kind::Ant)?.with_refined_gestures(config.expanded());
            let mm_per_u = hunt.motor().rig().units.mm_to_u(1.0)?.recip();
            let factor = mm_per_u.recip();
            let first = species == Species::Phidippus;
            let margin = hunt.motor().rig().r_max * mm_per_u;
            let radius = hunt.motor().rig().body_extent * mm_per_u;
            let spawn_clear = |p: Vec2| {
                arena.clear(p, p, margin)
                    && animals
                        .iter()
                        .all(|a| a.center().dist(p) > a.body_radius_mm() + radius + 5.0)
            };
            let (origin, yaw, hunger) = match config.encounter {
                Encounter::Normal => {
                    let point = if spawn_clear(origin) {
                        origin
                    } else {
                        // Maximin placement on legal world coordinates, not a relocation after birth.
                        (-8..=8)
                            .flat_map(|x| {
                                (-5..=5).map(move |y| {
                                    config.terrain_point(Vec2::new(
                                        f64::from(x) * 10.0,
                                        f64::from(y) * 10.0,
                                    ))
                                })
                            })
                            .filter(|p| spawn_clear(*p))
                            .max_by(|a, b| {
                                let separation = |p: Vec2| {
                                    animals
                                        .iter()
                                        .map(|q| q.center().dist(p))
                                        .fold(f64::INFINITY, f64::min)
                                };
                                separation(*a).total_cmp(&separation(*b))
                            })
                            .ok_or("arena has no legal spawn for requested population")?
                    };
                    (
                        point,
                        if id < 2 {
                            0.0
                        } else {
                            terrain_rng.range(-std::f64::consts::PI, std::f64::consts::PI)
                        },
                        0.64,
                    )
                }
                Encounter::Courtship => {
                    if taxon == Taxon::MaratusMale {
                        (Vec2::new(-5.0, 0.0), 0.0, 0.42)
                    } else {
                        (
                            animals[0].center()
                                + Vec2::new(animals[0].body_radius_mm() + radius + 3.6, 0.0),
                            std::f64::consts::PI,
                            0.42,
                        )
                    }
                }
                Encounter::Ambush => (flower_patches(config)[0].center, 0.0, 0.83),
                Encounter::Face => (
                    Vec2::new(if first { -12.0 } else { 12.0 }, 0.0),
                    if first { 0.0 } else { std::f64::consts::PI },
                    0.55,
                ),
                Encounter::Jump => (
                    Vec2::new(if first { -14.0 } else { 14.0 }, 0.0),
                    0.0,
                    if first { 0.97 } else { 0.48 },
                ),
                Encounter::Wolf => (
                    Vec2::new(if first { 14.0 } else { -14.0 }, 0.0),
                    0.0,
                    if first { 0.48 } else { 0.97 },
                ),
                Encounter::Corner if first => (
                    Vec2::new(
                        -WIDTH_MM / 2.0 + margin + 0.15,
                        -HEIGHT_MM / 2.0 + margin + 0.15,
                    ),
                    std::f64::consts::FRAC_PI_4,
                    0.55,
                ),
                Encounter::Corner => {
                    let other = &animals[0];
                    let distance =
                        other.body_radius_mm() + hunt.motor().rig().body_extent * mm_per_u + 0.8;
                    (
                        other.center() + Vec2::from_angle(std::f64::consts::FRAC_PI_4) * distance,
                        -3.0 * std::f64::consts::FRAC_PI_4,
                        0.55,
                    )
                }
            };
            let local = Arena::new(
                scaled_rect(base, factor)?,
                obstacles
                    .iter()
                    .map(|&r| scaled_rect(r, factor))
                    .collect::<Result<_, _>>()?,
                points.iter().map(|&p| p * factor).collect(),
            )?;
            let mut hunt =
                hunt.in_shared_world(local, origin * factor, water.map(|p| p * factor))?;
            if yaw != 0.0 || config.encounter != Encounter::Normal {
                hunt.shared_initial_pose(yaw, hunger)?;
            }
            let traits = if config.encounter == Encounter::Normal {
                Personality::seeded(config.seed, id)
            } else {
                Personality::default()
            };
            let body_mm = hunt.motor().rig().body_length_u * mm_per_u;
            let mut sense = Perception::new(procedural_senses::profile(species), body_mm)?;
            taxon.tune_senses(&mut sense);
            animals.push(Animal {
                bio: BioState::default(),
                species,
                hunt,
                mm_per_u,
                sense,
                target: None,
                cooldown: None,
                vitality: Vitality {
                    health: 1.0,
                    death: None,
                },
                death_tick: None,
                distance_mm: 0.0,
                social: Social::default(),
                cognition: Cognition::new(traits),
                peer_cues: vec![None; population],
                peer_meals: 0,
                carcass_consumed: false,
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
            for _ in 0..config.start_population() {
                world.spawn()?;
            }
        }
        if config.encounter == Encounter::Ambush {
            let a = &world.animals[0];
            let point = a.center() + Vec2::new(1.35 * a.body_mm(), 0.0);
            world.introduce_insect(Kind::Caterpillar, point, std::f64::consts::PI)?;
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
        if self.insects.len() >= self.config.population_cap() {
            return Ok(());
        }
        let kind = Kind::ALL[(self.rng.next_u32() as usize) % Kind::ALL.len()];
        let (radius, _) = profile(kind);
        for _ in 0..40 {
            let p = Vec2::new(
                self.rng.range(
                    -self.config.dimensions().0 / 2.0 + radius,
                    self.config.dimensions().0 / 2.0 - radius,
                ),
                self.rng.range(
                    -self.config.dimensions().1 / 2.0 + radius,
                    self.config.dimensions().1 / 2.0 - radius,
                ),
            );
            if !self.arena.clear(p, p, radius)
                || self
                    .animals
                    .iter()
                    .any(|a| !a.carcass_consumed && a.center().dist(p) < 1.3 * a.body_mm())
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
                let mut direction = Vec2::from_angle(insect.prey.heading() + angle);
                if self.config.expanded() && insect.prey.kind == Kind::Fly {
                    let pos = insect.prey.position.xy();
                    if let Some(p) = flower_patches(self.config)
                        .into_iter()
                        .filter(|p| p.center.dist(pos) < 38.0)
                        .min_by(|a, b| a.center.dist(pos).total_cmp(&b.center.dist(pos)))
                    {
                        direction = (direction + (p.center - pos).normalized_or_zero() * 0.42)
                            .normalized_or_zero();
                    }
                }
                insect.prey.redirect(direction);
                insect.turn_at = self.tick + (self.rng.range(0.6, 3.2) / DT).ceil() as u64;
            }
            let p = insect.prey.position.xy();
            let hunter = animals
                .iter()
                .filter(|a| a.vitality.death.is_none())
                .filter(|a| {
                    insect.prey.kind != Kind::Ant
                        || a.taxon() != Taxon::Misumena
                        || p.dist(a.center())
                            < insect.prey.radius() * 12.0 * (1.0 - a.bio.contrast_reduction)
                })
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
                if a.taxon().maratus()
                    && matches!(
                        a.sense.remembered_class(i.id),
                        Some(
                            spider_brain::senses::PreyClass::Cricket
                                | spider_brain::senses::PreyClass::Caterpillar
                        )
                    )
                {
                    return None;
                }
                if !a.hunt.hunt_motivation(cue)
                    || (a.taxon() == Taxon::Misumena
                        && cue.position.dist(a.center()) > 1.42 * a.body_mm())
                {
                    return None;
                }
                // Rank only the sensed estimate, never the true unseen pose.
                let risk = a.cognition.risk(cue.position, self.tick);
                let score = cue.confidence / (1.0 + cue.position.dist(a.center()) / a.body_mm())
                    * (1.0 - 0.45 * risk);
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
            let fed = self
                .insects
                .iter()
                .any(|i| i.id == id && i.prey.state == PreyState::Consumed);
            let attempts = a.cognition.learning.hunt.attempts;
            a.cognition.finish_hunt(fed);
            if fed {
                a.cognition.food(
                    a.hunt.frame().body.origin.xy() * a.mm_per_u,
                    self.tick,
                    0.65,
                );
            } else if a.cognition.learning.hunt.attempts > attempts {
                a.cognition.food(
                    a.hunt.frame().body.origin.xy() * a.mm_per_u,
                    self.tick,
                    -0.12,
                );
            }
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

    /// Perception of another spider is independent of the insect identity space.
    /// Visual cues reveal approximate size/heading; vibrations reveal location
    /// only. The near-field guard is a conservative contact/proximity proxy.
    fn peer_cue(&self, index: usize, peer: usize) -> Option<Cue> {
        let a = &self.animals[index];
        let b = &self.animals[peer];
        if b.carcass_consumed {
            return None;
        }
        let delta = b.center() - a.center();
        let l = a.body_mm();
        let distance = delta.len();
        let heading = Vec2::from_angle(a.hunt.frame().body.yaw);
        let bearing = heading.cross(delta).atan2(heading.dot(delta)).abs();
        let (range, half_angle, detail) = if a.taxon() == Taxon::Misumena {
            (2.5, 110.0_f64, 1.6)
        } else {
            match a.species {
                Species::Phidippus => (5.5, 150.0_f64, 3.4),
                Species::Trochosa => (4.8, 112.0_f64, 2.6),
                _ => (1.4, 91.0_f64, 0.75),
            }
        };
        let visible = distance <= range * l * (1.0 - b.bio.contrast_reduction)
            && bearing <= half_angle.to_radians()
            && self.arena.clear(a.center(), b.center(), 0.0);
        let airborne = matches!(b.hunt.phase(), HuntPhase::Flight) || b.hunt.social_airborne();
        let speed = b.hunt.motor().actual().velocity.len() * b.mm_per_u;
        let near = distance <= a.body_radius_mm() + b.body_radius_mm() + 0.24 * l;
        let (channel, cell, size_ratio, facing) = if visible {
            let detailed = distance <= detail * l && bearing <= 0.8;
            let facing = Vec2::from_angle(b.hunt.frame().body.yaw).dot(-delta.normalized_or_zero());
            (
                Channel::Visual,
                if detailed { 0.035 * l } else { 0.16 * l },
                detailed.then_some((b.body_mm() / l * 20.0).round() / 20.0),
                detailed.then_some(facing > 0.20),
            )
        } else if a.species == Species::Trochosa
            && !airborne
            && speed > 0.3
            && distance < 3.6 * l
            && self.arena.clear(a.center(), b.center(), 0.0)
        {
            (Channel::Vibration, 0.40 * l, None, None)
        } else if near {
            (Channel::Contact, 0.18 * l, None, None)
        } else {
            return None;
        };
        let position = Vec2::new(
            (b.center().x / cell).round() * cell,
            (b.center().y / cell).round() * cell,
        );
        Some(Cue {
            position,
            channel,
            size_ratio,
            facing,
            airborne: visible && airborne,
            seen: self.tick,
        })
    }

    fn escape_route_clear(&self, index: usize, peer: usize, goal: Vec2) -> bool {
        let a = &self.animals[index];
        let b = &self.animals[peer];
        let from = a.center();
        let margin = a.hunt.motor().rig().r_max * a.mm_per_u;
        if !self.arena.clear(from, goal, margin) {
            return false;
        }
        let gap = a.body_radius_mm() + b.body_radius_mm();
        let (p, q) = b.hunt.shared_corridor();
        let (p, q) = (p * b.mm_per_u, q * b.mm_per_u);
        let dist = |v| spider_core::geometry::point_segment_distance(v, p, q);
        let swept = spider_core::biomechanics::segment_distance(
            Vec3::from_xy(from, 0.0),
            Vec3::from_xy(goal, 0.0),
            Vec3::from_xy(p, 0.0),
            Vec3::from_xy(q, 0.0),
        );
        dist(goal) > dist(from) + 0.1
            && swept >= gap.min(dist(from)) - 1e-7
            && self.animals.iter().enumerate().all(|(id, other)| {
                if id == index || id == peer || other.carcass_consumed {
                    return true;
                }
                let (p, q) = other.hunt.shared_corridor();
                let (p, q) = (p * other.mm_per_u, q * other.mm_per_u);
                let min = spider_core::geometry::point_segment_distance(from, p, q);
                let swept = spider_core::biomechanics::segment_distance(
                    Vec3::from_xy(from, 0.0),
                    Vec3::from_xy(goal, 0.0),
                    Vec3::from_xy(p, 0.0),
                    Vec3::from_xy(q, 0.0),
                );
                swept >= (a.body_radius_mm() + other.body_radius_mm()).min(min) - 1e-7
            })
    }

    fn escape_goal(&self, index: usize, peer: usize, cue: Cue) -> Option<Vec2> {
        let a = &self.animals[index];
        let from = a.center();
        let away = (from - cue.position).normalized_or_zero();
        let away = if away.len() > 0.0 {
            away
        } else {
            Vec2::from_angle(a.hunt.frame().body.yaw + std::f64::consts::PI)
        };
        let mut best: Option<(Vec2, f64)> = None;
        for length in [2.0, 1.25, 0.65, 0.30] {
            for degrees in [0.0_f64, 40.0, -40.0, 75.0, -75.0, 100.0, -100.0] {
                let goal = from + away.rotate(degrees.to_radians()) * (length * a.body_mm());
                if goal.dist(cue.position) > from.dist(cue.position) + 0.1
                    && self.escape_route_clear(index, peer, goal)
                {
                    let score =
                        length - 0.004 * degrees.abs() - 1.15 * a.cognition.risk(goal, self.tick);
                    if best.is_none_or(|(_, old)| score > old) {
                        best = Some((goal, score));
                    }
                }
            }
        }
        best.map(|(goal, _)| goal)
    }

    fn refresh_peers(&mut self) {
        let count = self.animals.len();
        let visual = self.tick == 1 || self.tick.is_multiple_of(VISUAL_TICKS);
        let vibration = self.tick == 1 || self.tick.is_multiple_of(VIBRATION_TICKS);
        for index in 0..count {
            if self.animals[index].vitality.death.is_some() {
                continue;
            }
            for peer in 0..count {
                if peer == index {
                    continue;
                }
                let a = &self.animals[index];
                let b = &self.animals[peer];
                let close = a.center().dist(b.center())
                    < a.body_radius_mm() + b.body_radius_mm() + 0.24 * a.body_mm();
                let old = a.peer_cues[peer];
                let cue = if b.carcass_consumed {
                    None
                } else if visual || vibration || close {
                    let sampled = self.peer_cue(index, peer).filter(|c| match c.channel {
                        Channel::Visual => visual,
                        Channel::Vibration => vibration,
                        Channel::Contact => close,
                    });
                    sampled
                        .or_else(|| old.filter(|c| self.tick.saturating_sub(c.seen) <= 240))
                        .or_else(|| {
                            close.then(|| {
                                let cell = 0.18 * a.body_mm();
                                let p = b.center();
                                Cue {
                                    position: Vec2::new(
                                        (p.x / cell).round() * cell,
                                        (p.y / cell).round() * cell,
                                    ),
                                    channel: Channel::Contact,
                                    size_ratio: None,
                                    facing: None,
                                    airborne: false,
                                    seen: self.tick,
                                }
                            })
                        })
                } else {
                    old.filter(|c| self.tick.saturating_sub(c.seen) <= 240)
                };
                self.animals[index].peer_cues[peer] = cue;
            }
        }
    }

    fn select_peer(&self, index: usize) -> Option<usize> {
        let a = &self.animals[index];
        a.peer_cues
            .iter()
            .enumerate()
            .filter_map(|(peer, cue)| {
                let c = (*cue)?;
                let b = &self.animals[peer];
                if peer == index || b.carcass_consumed || a.bio.partner == Some(peer) {
                    return None;
                }
                let gap = (a.center().dist(c.position) - a.body_radius_mm() - b.body_radius_mm())
                    .max(0.0)
                    / a.body_mm();
                let score = 3.0 / (0.3 + gap)
                    + if c.airborne { 2.0 } else { 0.0 }
                    + if a.social.peer == Some(peer) && a.social.mode != Mode::None {
                        0.4
                    } else {
                        0.0
                    };
                Some((peer, score))
            })
            .max_by(|(a, x), (b, y)| x.total_cmp(y).then_with(|| b.cmp(a)))
            .map(|(peer, _)| peer)
    }

    /// Update both intentions from the pre-action poses. No actor observes the
    /// other actor's newly selected intention until the next world tick.
    fn social_plan(&mut self) -> Result<(), String> {
        self.refresh_peers();
        self.courtship_plan();
        let count = self.animals.len();
        let mut planned = Vec::with_capacity(count);
        for index in 0..count {
            let a = &self.animals[index];
            let mut state = a.social;
            if a.vitality.death.is_some() {
                state.mode = Mode::None;
                state.peer = None;
                state.cue = None;
                planned.push(state);
                continue;
            }
            if a.hunt.social_airborne() {
                planned.push(state);
                continue;
            }
            if state.mode == Mode::Feed
                && state.peer.is_some_and(|p| {
                    self.animals[p].vitality.death == Some(crate::procedural_life::Death::Predation)
                        && !self.animals[p].carcass_consumed
                })
                && self.tick - state.since < 2880
            {
                planned.push(state);
                continue;
            }
            if !a.hunt.social_available() {
                planned.push(state);
                continue;
            }
            let reflex = self.animals.iter().enumerate().any(|(p, b)| {
                p != index
                    && !b.carcass_consumed
                    && a.center().dist(b.center()) < a.body_radius_mm() + b.body_radius_mm() + 1.5
            });
            if self.tick != 1 && !self.tick.is_multiple_of(DECISION_TICKS) && !reflex {
                planned.push(state);
                continue;
            }
            let Some(peer) = self.select_peer(index) else {
                state.mode = Mode::None;
                state.peer = None;
                state.cue = None;
                state.goal = None;
                planned.push(state);
                continue;
            };
            let b = &self.animals[peer];
            if state.peer != Some(peer) {
                state.mode = Mode::None;
                state.goal = None;
                state.jumped = false;
                state.since = self.tick;
                state.until = 0;
                state.touch = None;
                state.next_bite = 0;
                state.feed = 0.0;
            }
            state.peer = Some(peer);
            let cue = a.peer_cues[peer];
            let mut mode = Mode::None;
            let mut goal = None;
            if let Some(cue) = cue.filter(|_| !b.carcass_consumed) {
                let n = a.hunt.needs();
                let gap_bl =
                    ((a.center().dist(cue.position) - a.body_radius_mm() - b.body_radius_mm())
                        / a.body_mm())
                    .max(0.0);
                let escape = if gap_bl < 2.2 || cue.airborne || state.mode != Mode::None {
                    self.escape_goal(index, peer, cue)
                } else {
                    None
                };
                // A frontal display is only a threat when actually perceived.
                let threatened = cue.channel == Channel::Visual
                    && cue.facing == Some(true)
                    && matches!(b.social.mode, Mode::Threat | Mode::Strike);
                mode = social::decide(Assessment {
                    species: a.species,
                    hunger: (n.hunger + a.cognition.hunger_bias()
                        - a.cognition.peer_caution(peer) * 0.35)
                        .clamp(0.0, 1.0),
                    energy: n.energy,
                    fatigue: n.fatigue,
                    fear: n.fear,
                    cue,
                    gap_bl,
                    threatened,
                    escape_available: escape.is_some(),
                });
                if a.taxon() == Taxon::Misumena
                    && matches!(mode, Mode::Ambush | Mode::Stalk)
                    && gap_bl > 0.35
                {
                    mode = Mode::None;
                }
                if b.vitality.death.is_some() {
                    mode = if gap_bl < 0.72 {
                        if escape.is_some() {
                            Mode::Evade
                        } else {
                            Mode::Threat
                        }
                    } else {
                        Mode::None
                    };
                }
                if matches!(state.mode, Mode::Evade | Mode::Threat)
                    && self.tick < state.until
                    && gap_bl < 1.5
                {
                    mode = if escape.is_some() {
                        Mode::Evade
                    } else {
                        Mode::Threat
                    };
                }
                // The collision guard uses true geometry only for safety. It
                // must not select an unseen prey, but does trigger a retreat.
                if (cue.channel == Channel::Contact && gap_bl < 0.35)
                    || (mode == Mode::None
                        && a.center().dist(b.center())
                            < a.body_radius_mm() + b.body_radius_mm() + 1.0)
                {
                    mode = if escape.is_some() {
                        Mode::Evade
                    } else {
                        Mode::Threat
                    };
                }
                if mode == Mode::Evade {
                    goal = state
                        .goal
                        .filter(|g| {
                            state.mode == Mode::Evade
                                && a.center().dist(*g) > 1.0
                                && g.dist(cue.position) > a.center().dist(cue.position) + 0.1
                                && self.escape_route_clear(index, peer, *g)
                        })
                        .or(escape);
                }
                if matches!(mode, Mode::Stalk | Mode::Ambush) && gap_bl < 0.16 {
                    mode = Mode::Strike;
                }
                // Keep a strike briefly while sensory evidence is still valid;
                // frontal reactions and flight can still abort it immediately.
                if state.mode == Mode::Strike
                    && matches!(mode, Mode::Stalk | Mode::Ambush)
                    && gap_bl < 0.4
                {
                    mode = Mode::Strike;
                }
                if state.mode == Mode::Strike
                    && self.tick - state.since > 480
                    && self.tick > state.next_bite + 240
                {
                    mode = if escape.is_some() {
                        Mode::Evade
                    } else {
                        Mode::Threat
                    };
                    goal = escape;
                }
            }
            if mode != state.mode {
                if !matches!(state.mode, Mode::Stalk | Mode::Ambush | Mode::Strike)
                    || !matches!(mode, Mode::Stalk | Mode::Ambush | Mode::Strike)
                {
                    state.jumped = false;
                }
                state.since = self.tick;
                let probability = if mode == Mode::Threat {
                    a.cognition.learning.defend.probability()
                } else {
                    a.cognition.learning.evade.probability()
                };
                let hold = (180.0
                    + if mode == Mode::Threat {
                        120.0 * (probability - 0.5)
                    } else {
                        120.0 * (0.5 - probability)
                    })
                .clamp(120.0, 240.0) as u64;
                state.until = self.tick + hold;
            }
            state.mode = mode;
            state.goal = goal;
            state.cue = cue;
            if mode == Mode::None {
                state.peer = None;
                state.touch = None;
            }
            planned.push(state);
        }
        for (index, next) in planned.into_iter().enumerate() {
            let previous = self.animals[index].social;
            let old = previous.mode;
            let changed = next.mode != old || next.peer != previous.peer;
            let offensive =
                |mode| matches!(mode, Mode::Stalk | Mode::Ambush | Mode::Strike | Mode::Feed);
            let same_trial = next.peer == previous.peer
                && (next.mode == old || offensive(next.mode) && offensive(old));
            if !same_trial {
                let health = self.animals[index].vitality.health;
                let center = self.animals[index].center();
                if let Some(peer) = previous.peer {
                    let separation = center.dist(self.animals[peer].center());
                    self.animals[index]
                        .cognition
                        .finish_social(peer, health, separation, false);
                }
                if let Some(peer) = next.peer.filter(|_| next.mode != Mode::None) {
                    let separation = center.dist(self.animals[peer].center());
                    let memory = &mut self.animals[index].cognition;
                    memory.begin_social(peer, next.mode, health, separation);
                    if matches!(next.mode, Mode::Evade | Mode::Threat) {
                        memory.danger(center, self.tick, 0.48);
                        if let Some(c) = next.cue {
                            memory.danger(c.position, self.tick, 0.55);
                        }
                    }
                }
            }
            if changed {
                if next.mode != Mode::None && (old == Mode::None || next.peer != previous.peer) {
                    self.totals.encounters += 1;
                }
                if next.mode == Mode::Evade {
                    self.totals.evades += 1;
                }
                if next.mode == Mode::Threat {
                    self.totals.displays += 1;
                }
                if matches!(next.mode, Mode::Stalk | Mode::Ambush | Mode::Strike)
                    && !matches!(old, Mode::Stalk | Mode::Ambush | Mode::Strike)
                {
                    self.totals.peer_attacks += 1;
                }
                if next.mode != Mode::None && old == Mode::None {
                    self.release(index);
                    self.animals[index].hunt.social_begin(
                        if matches!(next.mode, Mode::Evade | Mode::Threat) {
                            0.28
                        } else {
                            0.0
                        },
                    )?;
                }
            }
            self.animals[index].social = next;
        }
        Ok(())
    }

    /// A geometric contact point on the other animal's body, not its center.
    /// The ellipsoid radial projection is a reduced surface approximation.
    fn contact_surface(&self, index: usize, peer: usize) -> Vec3 {
        let a = &self.animals[index];
        let b = &self.animals[peer];
        let body = b.hunt.frame().body;
        let rig = b.hunt.motor().rig();
        let from = a.center();
        let s = b.mm_per_u;
        [rig.prosoma, rig.abdomen]
            .into_iter()
            .map(|e| {
                let center = body.transform(e.center) * s;
                let d = (from - center.xy()).normalized_or_zero().rotate(-body.yaw);
                let d = if d.len() > 1e-9 {
                    d
                } else {
                    Vec2::new(1.0, 0.0)
                };
                let radius = ((d.x / (e.radii.x * s)).powi(2) + (d.y / (e.radii.y * s)).powi(2))
                    .sqrt()
                    .recip();
                let p = center.xy() + d.rotate(body.yaw) * radius;
                Vec3::from_xy(p, center.z)
            })
            .min_by(|p, q| p.xy().dist(from).total_cmp(&q.xy().dist(from)))
            .unwrap_or(Vec3::from_xy(b.center(), 0.0))
    }

    fn social_motion(&mut self, index: usize) -> Result<(), String> {
        let Some(peer) = self.animals[index].social.peer else {
            return Err("active social motion without peer".into());
        };
        let a = &self.animals[index];
        let b = &self.animals[peer];
        let s = a.mm_per_u;
        let body = a.hunt.frame().body;
        let mode = a.social.mode;
        let cue = if mode == Mode::Feed {
            b.center()
        } else {
            a.social.cue.map_or(b.center(), |c| c.position)
        };
        let from = a.center();
        let toward = (cue - from).normalized_or_zero();
        let profile = a.hunt.motor().profile();
        let gap = a.body_radius_mm() + b.body_radius_mm();
        let distance = from.dist(cue);
        let health = a.vitality.health;
        let max_speed = profile.max_speed * (0.45 + 0.55 * health);
        let mut velocity = Vec2::ZERO;
        let mut facing = toward;
        let mut jump = None;
        let mut contact = None;
        let mut burst = false;
        let since = self.tick - a.social.since;
        match mode {
            Mode::Evade => {
                if let Some(goal) = a.social.goal {
                    let dir = (goal - from).normalized_or_zero();
                    if a.species == Species::Trochosa && a.taxon() != Taxon::Misumena {
                        facing = dir;
                        burst = true;
                    }
                    let facing_error = Vec2::from_angle(body.yaw).dot(facing);
                    velocity = dir
                        * max_speed
                        * if a.species == Species::Trochosa {
                            if facing_error > 0.55 {
                                0.95
                            } else {
                                0.25
                            }
                        } else {
                            0.72
                        };
                    if a.species == Species::Phidippus
                        && !a.social.jumped
                        && since < 60
                        && distance < gap + 0.5 * a.body_mm()
                        && a.hunt.needs().energy > 0.35
                    {
                        let offset = dir * (goal.dist(from).min(a.body_mm()) / s);
                        if offset.len() >= 0.35 * a.hunt.motor().rig().body_length_u {
                            jump = Some(offset);
                            velocity = Vec2::ZERO;
                        }
                    }
                }
            }
            Mode::Stalk | Mode::Ambush | Mode::Strike | Mode::Feed => {
                if mode == Mode::Feed {
                    facing = (b.center() - from).normalized_or_zero();
                }
                let remaining = (distance - gap - 0.25).max(0.0);
                let forward = Vec2::from_angle(body.yaw).dot(facing);
                let speed = if a.taxon() == Taxon::Misumena {
                    0.0
                } else if a.species == Species::Phidippus {
                    if mode == Mode::Stalk && since % 84 >= 64 {
                        0.0
                    } else {
                        0.22
                    }
                } else {
                    burst = true;
                    0.90
                };
                if forward > 0.80 {
                    velocity = facing * max_speed * speed * (remaining / 3.0).min(1.0);
                }
                if a.species == Species::Phidippus
                    && mode == Mode::Stalk
                    && !a.social.jumped
                    && (48..132).contains(&since)
                    && forward > 0.95
                    && remaining > 0.45 * a.body_mm()
                {
                    jump = Some(facing * (remaining.min(1.8 * a.body_mm()) / s));
                    velocity = Vec2::ZERO;
                }
                if matches!(mode, Mode::Strike | Mode::Feed)
                    && from.dist(b.center()) < gap + 1.8
                    && forward > 0.87
                {
                    // The true surface is used ONLY for a close physical
                    // contact request, not target discovery or long-range aim.
                    contact = Some(self.contact_surface(index, peer) * s.recip());
                    velocity = Vec2::ZERO;
                }
            }
            Mode::Threat | Mode::None => {}
        }
        if self.tick < a.social.gripped_until && mode == Mode::Evade {
            velocity = velocity * 0.48;
            jump = None;
        }
        let error = Vec2::from_angle(body.yaw)
            .cross(facing)
            .atan2(Vec2::from_angle(body.yaw).dot(facing));
        let yaw_rate = if error.abs() < 0.04 {
            0.0
        } else {
            (error * 5.0).clamp(-profile.max_yaw, profile.max_yaw)
        };
        let command = GroundCommand { velocity, yaw_rate };
        let before = from;
        let (touched, launched) = self.animals[index].hunt.social_tick(
            command,
            mode == Mode::Threat,
            contact,
            jump,
            burst,
        )?;
        let a = &mut self.animals[index];
        a.distance_mm += before.dist(a.center());
        if launched {
            a.social.jumped = true;
            self.totals.peer_jumps += 1;
        }
        // The physical result is applied after BOTH motors have been advanced.
        // Record intent/contact now and revalidate against the new target pose.
        a.social.touch = if touched {
            contact.map(|p| p * s)
        } else {
            None
        };
        Ok(())
    }

    fn resolve_social(&mut self) -> Result<(), String> {
        for index in 0..self.animals.len() {
            let Some(peer) = self.animals[index].social.peer else {
                continue;
            };
            let a = &self.animals[index];
            let b = &self.animals[peer];
            if a.vitality.death.is_some() {
                continue;
            }
            let Some(touch) = a.social.touch else {
                continue;
            };
            if touch.dist(self.contact_surface(index, peer)) > 0.7 {
                continue;
            }
            let mode = a.social.mode;
            if mode == Mode::Strike
                && b.vitality.death.is_none()
                && !matches!(b.hunt.phase(), HuntPhase::Flight | HuntPhase::Impulse)
                && !b.hunt.social_airborne()
            {
                let frontal = Vec2::from_angle(b.hunt.frame().body.yaw)
                    .dot((a.center() - b.center()).normalized_or_zero())
                    > 0.35;
                if frontal && matches!(b.social.mode, Mode::Threat | Mode::Strike) {
                    continue;
                }
                // Reduced grasp/venom mechanics: contact is required on each
                // damage tick. Defensive turns and escape can interrupt it.
                if self.tick >= a.social.next_bite {
                    self.animals[index].social.next_bite = self.tick + 36;
                    self.totals.peer_bites += 1;
                    let victim = &mut self.animals[peer];
                    let at = victim.center();
                    victim.cognition.danger(at, self.tick, 0.85);
                    victim.cognition.bitten_by(index);
                    victim.social.gripped_until = self.tick + 48;
                    victim.vitality.health = (victim.vitality.health - 0.085).max(0.0);
                    if victim.vitality.health == 0.0 {
                        victim.vitality.death = Some(crate::procedural_life::Death::Predation);
                        victim.death_tick = Some(self.tick);
                        victim.social.mode = Mode::None;
                        self.totals.peer_kills += 1;
                        self.release(peer);
                        let separation = self.animals[index]
                            .center()
                            .dist(self.animals[peer].center());
                        let predator = &mut self.animals[index];
                        predator.cognition.finish_social(
                            peer,
                            predator.vitality.health,
                            separation,
                            true,
                        );
                        predator.social.mode = Mode::Feed;
                        predator.social.since = self.tick;
                        predator.social.feed = 0.0;
                    }
                }
            } else if mode == Mode::Feed
                && b.vitality.death == Some(crate::procedural_life::Death::Predation)
                && !b.carcass_consumed
            {
                let predator = &mut self.animals[index];
                let portion = DT / 4.0;
                let amount = portion.min(1.0 - predator.social.feed);
                predator.hunt.social_meal(amount)?;
                predator.social.feed += amount;
                if predator.social.feed >= 1.0 - 1e-9 {
                    predator.peer_meals += 1;
                    let at = predator.center();
                    predator.cognition.food(at, self.tick, 0.8);
                    predator.social.mode = Mode::None;
                    predator.social.peer = None;
                    self.animals[peer].carcass_consumed = true;
                    self.totals.peer_meals += 1;
                }
            }
        }
        Ok(())
    }

    fn animal_step(&mut self, index: usize) -> Result<(), String> {
        if self.animals[index].vitality.death.is_some() {
            return Ok(());
        }
        self.sample(index)?;
        let social = self.animals[index].social.mode != Mode::None
            || self.animals[index].hunt.social_airborne();
        if !social
            && self.animals[index].bio.partner.is_none()
            && (self.tick == 1 || self.tick.is_multiple_of(DECISION_TICKS))
        {
            self.acquire(index);
        }
        let scale = self.animals[index].mm_per_u;
        // Both animals share collision avoidance, including a planned leap corridor.
        let own_radius = self.animals[index].body_radius_mm();
        let peers = self
            .animals
            .iter()
            .enumerate()
            .filter(|(id, other)| *id != index && !other.carcass_consumed)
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
        self.animals[index].hunt.shared_peers(peers);
        if social {
            if let Some(peer) = self.animals[index].bio.partner {
                self.animals[index].bio.clear_courtship(self.tick);
                self.animals[peer].bio.clear_courtship(self.tick);
            }
        } else if self.animals[index].bio.partner.is_some() {
            return self.courtship_motion(index);
        }
        if self.tick == 1 || self.tick.is_multiple_of(DECISION_TICKS) {
            let a = &mut self.animals[index];
            let at = a.center();
            let n = a.hunt.needs();
            let scale = a.mm_per_u;
            a.cognition
                .visit(at, self.tick, a.social.mode == Mode::None && n.fear < 0.25);
            let scores = self
                .arena
                .interests()
                .iter()
                .map(|&p| {
                    let substrate = if a.taxon() == Taxon::Misumena {
                        flower_patches(self.config)
                            .iter()
                            .find(|patch| patch.contains(p))
                            .map_or(0.0, |patch| {
                                0.45 * (1.0 - (a.bio.pigment - patch.yellow).abs())
                            })
                    } else {
                        0.0
                    };
                    a.cognition.preference(p, self.tick, n.hunger)
                        - 0.45 * a.cognition.risk(at.lerp(p, 0.5), self.tick)
                        + substrate
                })
                .collect();
            let shelter = a
                .cognition
                .places(self.tick)
                .filter(|p| {
                    p.visits >= 2
                        && p.safety > 0.05
                        && p.risk < 0.25
                        && at.dist(p.position) < 2.5 * a.body_mm()
                        && at.dist(p.position) > 0.35 * a.body_mm()
                        && self.arena.clear(
                            p.position,
                            p.position,
                            a.hunt.motor().rig().r_max * scale,
                        )
                })
                .max_by(|a, b| (a.safety - a.risk).total_cmp(&(b.safety - b.risk)))
                .map(|p| p.position * scale.recip());
            a.hunt.shared_cognition(
                a.cognition.traits,
                scores,
                shelter,
                a.cognition.approach_bias(),
            );
        }
        if social {
            self.social_motion(index)?;
            let a = &mut self.animals[index];
            a.cognition.observe_routine(crate::cognition::Routine::None);
            a.vitality.advance(a.hunt.needs(), DT * SHARED_METABOLISM);
            if a.vitality.death.is_some() {
                a.death_tick = Some(self.tick);
                self.release(index);
            }
            return Ok(());
        }
        self.animals[index].social.touch = None;
        let slot = self.animals[index]
            .target
            .and_then(|id| self.insects.iter().position(|i| i.id == id));
        let source = slot.map(|s| self.insects[s].prey.rescaled(scale.recip()));
        let pulse = slot.and_then(|s| self.insects[s].pulse);
        let a = &mut self.animals[index];
        let before = a.center();
        a.hunt.shared_water(self.water_ready);
        a.hunt.shared_target(source, pulse);
        a.hunt
            .step()
            .map_err(|e| format!("{} tick {}: {e}", a.species.id(), self.tick))?;
        if a.hunt.events().contains(&Event::Attacked) {
            a.cognition.attacked_insect();
        }
        a.cognition.observe_routine(a.hunt.routine());
        a.distance_mm += before.dist(a.center());
        if let Some(ready) = a.hunt.shared_water_ready() {
            if ready > self.water_ready + 1e-8 {
                self.totals.drinks += 1;
                if let Some(point) = self.water {
                    a.cognition.water(point);
                }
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
            return Err("shared world numerical tick horizon reached".into());
        }
        self.tick += 1;
        let interval = (if self.config.expanded() { 8 } else { 12 })
            * TICKS_PER_SECOND
            * u64::from(self.config.prey_spacing);
        if self.config.prey && self.tick.is_multiple_of(interval) {
            self.spawn()?;
        }
        self.update_pigment()?;
        self.move_insects();
        self.social_plan()?;
        // Rotate arbitration priority each tick; independent of call batching.
        let count = self.animals.len();
        let first = (self.tick % count as u64) as usize;
        for offset in 0..count {
            self.animal_step((first + offset) % count)?;
        }
        self.resolve_social()?;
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
        if self.insects.len() > self.config.population_cap()
            || self.totals.spawned
                != self.insects.len() as u64 + self.totals.consumed + self.totals.carcasses
        {
            return Err("population conservation failed".into());
        }
        if self.totals.peer_meals > self.totals.peer_kills
            || self.totals.peer_kills
                != self
                    .animals
                    .iter()
                    .filter(|a| a.vitality.death == Some(crate::procedural_life::Death::Predation))
                    .count() as u64
            || self.totals.peer_meals != self.animals.iter().map(|a| a.peer_meals).sum::<u64>()
            || self
                .animals
                .iter()
                .any(|a| !(0.0..=1.0).contains(&a.vitality.health))
        {
            return Err("invalid social conservation".into());
        }
        for (index, a) in self.animals.iter().enumerate() {
            if !a.bio.valid(self.animals.len(), index, self.tick)
                || a.bio
                    .partner
                    .is_some_and(|p| self.animals[p].bio.partner != Some(index))
            {
                return Err("invalid biological state or partner".into());
            }
            if a.peer_cues.len() != self.animals.len()
                || a.social
                    .peer
                    .is_some_and(|p| p == index || p >= self.animals.len())
                || a.social.mode != Mode::None && a.social.peer.is_none()
            {
                return Err("invalid peer identity".into());
            }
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
                if !a.carcass_consumed
                    && !b.carcass_consumed
                    && a.center().dist(b.center()) + 1e-6 < a.body_radius_mm() + b.body_radius_mm()
                {
                    return Err("shared body clearance violated".into());
                }
            }
        }
        Ok(())
    }

    /// Fingerprint visible physical state, ecology, needs and learned outcomes.
    /// Reconstruction additionally replays hidden motor/sense/RNG state.
    fn legacy_fingerprint(&self) -> u64 {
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
            write!(
                &mut text,
                "|{:?}|{}|{}|{:?}|{:?}|{}",
                a.social,
                a.peer_meals,
                a.carcass_consumed,
                a.cognition,
                a.peer_cues,
                a.hunt.shared_digest()
            )
            .expect("write social state");
        }
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
    }

    fn static_signature(&self) -> u64 {
        use std::fmt::Write as _;
        let mut text = format!("{:?}|{:?}|{:?}", self.config, self.arena, self.water);
        for a in &self.animals {
            write!(
                &mut text,
                "|{:?}|{:?}",
                a.hunt.motor().rig(),
                a.hunt.motor().profile()
            )
            .expect("write to String");
        }
        hash_bytes(text.bytes())
    }

    fn snapshot_payload(&self) -> Result<String, String> {
        ron::to_string(&WorldSnapshot {
            tick: self.tick,
            water_ready: self.water_ready,
            animals: self.animals.iter().map(Animal::snapshot).collect(),
            insects: self.insects.clone(),
            rng: self.rng.clone(),
            next_id: self.next_id,
            totals: self.totals,
        })
        .map_err(|e| e.to_string())
    }

    /// Complete mutable-state fingerprint, including hidden controllers.
    pub fn fingerprint(&self) -> u64 {
        let payload = self.snapshot_payload().expect("serializable world state");
        snapshot_checksum(self.config, self.static_signature(), &payload)
    }

    /// An explicit external ecological event. No automatic success is granted.
    pub fn introduce_insect(
        &mut self,
        kind: Kind,
        position: Vec2,
        heading: f64,
    ) -> Result<u64, String> {
        let (radius, _) = profile(kind);
        if self.insects.len() >= self.config.population_cap() {
            return Err("insect population cap reached".into());
        }
        if !position.is_finite()
            || !heading.is_finite()
            || !self.arena.clear(position, position, radius)
            || self
                .animals
                .iter()
                .any(|a| !a.carcass_consumed && a.center().dist(position) < 1.3 * a.body_mm())
            || self
                .insects
                .iter()
                .any(|i| i.prey.position.xy().dist(position) < radius + i.prey.radius())
        {
            return Err("insect introduction position is occupied or outside habitat".into());
        }
        let id = self.next_id;
        let next_id = id.checked_add(1).ok_or("insect identity exhausted")?;
        let turn_at = self.tick + (self.rng.range(0.6, 3.2) / DT).ceil() as u64;
        self.insects.push(Insect {
            id,
            prey: Prey::sized(kind, position, Vec2::from_angle(heading), radius),
            owner: None,
            turn_at,
            pulse: None,
        });
        self.next_id = next_id;
        self.totals.spawned += 1;
        self.validate()?;
        Ok(id)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let payload = self.snapshot_payload()?;
        let static_signature = self.static_signature();
        let checksum = snapshot_checksum(self.config, static_signature, &payload);
        let data = ron::to_string(&SnapshotFile {
            version: CHECKPOINT_VERSION,
            config: self.config,
            static_signature,
            checksum,
            payload,
        })
        .map_err(|e| e.to_string())?;
        if data.len() as u64 > MAX_SAVE_BYTES {
            return Err("snapshot exceeds file size limit".into());
        }
        let mut name = path.as_os_str().to_owned();
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        name.push(format!(".{}.{nonce}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&name)
            .map_err(|e| e.to_string())?;
        let result = file
            .write_all(data.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| fs::rename(&name, path));
        if result.is_err() {
            let _ = fs::remove_file(&name);
        }
        result.map_err(|e| e.to_string())?;
        // Directory fsync makes the rename durable on Unix.
        #[cfg(unix)]
        {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            fs::File::open(parent)
                .and_then(|f| f.sync_all())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn load(root: &Path, path: &Path) -> Result<Self, String> {
        use std::io::Read;
        let mut input = String::new();
        fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(MAX_SAVE_BYTES + 1)
            .read_to_string(&mut input)
            .map_err(|e| e.to_string())?;
        if input.len() as u64 > MAX_SAVE_BYTES {
            return Err("snapshot exceeds file size limit".into());
        }
        // Compatibility with I4's replay checkpoint. Only this legacy path
        // replays history. The next save writes a direct v4 snapshot.
        let save: SnapshotFile = match ron::from_str(&input) {
            Ok(save) => save,
            Err(direct_error) => {
                let old: LegacySave = ron::from_str(&input)
                    .map_err(|_| format!("invalid snapshot: {direct_error}"))?;
                if old.version != 3 || old.tick > LEGACY_MAX_TICKS {
                    return Err("unsupported legacy checkpoint".into());
                }
                let mut world = Self::new(root, old.config)?;
                world.advance_ticks(old.tick)?;
                if world.legacy_fingerprint() != old.fingerprint {
                    return Err("legacy checkpoint replay mismatch".into());
                }
                return Ok(world);
            }
        };
        if save.version != CHECKPOINT_VERSION
            || snapshot_checksum(save.config, save.static_signature, &save.payload) != save.checksum
        {
            return Err("unsupported or corrupted snapshot".into());
        }
        let state: WorldSnapshot = ron::from_str(&save.payload).map_err(|e| e.to_string())?;
        if state.tick > MAX_TICKS
            || !state.water_ready.is_finite()
            || state.water_ready < 0.0
            || state.next_id == 0
            || state.insects.len() > save.config.population_cap()
        {
            return Err("invalid snapshot world state".into());
        }
        let mut world = Self::new(root, save.config)?;
        if world.static_signature() != save.static_signature
            || state.animals.len() != world.animals.len()
        {
            return Err("snapshot static rig or habitat mismatch".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        for insect in &state.insects {
            if insect.id == 0
                || insect.id >= state.next_id
                || !ids.insert(insect.id)
                || insect.owner.is_some_and(|id| id >= state.animals.len())
            {
                return Err("invalid saved insect identity or owner".into());
            }
        }
        world.tick = state.tick;
        world.water_ready = state.water_ready;
        world.insects = state.insects;
        world.rng = state.rng;
        world.next_id = state.next_id;
        world.totals = state.totals;
        for (animal, saved) in world.animals.iter_mut().zip(state.animals) {
            animal.restore_snapshot(saved)?;
        }
        world.validate()?;
        if world.fingerprint() != save.checksum {
            return Err("snapshot restoration fingerprint mismatch".into());
        }
        Ok(world)
    }
}

impl SharedLife {
    pub fn dimensions(&self) -> (f64, f64) {
        self.config.dimensions()
    }
    pub fn patches(&self) -> Vec<crate::biology::Patch> {
        if !self.config.expanded() {
            return Vec::new();
        }
        flower_patches(self.config).to_vec()
    }
    fn update_pigment(&mut self) -> Result<(), String> {
        if !self.config.expanded() {
            return Ok(());
        }
        let patches = flower_patches(self.config);
        for a in &mut self.animals {
            if a.taxon() != Taxon::Misumena || a.vitality.death.is_some() {
                continue;
            }
            let background = patches
                .iter()
                .find(|p| p.contains(a.center()))
                .map(|p| p.yellow);
            let old = a.bio.pigment;
            if let Some(target) = background {
                a.bio.pigment = crate::biology::pigment_step(old, target, DT);
            }
            let motion =
                a.hunt.motor().actual().velocity.len() / a.hunt.motor().rig().body_length_u;
            a.bio.contrast_reduction =
                1.0 - crate::biology::visibility(a.bio.pigment, background, motion);
            a.hunt.pigment_cost((a.bio.pigment - old).abs())?;
        }
        Ok(())
    }
    fn courtship_plan(&mut self) {
        if self.config.maratus == 0 || self.config.maratus_females == 0 {
            return;
        }
        if self.tick != 1 && !self.tick.is_multiple_of(DECISION_TICKS) {
            return;
        }
        let count = self.animals.len();
        // Existing pairs survive only while both animals have the motivation
        // and neither has a threatening third-party cue/active hunt.
        let eligible = |a: &Animal| {
            let n = a.hunt.needs();
            a.vitality.death.is_none()
                && a.social.mode == Mode::None
                && a.target.is_none()
                && a.hunt.social_available()
                && !a.hunt.social_airborne()
                && n.hunger < 0.79
                && n.hydration > 0.42
                && n.energy > 0.40
                && n.fear < 0.38
        };
        for i in 0..count {
            let Some(j) = self.animals[i].bio.partner else {
                continue;
            };
            let a = &self.animals[i];
            let b = &self.animals[j];
            let close = a.center().dist(b.center()) < 5.0 * a.body_mm().max(b.body_mm());
            let other_threat = a.peer_cues.iter().enumerate().any(|(k, c)| {
                k != j
                    && k != i
                    && c.is_some_and(|c| {
                        c.position.dist(a.center())
                            < 2.0 * a.body_mm() + self.animals[k].body_radius_mm()
                    })
            });
            if !eligible(a)
                || !eligible(b)
                || !close
                || other_threat
                || self.tick - a.bio.since > 240 * 45
            {
                self.animals[i].bio.clear_courtship(self.tick);
                self.animals[j].bio.clear_courtship(self.tick);
            }
        }
        for i in 0..count {
            let a = &self.animals[i];
            if a.taxon() != Taxon::MaratusMale
                || a.bio.partner.is_some()
                || self.tick < a.bio.cooldown
                || !eligible(a)
            {
                continue;
            }
            let candidate = (0..count)
                .filter(|&j| {
                    let b = &self.animals[j];
                    b.taxon() == Taxon::MaratusFemale
                        && b.bio.partner.is_none()
                        && self.tick >= b.bio.cooldown
                        && eligible(b)
                        && a.peer_cues[j].is_some_and(|c| {
                            c.channel == Channel::Visual
                                && self.tick.saturating_sub(c.seen) <= VISUAL_TICKS * 2
                                && c.size_ratio.is_some()
                        })
                        && b.peer_cues[i].is_some_and(|c| {
                            c.channel == Channel::Visual
                                && self.tick.saturating_sub(c.seen) <= VISUAL_TICKS * 2
                        })
                        && b.hunt.needs().hunger < 0.72
                        && a.center().dist(b.center()) < 3.6 * a.body_mm()
                })
                .min_by(|&j, &k| {
                    a.center()
                        .dist(self.animals[j].center())
                        .total_cmp(&a.center().dist(self.animals[k].center()))
                });
            if let Some(j) = candidate {
                self.animals[i].bio.partner = Some(j);
                self.animals[j].bio.partner = Some(i);
                self.animals[i].bio.since = self.tick;
                self.animals[j].bio.since = self.tick;
            }
        }
    }
    fn courtship_motion(&mut self, index: usize) -> Result<(), String> {
        let peer = self.animals[index]
            .bio
            .partner
            .ok_or("missing courtship partner")?;
        let a = &self.animals[index];
        let b = &self.animals[peer];
        let before = a.center();
        let male = a.taxon() == Taxon::MaratusMale;
        let visual = a.peer_cues[peer]
            .filter(|c| c.channel == Channel::Visual && self.tick.saturating_sub(c.seen) < 60);
        let heard = !male
            && b.bio.signal > 0.15
            && before.dist(b.center()) < 3.0 * a.body_mm()
            && self.arena.clear(before, b.center(), 0.0);
        let point = visual.map(|c| c.position).or_else(|| {
            heard.then(|| {
                let cell = 0.30 * a.body_mm();
                let p = b.center();
                Vec2::new((p.x / cell).round() * cell, (p.y / cell).round() * cell)
            })
        });
        let delta = point.map_or(Vec2::ZERO, |p| p - before);
        let distance = delta.len();
        let dir = delta.normalized_or_zero();
        let heading = Vec2::from_angle(a.hunt.frame().body.yaw);
        let error = heading.cross(dir).atan2(heading.dot(dir));
        let profile = a.hunt.motor().profile();
        let age = (self.tick - a.bio.since) as f64 * DT;
        let gap = a.body_radius_mm() + b.body_radius_mm();
        let facing = point.is_some() && error.abs() < 0.30;
        let in_range = distance > gap + 0.45 && distance < gap + 1.8 * a.body_mm();
        // A full bout: lateral step, motor settling, sustained waves, descent,
        // and an actual planted pause. Never overlap the display with a turn.
        let phase = age.rem_euclid(7.2);
        let step_window = phase < 0.48;
        let display_window = (1.55..6.20).contains(&phase);
        let velocity = if male && facing && distance > gap + 1.4 * a.body_mm() {
            dir * profile.max_speed * 0.17
        } else if male && facing && in_range && step_window {
            let side = if ((age / 7.2).floor() as u64).is_multiple_of(2) {
                1.0
            } else {
                -1.0
            };
            dir.rotate(side * std::f64::consts::FRAC_PI_2) * profile.max_speed * 0.18
        } else {
            Vec2::ZERO
        };
        let ease = |x: f64| {
            let t = x.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let wave = if male && facing && in_range && display_window && velocity.len() < 1e-7 {
            ease((phase - 1.55) / 0.48) * ease((6.20 - phase) / 0.48)
        } else {
            0.0
        };
        // Critical deadband: quantized visual bearings cannot keep the gait
        // turning forever. During a display the wider orientation tolerance
        // deliberately freezes yaw, rather than reducing its rate asymptotically.
        let deadband = if display_window && in_range {
            0.30
        } else {
            0.10
        };
        let yaw_rate = if point.is_some() && error.abs() >= deadband {
            (error * 3.0).clamp(-profile.max_yaw, profile.max_yaw)
        } else {
            0.0
        };
        let command = GroundCommand { velocity, yaw_rate };
        let male_display = b.bio.display;
        let traits = a.cognition.traits;
        let n = a.hunt.needs();
        let receptive = !male
            && visual.is_some()
            && facing
            && in_range
            && male_display > 0.1
            && heard
            && n.hunger < 0.67
            && n.fear < 0.24
            && n.energy > 0.50
            && (traits.boldness + n.curiosity) > 0.65;
        let safe_acceptance = !male
            && visual.is_some()
            && facing
            && in_range
            && n.hunger < 0.67
            && n.fear < 0.24
            && n.energy > 0.50
            && phase >= 6.20
            && b.bio.display <= 1e-8
            && b.hunt.frame().legs.iter().all(|leg| leg.stance);
        let a = &mut self.animals[index];
        let achieved = a.hunt.courtship_tick(command, wave, age)?;
        a.distance_mm += before.dist(a.center());
        a.bio.display = achieved;
        // Pulsatile substrate signal correlated with the checked leg display.
        a.bio.signal = if male && achieved > 0.0 {
            achieved * (0.45 + 0.55 * (std::f64::consts::TAU * 4.8 * age).sin().powi(2))
        } else {
            0.0
        };
        a.bio.receptive = receptive;
        if receptive {
            a.bio.accepted_ticks = (a.bio.accepted_ticks + 1).min(240 * 6);
        } else if self.tick.is_multiple_of(4) {
            a.bio.accepted_ticks = a.bio.accepted_ticks.saturating_sub(1);
        }
        a.vitality.advance(a.hunt.needs(), DT * SHARED_METABOLISM);
        if a.vitality.death.is_some() {
            a.death_tick = Some(self.tick);
            a.bio.clear_courtship(self.tick);
            self.animals[peer].bio.clear_courtship(self.tick);
            return Ok(());
        }
        // Record acceptance only after the male has returned to support. An
        // acceptance remains a behavioral result, not copulation or birth.
        if safe_acceptance && a.bio.accepted_ticks >= 240 * 3 {
            a.bio.pairings += 1;
            a.bio.clear_courtship(self.tick);
            self.animals[peer].bio.pairings += 1;
            self.animals[peer].bio.clear_courtship(self.tick);
        }
        Ok(())
    }
}

#[cfg(test)]
mod social_contact_tests {
    use super::*;

    // An immobile rear-facing target is ONLY a mechanical test fixture. No
    // production encounter suppresses a living animal's perception or motor.
    #[test]
    fn real_anterior_contact_can_damage_and_feed_but_no_contact_cannot() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut w = SharedLife::new(
            &root,
            Config {
                encounter: Encounter::Jump,
                prey: false,
                water: false,
                ..Config::default()
            },
        )
        .unwrap();
        let gap = w.animals[0].body_radius_mm() + w.animals[1].body_radius_mm();
        let desired = w.animals[1].center() - Vec2::new(gap + 0.08, 0.0);
        let shift = (desired - w.animals[0].center()) * w.animals[0].mm_per_u.recip();
        w.animals[0].hunt.social_test_shift(shift);
        w.animals[0].social.mode = Mode::Strike;
        w.animals[0].social.peer = Some(1);
        w.resolve_social().unwrap();
        assert_eq!(w.animals[1].vitality.health, 1.0);
        assert_eq!(w.totals.peer_bites, 0);
        let mut contacts = 0;
        for _ in 0..240 * 9 {
            w.tick += 1;
            let point = w.contact_surface(0, 1);
            let scale = w.animals[0].mm_per_u;
            let (touch, _) = w.animals[0]
                .hunt
                .social_tick(
                    GroundCommand::default(),
                    false,
                    Some(point * scale.recip()),
                    None,
                    false,
                )
                .unwrap();
            w.animals[0].social.touch = touch.then_some(point);
            contacts += u64::from(touch);
            w.resolve_social().unwrap();
            w.validate().unwrap();
            if w.totals.peer_meals > 0 {
                break;
            }
        }
        assert!(
            contacts > 0,
            "no geometrically feasible contact at rear surface"
        );
        assert_eq!(w.totals.peer_kills, 1, "contact did not produce predation");
        assert_eq!(
            w.totals.peer_meals, 1,
            "carcass not consumed by actual contact"
        );
        assert_eq!(
            w.totals.consumed, 0,
            "peer meals must not modify insect accounting"
        );
    }
}
