//! Offline residual locomotion experiment. No runtime admission.
#![forbid(unsafe_code)]

pub mod audit;
pub mod es_r2;
pub mod es_r3;

use spider_bridge::{
    functional_profile::FunctionalProfile,
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
    CanonicalSpecies,
};
use spider_core::{
    brake_reach::ReachModel, gait::PlanOverride, vec3::Vec3, Body, BodyContour, BodyLimits,
    LegMode, Simulation, SpeciesConfig, Vec2,
};
use std::{collections::BTreeMap, f64::consts::TAU, path::Path};

pub mod es_r4;

pub const SPECIES: [&str; 3] = [
    "phidippus_regius",
    "trochosa_ruricola",
    "latrodectus_occidentalis",
];
pub const DT: f64 = 1.0 / 60.0;
pub const OBS: usize = 56;
pub const ACTION: usize = 17;
const HIDDEN: usize = 32;
const WEIGHTS: usize = HIDDEN * (OBS + 1) + ACTION * (HIDDEN + 1);
const MIN_REACH: f64 = 8.0;
const EARLY_BIAS: f64 = -2.0;

#[derive(Clone)]
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn uniform(&mut self) -> f64 {
        ((self.next() >> 12) as f64 + 0.5) / 4503599627370496.0
    }
    fn normal(&mut self) -> f64 {
        (-2.0 * self.uniform().ln()).sqrt() * (TAU * self.uniform()).cos()
    }
}
fn derive(seed: u64, domain: u64, index: u64) -> u64 {
    Rng(seed ^ domain.wrapping_mul(0xd6e8feb86659fd93) ^ index.wrapping_mul(0x9e3779b97f4a7c15))
        .next()
}
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}

