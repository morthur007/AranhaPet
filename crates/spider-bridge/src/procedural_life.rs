//! Continuous procedural habitat with independent individuals and a shared ecology clock.
use crate::{planar_web::PlanarWebSession, procedural_habitat::WaterMemory};
use crate::{procedural_gait::Species, procedural_hunt::Hunt, procedural_web::WebSession};
use serde::{Deserialize, Serialize};
use spider_brain::{experience::Experience, physiology::Needs};
use spider_eco::ground::Kind;
use std::{fs, io::Write, path::Path};

const VERSION: u32 = 1;
const DAY_SECONDS: f64 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Death {
    Dehydration,
    Starvation,
    Exhaustion,
    Predation,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Vitality {
    pub health: f64,
    pub death: Option<Death>,
}

impl Vitality {
    pub(crate) fn advance(&mut self, needs: Needs, dt: f64) {
        if self.death.is_some() {
            return;
        }
        let dry = (1.0 - needs.hydration / 0.12).clamp(0.0, 1.0) * 0.090;
        let hungry = ((needs.hunger - 0.93) / 0.07).clamp(0.0, 1.0) * 0.048;
        let exhausted = (1.0 - needs.energy / 0.11).clamp(0.0, 1.0) * 0.044;
        let recovery = if needs.hunger < 0.72 && needs.hydration > 0.30 && needs.energy > 0.50 {
            0.012
        } else {
            0.0
        };
        self.health = (self.health + dt * (recovery - dry - hungry - exhausted)).clamp(0.0, 1.0);
        if self.health == 0.0 {
            self.death = Some(if dry >= hungry.max(exhausted) {
                Death::Dehydration
            } else if hungry >= exhausted {
                Death::Starvation
            } else {
                Death::Exhaustion
            });
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Habitat {
    pub seed: u64,
    pub prey: bool,
    pub prey_spacing: u8,
    pub water: bool,
    #[serde(default)]
    pub legacy_web: bool,
}

impl Default for Habitat {
    fn default() -> Self {
        Self {
            seed: 45,
            prey: true,
            prey_spacing: 1,
            water: true,
            legacy_web: false,
        }
    }
}

pub enum Controller {
    Hunt(Box<Hunt>),
    Web(Box<WebSession>),
    PlanarWeb(Box<PlanarWebSession>),
}

impl Controller {
    fn load(root: &Path, species: Species, habitat: Habitat) -> Result<Self, String> {
        Ok(match species {
            Species::Phidippus | Species::Trochosa => Self::Hunt(Box::new(
                Hunt::load(root, species, Kind::Ant)?.continuous(habitat.water),
            )),
            Species::Latrodectus if habitat.legacy_web => {
                Self::Web(Box::new(WebSession::load(root)?.continuous(habitat.water)))
            }
            Species::Latrodectus => Self::PlanarWeb(Box::new(
                PlanarWebSession::load(root, habitat.seed)?.continuous(habitat.water),
            )),
        })
    }

    pub fn needs(&self) -> Needs {
        match self {
            Self::Hunt(hunt) => hunt.needs(),
            Self::Web(web) => web.needs(),
            Self::PlanarWeb(web) => web.needs(),
        }
    }

    pub fn experience(&self) -> &Experience {
        match self {
            Self::Hunt(hunt) => hunt.brain().experience(),
            Self::Web(web) => web.brain().experience(),
            Self::PlanarWeb(web) => web.brain().experience(),
        }
    }

    fn dt(&self) -> f64 {
        match self {
            Self::Hunt(hunt) => hunt.motor().lab_tick_seconds(),
            Self::Web(web) => web.motor().lab_tick_seconds(),
            Self::PlanarWeb(web) => web.motor().lab_tick_seconds(),
        }
    }

    fn meals(&self) -> u64 {
        match self {
            Self::Hunt(hunt) => hunt.meals(),
            Self::Web(web) => u64::from(web.feeds()),
            Self::PlanarWeb(web) => u64::from(web.feeds()),
        }
    }

    fn admit(&mut self, lane: usize, kind: Kind) {
        match self {
            Self::Hunt(hunt) => hunt.admit_prey(kind, lane),
            Self::Web(web) => web.admit_visitor(lane),
            Self::PlanarWeb(web) => web.admit(kind),
        }
    }

    fn step(&mut self) -> Result<(), String> {
        match self {
            Self::Hunt(hunt) => hunt.step(),
            Self::Web(web) => web.step(),
            Self::PlanarWeb(web) => web.step(),
        }
    }

    fn interests(&self) -> Vec<(usize, [f64; 2])> {
        match self {
            Self::Hunt(hunt) => hunt.perception().interests().collect(),
            Self::Web(web) => web.perception().interests().collect(),
            Self::PlanarWeb(web) => web.perception().interests().collect(),
        }
    }

    fn water_memory(&self) -> Option<WaterMemory> {
        match self {
            Self::Hunt(hunt) => hunt.water_memory(),
            Self::Web(web) => web.water_memory(),
            Self::PlanarWeb(web) => web.water_memory(),
        }
    }

    fn restore(self, memory: &IndividualSave) -> Result<Self, String> {
        Ok(match self {
            Self::Hunt(hunt) => {
                let mut hunt = hunt
                    .with_initial_needs(memory.needs)?
                    .with_experience(memory.experience.clone());
                hunt.restore_water(memory.water)?;
                hunt.restore_interests(&memory.interests)?;
                Self::Hunt(Box::new(hunt))
            }
            Self::Web(web) => {
                let mut web = web
                    .with_initial_needs(memory.needs)?
                    .with_experience(memory.experience.clone());
                web.restore_water(memory.water)?;
                web.restore_interests(&memory.interests)?;
                Self::Web(Box::new(web))
            }
            Self::PlanarWeb(web) => {
                let mut web = web
                    .with_initial_needs(memory.needs)?
                    .with_experience(memory.experience.clone());
                web.restore_water(memory.water)?;
                web.restore_interests(&memory.interests)?;
                Self::PlanarWeb(Box::new(web))
            }
        })
    }
}

pub struct Individual {
    species: Species,
    controller: Controller,
    vitality: Vitality,
    previous_meals: u64,
    death_time: Option<f64>,
    simulated: f64,
    wave: u64,
}

impl Individual {
    pub fn species(&self) -> Species {
        self.species
    }
    pub fn controller(&self) -> &Controller {
        &self.controller
    }
    pub fn vitality(&self) -> Vitality {
        self.vitality
    }
    pub fn death_time(&self) -> Option<f64> {
        self.death_time
    }
    pub fn meals(&self) -> u64 {
        self.previous_meals + self.controller.meals()
    }
}

#[derive(Serialize, Deserialize)]
struct IndividualSave {
    species: Species,
    needs: Needs,
    experience: Experience,
    water: Option<WaterMemory>,
    interests: Vec<(usize, [f64; 2])>,
    vitality: Vitality,
    meals: u64,
    death_time: Option<f64>,
}

#[derive(Serialize, Deserialize)]
struct Save {
    version: u32,
    habitat: Habitat,
    elapsed: f64,
    individuals: Vec<IndividualSave>,
}

pub struct Life {
    habitat: Habitat,
    elapsed: f64,
    individuals: Vec<Individual>,
}

impl Life {
    pub fn new(root: &Path, habitat: Habitat) -> Result<Self, String> {
        if !(1..=6).contains(&habitat.prey_spacing) {
            return Err("prey spacing must be 1–6".into());
        }
        let individuals = Species::ALL
            .into_iter()
            .map(|species| {
                Ok(Individual {
                    species,
                    controller: Controller::load(root, species, habitat)?,
                    vitality: Vitality {
                        health: 1.0,
                        death: None,
                    },
                    previous_meals: 0,
                    death_time: None,
                    simulated: 0.0,
                    wave: 0,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            habitat,
            elapsed: 0.0,
            individuals,
        })
    }

    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }
    pub fn day_fraction(&self) -> f64 {
        (self.elapsed / DAY_SECONDS).fract()
    }
    pub fn individuals(&self) -> &[Individual] {
        &self.individuals
    }

    /// Each rig uses its native motor step. Call frequency does not alter ecology.
    pub fn advance(&mut self, seconds: f64) -> Result<(), String> {
        let end = self.elapsed + seconds;
        if !seconds.is_finite() || seconds < 0.0 || !end.is_finite() {
            return Err("invalid habitat clock".into());
        }
        for (region, animal) in self.individuals.iter_mut().enumerate() {
            let dt = animal.controller.dt();
            while animal.vitality.death.is_none() && animal.simulated + dt <= end + 1e-9 {
                animal.simulated += dt;
                let wave_time = wave_time(self.habitat, region, animal.wave);
                if self.habitat.prey && animal.simulated >= wave_time {
                    let variation = mix(self.habitat.seed ^ animal.wave ^ ((region as u64) << 32));
                    let kind = match animal.species {
                        Species::Phidippus => {
                            [Kind::Fly, Kind::Ant][(variation >> 12 & 1) as usize]
                        }
                        Species::Trochosa => {
                            [Kind::Cricket, Kind::Caterpillar][(variation >> 12 & 1) as usize]
                        }
                        Species::Latrodectus => {
                            Kind::ALL[(variation >> 12) as usize % Kind::ALL.len()]
                        }
                    };
                    animal.controller.admit((variation % 6) as usize, kind);
                    animal.wave += 1;
                }
                animal.controller.step()?;
                animal.vitality.advance(animal.controller.needs(), dt);
                if animal.vitality.death.is_some() {
                    animal.death_time = Some(animal.simulated);
                }
            }
        }
        self.elapsed = end;
        Ok(())
    }

    /// Writes an individual checkpoint through a same-directory atomic rename.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let snapshot = Save {
            version: VERSION,
            habitat: self.habitat,
            elapsed: self.elapsed,
            individuals: self
                .individuals
                .iter()
                .map(|animal| IndividualSave {
                    species: animal.species,
                    needs: animal.controller.needs(),
                    experience: animal.controller.experience().clone(),
                    water: animal.controller.water_memory(),
                    interests: animal.controller.interests(),
                    vitality: animal.vitality,
                    meals: animal.meals(),
                    death_time: animal.death_time,
                })
                .collect(),
        };
        let body = ron::to_string(&snapshot).map_err(|e| e.to_string())?;
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(format!(".{}.tmp", std::process::id()));
        let result = (|| -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            let write_result = file
                .write_all(body.as_bytes())
                .and_then(|()| file.sync_all())
                .and_then(|()| fs::rename(&temporary, path));
            if write_result.is_err() {
                let _ = fs::remove_file(&temporary);
            }
            write_result
        })();
        result.map_err(|e| e.to_string())
    }

    /// The clock and individuals survive. The local scenery and ongoing attempts start fresh.
    pub fn load(root: &Path, path: &Path) -> Result<Self, String> {
        let snapshot: Save = ron::from_str(&fs::read_to_string(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if snapshot.version != VERSION
            || !snapshot.elapsed.is_finite()
            || !(0.0..1e9).contains(&snapshot.elapsed)
            || !(1..=6).contains(&snapshot.habitat.prey_spacing)
            || snapshot.individuals.len() != Species::ALL.len()
        {
            return Err("invalid or unsupported habitat checkpoint".into());
        }
        let individuals = Species::ALL
            .into_iter()
            .zip(snapshot.individuals)
            .enumerate()
            .map(|(region, (species, saved))| {
                if species != saved.species
                    || !saved.experience.valid()
                    || !(0.0..=1.0).contains(&saved.vitality.health)
                    || (saved.vitality.health == 0.0) != saved.vitality.death.is_some()
                    || saved.vitality.death.is_some() != saved.death_time.is_some()
                    || saved
                        .death_time
                        .is_some_and(|time| !(0.0..=snapshot.elapsed + 1e-9).contains(&time))
                    || saved.meals >= u64::MAX / 2
                {
                    return Err("invalid individual checkpoint".into());
                }
                let mut wave = (snapshot.elapsed
                    / wave_interval(region, snapshot.habitat.prey_spacing))
                .floor() as u64;
                while wave > 0 && wave_time(snapshot.habitat, region, wave - 1) > snapshot.elapsed {
                    wave -= 1;
                }
                while wave_time(snapshot.habitat, region, wave) <= snapshot.elapsed {
                    wave += 1;
                }
                Ok(Individual {
                    species,
                    controller: Controller::load(root, species, snapshot.habitat)?
                        .restore(&saved)?,
                    vitality: saved.vitality,
                    previous_meals: saved.meals,
                    death_time: saved.death_time,
                    simulated: snapshot.elapsed,
                    wave,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            habitat: snapshot.habitat,
            elapsed: snapshot.elapsed,
            individuals,
        })
    }
}

fn wave_interval(region: usize, spacing: u8) -> f64 {
    (if region == 2 { 8.0 } else { 9.5 }) * f64::from(spacing)
}

fn wave_time(habitat: Habitat, region: usize, wave: u64) -> f64 {
    let offset = (mix(habitat.seed ^ wave ^ ((region as u64) << 36)) % 1200) as f64 / 1000.0;
    let light = ((wave as f64 * wave_interval(region, habitat.prey_spacing) / DAY_SECONDS).fract()
        - 0.5)
        .abs();
    let activity_delay = if region == 0 {
        light * 4.0
    } else {
        (0.5 - light) * 4.0
    };
    1.25 + wave as f64 * wave_interval(region, habitat.prey_spacing) + offset + activity_delay
}

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn habitat_clock_is_independent_of_call_frequency() {
        let mut one = Life::new(&root(), Habitat::default()).unwrap();
        let mut many = Life::new(&root(), Habitat::default()).unwrap();
        one.advance(2.0).unwrap();
        for _ in 0..20 {
            many.advance(0.1).unwrap();
        }
        for (a, b) in one.individuals().iter().zip(many.individuals()) {
            assert_eq!(a.controller.needs(), b.controller.needs());
            assert_eq!(a.controller.experience(), b.controller.experience());
            assert_eq!(a.meals(), b.meals());
        }
    }

    #[test]
    fn terminal_individual_and_memory_survive_checkpoint_reload() {
        use spider_brain::{
            experience::{Brain, Opportunity},
            senses::SenseSpecies,
        };

        let mut life = Life::new(
            &root(),
            Habitat {
                prey: false,
                water: false,
                ..Habitat::default()
            },
        )
        .unwrap();
        let hunter = &mut life.individuals[0];
        let mut needs = hunter.controller.needs();
        let mut brain = Brain::new(SenseSpecies::Phidippus, Experience::default());
        brain.choose(Opportunity::Prey(None), needs, 0.75).unwrap();
        brain.begin();
        brain.finish(false, 0.0).unwrap();
        needs.hunger = 1.0;
        hunter.vitality.health = 0.001;
        let fixture = IndividualSave {
            species: hunter.species,
            needs,
            experience: brain.experience().clone(),
            vitality: hunter.vitality,
            meals: 2,
            death_time: None,
            water: None,
            interests: vec![(1, [0.0, 0.0])],
        };
        hunter.controller = Controller::load(&root(), hunter.species, life.habitat)
            .unwrap()
            .restore(&fixture)
            .unwrap();
        hunter.previous_meals = fixture.meals;
        life.advance(0.2).unwrap();
        assert_eq!(life.individuals[0].vitality.death, Some(Death::Starvation));

        let path = std::env::temp_dir().join(format!("aranhapet-life-{}.ron", std::process::id()));
        life.save(&path).unwrap();
        let mut resumed = Life::load(&root(), &path).unwrap();
        fs::remove_file(path).unwrap();
        let before = resumed.individuals[0].controller.needs();
        resumed.advance(2.0).unwrap();
        let result = &resumed.individuals[0];
        assert_eq!(result.controller.experience(), &fixture.experience);
        assert_eq!(result.controller.needs(), before);
        assert_eq!(result.vitality.death, Some(Death::Starvation));
        assert_eq!(result.death_time, life.individuals[0].death_time);
        assert_eq!(result.meals(), fixture.meals);
        assert_eq!(
            result.controller.interests(),
            life.individuals[0].controller.interests()
        );
    }

    #[test]
    fn lack_of_water_kills_when_food_is_available() {
        let life = Life::new(&root(), Habitat::default()).unwrap();
        let mut needs = life.individuals[0].controller.needs();
        needs.hydration = 0.0;
        needs.hunger = 0.0;
        let mut vitality = Vitality {
            health: 1.0,
            death: None,
        };
        for _ in 0..120 {
            vitality.advance(needs, 0.1);
        }
        assert_eq!(vitality.death, Some(Death::Dehydration));
    }
}