#[derive(Clone)]
pub struct Species {
    pub name: String,
    pub bl: f64,
    pub v_ref: f64,
    pub omega_ref: f64,
    limits: BodyLimits,
    config: SpeciesConfig,
    reach: Vec<ReachModel>,
}
impl Species {
    pub fn load(name: &str, max_bl: Option<f64>) -> Result<Self, String> {
        if !SPECIES.contains(&name) {
            return Err(format!("unknown species {name}"));
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("species");
        let file = |dir: &str| root.join(dir).join(format!("{name}.ron"));
        let morph = Morphology::load(&file("morphology"))?;
        let model = RigModel::load(&file("rigs"))?;
        let functional = FunctionalProfile::load(&file("functional"))?;
        let audit = AuditLimits::load(&root.join("biomechanics/generic.ron"))?;
        let rig = ResearchRig::build(&morph, &model, REFERENCE_L, audit)?;
        let template = CanonicalSpecies::load(&root.join("generic.ron"))?;
        let ground = functional.ground();
        let bl = rig.body_length_u;
        let v_ref = max_bl.unwrap_or(ground.run_bl_s) * bl;
        let omega_ref = ground.moving_yaw_rad_s.min(template.loaded().nav.max_omega);
        if !v_ref.is_finite() || v_ref <= 0.0 || !omega_ref.is_finite() || omega_ref <= 0.0 {
            return Err("invalid command range".into());
        }
        let mut config = template.loaded().gait.clone();
        config.legs = rig.legs.iter().map(|l| l.planar.clone()).collect();
        config.body_contour = BodyContour {
            half_length: rig.prosoma.radii.x,
            half_width: rig.prosoma.radii.y,
        };
        // Keep ALL the template's planar neighbor checks. No spatial-admission claim.
        let reach = rig
            .legs
            .iter()
            .map(|l| ReachModel::new(l.root, rig.height, l.anatomy, 0.0, 0.0))
            .collect::<Result<Vec<_>, _>>()?;
        if config.legs.len() != 8
            || config.gait.groups.len() != 2
            || config.gait.groups.iter().any(|g| g.leg_names.len() != 4)
        {
            return Err("expected two anatomical tetrads".into());
        }
        Ok(Self {
            name: name.into(),
            bl,
            v_ref,
            omega_ref,
            limits: BodyLimits {
                max_accel: ground.acceleration_bl_s2 * bl,
                max_decel: Some(ground.braking_bl_s2 * bl),
                max_omega: template.loaded().nav.max_omega,
            },
            config,
            reach,
        })
    }
    fn simulation(&self) -> Result<Simulation, String> {
        Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            self.limits,
            self.config.clone(),
            DT,
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub ticks: u64,
    pub alive: u64,
    pub reward: f64,
    pub hash: u64,
    pub violations: BTreeMap<String, u64>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub observation: [f64; OBS],
    pub reward: f64,
    pub done: bool,
}

#[derive(Clone, Copy)]
struct Command {
    v: f64,
    omega: f64,
}

pub struct Env<'a> {
    species: &'a Species,
    sim: Simulation,
    rng: Rng,
    command: Command,
    previous: Command,
    until: u64,
    fraction: f64,
    budget: u64,
    ticks: u64,
    alive: u64,
    reward: f64,
    done: bool,
    violations: BTreeMap<String, u64>,
}
impl<'a> Env<'a> {
    pub fn reset(
        species: &'a Species,
        seed: u64,
        fraction: f64,
        budget: u64,
    ) -> Result<Self, String> {
        if !(0.0..=1.0).contains(&fraction) || budget == 0 {
            return Err("invalid episode".into());
        }
        let mut env = Self {
            species,
            sim: species.simulation()?,
            rng: Rng(seed),
            command: Command { v: 0.0, omega: 0.0 },
            previous: Command { v: 0.0, omega: 0.0 },
            until: 0,
            fraction,
            budget,
            ticks: 0,
            alive: 0,
            reward: 0.0,
            done: false,
            violations: BTreeMap::new(),
        };
        let initial = env.sim.initial_frame()?;
        if !initial.violations.is_empty()
            || (0..8).any(|i| {
                let m = env.margin(i);
                !m.is_finite() || m < MIN_REACH
            })
        {
            return Err(format!(
                "{} invalid neutral state: {:?}, reach={}",
                species.name,
                initial.violations,
                env.min_margin()
            ));
        }
        env.next_command();
        Ok(env)
    }
    fn next_command(&mut self) {
        self.previous = self.command;
        self.command = Command {
            v: self.rng.uniform() * self.fraction * self.species.v_ref,
            omega: (2.0 * self.rng.uniform() - 1.0) * self.fraction * self.species.omega_ref,
        };
        self.until = self.ticks + 30 + self.rng.next() % 151;
    }
    fn margin(&self, index: usize) -> f64 {
        let leg = &self.sim.legs[index];
        self.species.reach[index].nominal_margin(
            self.sim.body,
            Vec3::from_xy(leg.foot_world(), leg.mode.swing_height()),
        )
    }
    fn min_margin(&self) -> f64 {
        (0..8).map(|i| self.margin(i)).fold(f64::INFINITY, f64::min)
    }
    pub fn observation(&self) -> [f64; OBS] {
        let mut x = [0.0; OBS];
        for (i, leg) in self.sim.legs.iter().enumerate() {
            let p = (leg.foot_world() - leg.hip_world(self.sim.body.pos, self.sim.body.heading))
                .rotate(-self.sim.body.heading)
                .scale(1.0 / self.species.bl);
            let progress = match leg.mode {
                LegMode::Stance { .. } => 0.0,
                LegMode::Swing {
                    elapsed, duration, ..
                } => (elapsed / duration).clamp(0.0, 1.0),
            };
            let age = self
                .sim
                .tick
                .saturating_sub(leg.last_transition_tick.unwrap_or(0)) as f64
                * DT;
            x[6 * i..6 * i + 6].copy_from_slice(&[
                p.x,
                p.y,
                self.margin(i) / self.species.bl,
                if leg.has_contact() { 1.0 } else { 0.0 },
                progress,
                age.min(3.0) / 3.0,
            ]);
        }
        let active = self
            .sim
            .legs
            .iter()
            .find(|l| l.mode.is_swing())
            .map(|l| l.config.group.as_str());
        let groups = &self.sim.gait.groups;
        let candidate = self.sim.residual_candidate_group();
        let group_feature = |name: &str| {
            if active == Some(name) {
                1.0
            } else if candidate == Some(name) {
                -1.0
            } else {
                0.0
            }
        };
        x[48..].copy_from_slice(&[
            self.sim.body.vel / self.species.v_ref,
            self.sim.body.omega / self.species.omega_ref,
            self.command.v / self.species.v_ref,
            self.command.omega / self.species.omega_ref,
            (self.command.v - self.previous.v) / self.species.v_ref,
            (self.command.omega - self.previous.omega) / self.species.omega_ref,
            group_feature(&groups[0].name),
            group_feature(&groups[1].name),
        ]);
        x
    }
    pub fn hash(&self) -> u64 {
        self.sim.trajectory_hash()
    }
    pub fn done(&self) -> bool {
        self.done
    }
    pub fn outcome(&self) -> Outcome {
        Outcome {
            ticks: self.ticks,
            alive: self.alive,
            reward: self.reward,
            hash: self.hash(),
            violations: self.violations.clone(),
        }
    }
    pub fn step_baseline(&mut self) -> Step {
        self.advance(None)
    }
    pub fn step(&mut self, action: &[f64; ACTION]) -> Step {
        self.advance(Some(action))
    }
    fn advance(&mut self, action: Option<&[f64; ACTION]>) -> Step {
        self.advance_observed(action, |_| {})
    }

    fn advance_observed(
        &mut self,
        action: Option<&[f64; ACTION]>,
        mut observe: impl FnMut(Result<&spider_core::FrameReport, &str>),
    ) -> Step {
        if self.done {
            return Step {
                observation: self.observation(),
                reward: 0.0,
                done: true,
            };
        }
        let mut fault = Vec::new();
        if let Some(action) = action {
            if action.iter().any(|x| !x.is_finite()) {
                fault.push("nonfinite_action".into());
            } else if let Some(group) = self.sim.residual_candidate_group().map(str::to_owned) {
                let mut per_leg = Vec::new();
                for (i, leg) in self
                    .sim
                    .legs
                    .iter()
                    .filter(|l| l.config.group == group)
                    .enumerate()
                {
                    let a = &action[i * 4..i * 4 + 4];
                    let end = Vec2::new(a[0].clamp(-1.0, 1.0), a[1].clamp(-1.0, 1.0))
                        .scale(0.05 * self.species.bl)
                        .rotate(self.sim.body.heading);
                    per_leg.push((
                        leg.config.name.clone(),
                        end,
                        a[2].clamp(-1.0, 1.0) * 0.05,
                        a[3].clamp(-1.0, 1.0) * 0.025 * self.species.bl,
                    ));
                }
                if per_leg
                    .iter()
                    .any(|(_, d, t, h)| d.len() > 0.0 || t.abs() > 0.0 || h.abs() > 0.0)
                {
                    if let Err(e) = self.sim.set_plan_override(PlanOverride { per_leg }) {
                        fault.push(format!("override:{e}"));
                    }
                }
                if action[16] > 0.0 && (self.command.v > 1e-8 || self.command.omega.abs() > 1e-8) {
                    // Eligibility is rechecked inside the core at the actual launch.
                    let _ = self.sim.request_early_start(&group);
                }
            }
        }
        self.ticks += 1;
        if fault.is_empty() {
            match self.sim.step(self.command.v, self.command.omega) {
                Ok(frame) => {
                    observe(Ok(&frame));
                    fault.extend(frame.violations.iter().map(|v| v.name.to_owned()));
                    if (0..8).any(|i| {
                        let m = self.margin(i);
                        !m.is_finite() || m < MIN_REACH
                    }) {
                        fault.push("reach_reserve".into());
                    }
                }
                Err(error) => {
                    observe(Err(&error));
                    fault.push("scheduler_error".into());
                }
            }
        }
        fault.sort();
        fault.dedup();
        let alive = fault.is_empty();
        if alive {
            self.alive += 1;
        } else {
            for f in fault {
                *self.violations.entry(f).or_default() += 1;
            }
        }
        let reward = if alive {
            1.0 - (self.sim.body.vel - self.command.v).abs() / self.species.v_ref
                - (self.sim.body.omega - self.command.omega).abs() / self.species.omega_ref
        } else {
            0.0
        };
        self.reward += reward;
        self.done = !alive || self.ticks >= self.budget;
        if !self.done && self.ticks >= self.until {
            self.next_command();
        } else {
            self.previous = self.command;
        }
        Step {
            observation: self.observation(),
            reward,
            done: self.done,
        }
    }
}

#[derive(Clone)]
pub struct Policy {
    weights: Vec<f64>,
}
impl Policy {
    pub fn zero() -> Self {
        Self {
            weights: vec![0.0; WEIGHTS],
        }
    }
    fn initial(seed: u64) -> Self {
        let mut p = Self::zero();
        let mut rng = Rng(seed);
        for w in &mut p.weights[..HIDDEN * (OBS + 1)] {
            *w = rng.normal() / (OBS as f64).sqrt();
        }
        p
    }
    pub fn action(&self, obs: &[f64; OBS]) -> [f64; ACTION] {
        let mut hidden = [0.0; HIDDEN];
        for (h, row) in hidden.iter_mut().zip(
            self.weights[..HIDDEN * (OBS + 1)]
                .as_chunks::<{ OBS + 1 }>()
                .0,
        ) {
            *h = (row[OBS] + row[..OBS].iter().zip(obs).map(|(w, x)| w * x).sum::<f64>()).tanh();
        }
        let mut out = [0.0; ACTION];
        for (i, (y, row)) in out
            .iter_mut()
            .zip(
                self.weights[HIDDEN * (OBS + 1)..]
                    .as_chunks::<{ HIDDEN + 1 }>()
                    .0,
            )
            .enumerate()
        {
            *y = (row[HIDDEN]
                + row[..HIDDEN]
                    .iter()
                    .zip(hidden)
                    .map(|(w, x)| w * x)
                    .sum::<f64>()
                + if i == 16 { EARLY_BIAS } else { 0.0 })
            .tanh();
        }
        out
    }
}
fn rollout(
    species: &Species,
    policy: Option<&Policy>,
    seed: u64,
    ticks: u64,
    fraction: f64,
) -> Result<Outcome, String> {
    let mut env = Env::reset(species, seed, fraction, ticks)?;
    while !env.done() {
        if let Some(p) = policy {
            let a = p.action(&env.observation());
            env.step(&a);
        } else {
            env.step_baseline();
        }
    }
    Ok(env.outcome())
}
#[derive(Debug, Clone, PartialEq)]
pub struct EvalRow {
    pub seed: u64,
    pub baseline: Outcome,
    pub policy: Outcome,
}
pub fn evaluate(
    species: &Species,
    policy: &Policy,
    seed: u64,
    episodes: usize,
    ticks: u64,
    fraction: f64,
) -> Result<Vec<EvalRow>, String> {
    (0..episodes)
        .map(|i| {
            let seed = derive(seed, 0x4556414c, i as u64);
            Ok(EvalRow {
                seed,
                baseline: rollout(species, None, seed, ticks, fraction)?,
                policy: rollout(species, Some(policy), seed, ticks, fraction)?,
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub seed: u64,
    pub population: usize,
    pub sigma: f64,
    pub learning_rate: f64,
    pub ticks: u64,
}
impl Config {
    fn validate(self) -> Result<(), String> {
        if !(2..=256).contains(&self.population)
            || !self.population.is_multiple_of(2)
            || !self.sigma.is_finite()
            || self.sigma <= 0.0
            || !self.learning_rate.is_finite()
            || self.learning_rate <= 0.0
            || self.ticks == 0
        {
            return Err("invalid ES configuration (population must be even, 2..256)".into());
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct Trainer {
    pub config: Config,
    pub generation: u64,
    pub curriculum: u32,
    pub policy: Policy,
}
pub struct Generation {
    pub ticks: u64,
    pub survival: f64,
    pub mean_reward: f64,
    pub center_survival: f64,
    pub violations: BTreeMap<String, u64>,
}
impl Trainer {
    pub fn new(config: Config) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            config,
            generation: 0,
            curriculum: 30,
            policy: Policy::initial(derive(config.seed, 1, 0)),
        })
    }
    pub fn fraction(&self) -> f64 {
        f64::from(self.curriculum) / 100.0
    }
    pub fn encode(&self, species: &Species, commit: &str) -> String {
        let c = self.config;
        let mut s=format!("spider-train-v1\ncommit={commit}\nspecies={}\nv_ref={:016x}\nomega_ref={:016x}\nseed={}\ngeneration={}\ncurriculum={}\npopulation={}\nsigma={:016x}\nlearning_rate={:016x}\nticks={}\nweights={}\n",species.name,species.v_ref.to_bits(),species.omega_ref.to_bits(),c.seed,self.generation,self.curriculum,c.population,c.sigma.to_bits(),c.learning_rate.to_bits(),c.ticks,WEIGHTS);
        for w in &self.policy.weights {
            s.push_str(&format!("{:016x}\n", w.to_bits()));
        }
        let hash = checksum(s.as_bytes());
        s.push_str(&format!("hash={hash:016x}\n"));
        s
    }
    pub fn decode(text: &str, species: &Species, commit: &str) -> Result<Self, String> {
        let (body, hash) = text.rsplit_once("hash=").ok_or("missing hash")?;
        if hash != format!("{:016x}\n", checksum(body.as_bytes())) {
            return Err("checkpoint checksum mismatch".into());
        }
        let mut lines = body.lines();
        if lines.next() != Some("spider-train-v1") {
            return Err("checkpoint version".into());
        }
        fn field<'a>(lines: &mut std::str::Lines<'a>, key: &str) -> Result<&'a str, String> {
            let (k, v) = lines
                .next()
                .and_then(|l| l.split_once('='))
                .ok_or("missing field")?;
            if k != key {
                return Err(format!("expected {key}"));
            }
            Ok(v)
        }
        fn hex(s: &str) -> Result<u64, String> {
            u64::from_str_radix(s, 16).map_err(|e| e.to_string())
        }
        fn num<T: std::str::FromStr>(s: &str) -> Result<T, String> {
            s.parse().map_err(|_| "invalid number".into())
        }
        if field(&mut lines, "commit")? != commit
            || field(&mut lines, "species")? != species.name
            || hex(field(&mut lines, "v_ref")?)? != species.v_ref.to_bits()
            || hex(field(&mut lines, "omega_ref")?)? != species.omega_ref.to_bits()
        {
            return Err("checkpoint commit/species/range mismatch".into());
        }
        let seed = num(field(&mut lines, "seed")?)?;
        let generation = num(field(&mut lines, "generation")?)?;
        let curriculum: u32 = num(field(&mut lines, "curriculum")?)?;
        let config = Config {
            seed,
            population: num(field(&mut lines, "population")?)?,
            sigma: f64::from_bits(hex(field(&mut lines, "sigma")?)?),
            learning_rate: f64::from_bits(hex(field(&mut lines, "learning_rate")?)?),
            ticks: num(field(&mut lines, "ticks")?)?,
        };
        config.validate()?;
        if !(30..=100).contains(&curriculum)
            || !curriculum.is_multiple_of(10)
            || num::<usize>(field(&mut lines, "weights")?)? != WEIGHTS
        {
            return Err("invalid curriculum/network".into());
        }
        let weights = lines
            .map(|l| hex(l).map(f64::from_bits))
            .collect::<Result<Vec<_>, _>>()?;
        if weights.len() != WEIGHTS || weights.iter().any(|w| !w.is_finite()) {
            return Err("invalid weights".into());
        }
        Ok(Self {
            config,
            generation,
            curriculum,
            policy: Policy { weights },
        })
    }
}

fn noise(seed: u64) -> Vec<f64> {
    let mut rng = Rng(seed);
    (0..WEIGHTS).map(|_| rng.normal()).collect()
}
pub fn train_generation(species: &Species, trainer: &mut Trainer) -> Result<Generation, String> {
    let cfg = trainer.config;
    cfg.validate()?;
    let fraction = trainer.fraction();
    let generation_seed = derive(cfg.seed, 0x54524149, trainer.generation);
    let center = &trainer.policy;
    let results = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(cfg.population);
        for index in 0..cfg.population {
            // Common random numbers within each antithetic pair. No shared RNG.
            let pair = (index / 2) as u64;
            let noise_seed = derive(generation_seed, 2, pair);
            let seed = derive(generation_seed, 3, pair);
            handles.push(scope.spawn(move || {
                let e = noise(noise_seed);
                let sign = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
                let p = Policy {
                    weights: center
                        .weights
                        .iter()
                        .zip(e)
                        .map(|(w, n)| w + sign * cfg.sigma * n)
                        .collect(),
                };
                rollout(species, Some(&p), seed, cfg.ticks, fraction)
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().map_err(|_| "ES worker panicked".to_owned())?)
            .collect::<Result<Vec<_>, String>>()
    })?;
    let n = cfg.population as f64;
    // OpenAI-ES Gaussian score estimator, centered ranks (ties share rank).
    let mut order: Vec<usize> = (0..results.len()).collect();
    order.sort_by(|&a, &b| {
        results[a]
            .reward
            .total_cmp(&results[b].reward)
            .then(a.cmp(&b))
    });
    let mut utility = vec![0.0; results.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len()
            && results[order[i]].reward.to_bits() == results[order[j]].reward.to_bits()
        {
            j += 1;
        }
        let rank = (i + j - 1) as f64 * 0.5 / (n - 1.0) - 0.5;
        for &idx in &order[i..j] {
            utility[idx] = rank;
        }
        i = j;
    }
    let mut grad = vec![0.0; WEIGHTS];
    for pair in 0..cfg.population / 2 {
        let diff = utility[2 * pair] - utility[2 * pair + 1];
        for (g, e) in grad
            .iter_mut()
            .zip(noise(derive(generation_seed, 2, pair as u64)))
        {
            *g += diff * e;
        }
    }
    for (w, g) in trainer.policy.weights.iter_mut().zip(grad) {
        *w += cfg.learning_rate * g / (n * cfg.sigma);
    }
    if trainer.policy.weights.iter().any(|w| !w.is_finite()) {
        return Err("nonfinite ES update".into());
    }
    let mut ticks = results.iter().map(|r| r.ticks).sum::<u64>();
    let alive = results.iter().map(|r| r.alive).sum::<u64>();
    let survival = alive as f64 / (n * cfg.ticks as f64);
    let mut violations = BTreeMap::new();
    for r in &results {
        for (k, v) in &r.violations {
            *violations.entry(k.clone()).or_insert(0) += v;
        }
    }
    // Curriculum tests the unperturbed updated policy on separate fixed-index seeds.
    let mut center_alive = 0;
    for ep in 0..4 {
        let r = rollout(
            species,
            Some(&trainer.policy),
            derive(generation_seed, 4, ep),
            cfg.ticks,
            fraction,
        )?;
        ticks += r.ticks;
        center_alive += r.alive;
    }
    let center_survival = center_alive as f64 / (4.0 * cfg.ticks as f64);
    if center_survival > 0.90 {
        trainer.curriculum = (trainer.curriculum + 10).min(100);
    }
    trainer.generation += 1;
    Ok(Generation {
        ticks,
        survival,
        mean_reward: results.iter().map(|r| r.reward).sum::<f64>() / n,
        center_survival,
        violations,
    })
}
