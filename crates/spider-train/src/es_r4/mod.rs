//! R4 experimental trainer. Only the planar collision proxies are replaced.
//! R1-R3 use their original Environment, network and checkpoint format.
use super::{checksum, derive, Config, Env, Outcome, Rng, DT, HIDDEN};
use spider_bridge::{
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
};
use spider_core::{gait::PlanOverride, Body, LegMode, Vec2};
use std::{collections::BTreeSet, io::Write, path::Path};

pub mod optimizer;
pub mod r5;
pub mod spatial;
pub mod trace;
pub const OBS: usize = 160;
pub const ACTION: usize = 34;
const WEIGHTS: usize = HIDDEN * (OBS + 1) + ACTION * (HIDDEN + 1);
const DEADLINE_TICKS: usize = 60;
const EARLY_BIAS: f64 = -0.10;
const XY_SCALE: f64 = 0.10;
const DURATION_SCALE: f64 = 0.10;
const HEIGHT_SCALE: f64 = 0.05;

#[derive(Clone)]
pub struct Species {
    pub legacy: super::Species,
    pub rig: ResearchRig,
    pub limits: AuditLimits,
}
impl Species {
    pub fn load(name: &str, max_bl: Option<f64>) -> Result<Self, String> {
        let legacy = super::Species::load(name, max_bl)?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species");
        let file = |dir: &str| root.join(dir).join(format!("{name}.ron"));
        let limits = AuditLimits::load(&root.join("biomechanics/generic.ron"))?;
        let rig = ResearchRig::build(
            &Morphology::load(&file("morphology"))?,
            &RigModel::load(&file("rigs"))?,
            REFERENCE_L,
            limits,
        )?;
        if rig
            .legs
            .iter()
            .zip(&legacy.config.legs)
            .any(|(a, b)| a.name != b.name)
            || rig.legs.len() != 8
        {
            return Err("R4 anatomical order mismatch".into());
        }
        Ok(Self {
            legacy,
            rig,
            limits,
        })
    }
}

/// Deadline under a FROZEN current command and immobile contact. First tick
/// below the existing reserve, or horizon if censored. No future command leak.
pub fn contact_deadlines(
    species: &Species,
    body: Body,
    v: f64,
    omega: f64,
    sample: &spatial::Sample,
) -> Result<[usize; 8], String> {
    let mut deadlines = [DEADLINE_TICKS; 8];
    let mut future = body;
    for t in 1..=DEADLINE_TICKS {
        future
            .update(v, omega, DT, species.legacy.limits)
            .map_err(|e| format!("deadline: {e:?}"))?;
        for (i, deadline) in deadlines.iter_mut().enumerate() {
            if *deadline == DEADLINE_TICKS && sample.contacts[i].stance {
                let m = species.legacy.reach[i].nominal_margin(future, sample.contacts[i].target);
                if !m.is_finite() || m < species.limits.min_reach {
                    *deadline = t;
                }
            }
        }
    }
    Ok(deadlines)
}

pub struct Environment<'a> {
    species: &'a Species,
    env: Env<'a>,
    sample: spatial::Sample,
    reach_delta: [f64; 8],
    planar_proxy_count: u64,
    last_faults: Vec<String>,
    actual_frame: bool,
}
impl<'a> Environment<'a> {
    pub fn reset(
        species: &'a Species,
        seed: u64,
        fraction: f64,
        budget: u64,
    ) -> Result<Self, String> {
        let env = Env::reset(&species.legacy, seed, fraction, budget)?;
        let frame = env.sim.clone().initial_frame()?;
        let sample = spatial::from_frame(species, &frame, None)?;
        if !sample.faults.is_empty() {
            return Err(format!("R4 neutral 3D gate: {:?}", sample.details));
        }
        // Env::reset already fixed the first command and RNG state.
        Ok(Self {
            species,
            env,
            sample,
            reach_delta: [0.0; 8],
            planar_proxy_count: 0,
            last_faults: Vec::new(),
            actual_frame: true,
        })
    }
    pub fn done(&self) -> bool {
        self.env.done
    }
    pub fn outcome(&self) -> Outcome {
        self.env.outcome()
    }
    pub fn planar_proxy_count(&self) -> u64 {
        self.planar_proxy_count
    }
    pub fn observation(&self) -> Result<[f64; OBS], String> {
        let mut x = [0.0; OBS];
        x[..super::OBS].copy_from_slice(&self.env.observation());
        let bl = self.species.legacy.bl;
        let body = self.env.sim.body;
        let deadline = contact_deadlines(
            self.species,
            body,
            self.env.command.v,
            self.env.command.omega,
            &self.sample,
        )?;
        let mut group_remaining = [0.0_f64; 2];
        for (i, leg) in self.env.sim.legs.iter().enumerate() {
            let (end, duration, height) = match leg.mode {
                LegMode::Stance { foot_world } => (foot_world, 0.0, 0.0),
                LegMode::Swing {
                    end,
                    duration,
                    elapsed,
                    h_max,
                    ..
                } => (end, (duration - elapsed).max(0.0), h_max),
            };
            let g = if leg.config.group == self.env.sim.gait.groups[1].name {
                1
            } else {
                0
            };
            group_remaining[g] = group_remaining[g].max(duration);
            let target = (end - leg.hip_world(body.pos, body.heading))
                .rotate(-body.heading)
                .scale(1.0 / bl);
            let velocity = self.sample.velocity[i].rotate(0.0, 0.0, -body.heading) * (DT / bl);
            x[56 + 12 * i..56 + 12 * (i + 1)].copy_from_slice(&[
                self.sample.contacts[i].target.z / bl,
                duration,
                target.x,
                target.y,
                height / bl,
                velocity.x,
                velocity.y,
                velocity.z,
                self.sample.gap[i] / bl,
                self.sample.body_gap[i] / bl,
                deadline[i] as f64 / DEADLINE_TICKS as f64,
                self.reach_delta[i] / bl,
            ]);
        }
        let groups = &self.env.sim.gait.groups;
        // Group readiness is an observed lower bound, not permission to launch.
        let candidate = self.env.sim.residual_candidate_group();
        x[152..].copy_from_slice(&[
            (self.env.until.saturating_sub(self.env.ticks) as f64 * DT) / 3.0,
            group_remaining[0],
            group_remaining[1],
            f64::from(u8::from(candidate == Some(groups[0].name.as_str()))),
            f64::from(u8::from(candidate == Some(groups[1].name.as_str()))),
            self.sample.minimum_reach() / bl,
            self.sample.minimum_gap() / bl,
            self.sample.minimum_body_gap() / bl,
        ]);
        if x.iter().any(|v| !v.is_finite()) {
            return Err("nonfinite R4 observation".into());
        }
        Ok(x)
    }
    pub fn step(&mut self, action: &[f64; ACTION]) -> Result<(), String> {
        if self.done() {
            return Ok(());
        }
        if action.iter().any(|v| !v.is_finite()) {
            return Err("nonfinite R4 action".into());
        }
        let env = &mut self.env;
        let bl = self.species.legacy.bl;
        let command = env.command;
        let group = if action[32] > 0.0 || action[33] > 0.0 {
            let i = if action[33] > action[32] { 1 } else { 0 };
            Some(env.sim.gait.groups[i].name.clone())
        } else {
            None
        };
        let per_leg = env
            .sim
            .legs
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let a = &action[4 * i..4 * i + 4];
                (
                    l.config.name.clone(),
                    Vec2::new(a[0].clamp(-1.0, 1.0), a[1].clamp(-1.0, 1.0))
                        .scale(XY_SCALE * bl)
                        .rotate(env.sim.body.heading),
                    a[2].clamp(-1.0, 1.0) * DURATION_SCALE,
                    a[3].clamp(-1.0, 1.0) * HEIGHT_SCALE * bl,
                )
            })
            .collect();
        env.ticks += 1;
        let mut faults = BTreeSet::<String>::new();
        self.last_faults.clear();
        self.actual_frame = false;
        match env.sim.step_with_residuals(
            command.v,
            command.omega,
            PlanOverride { per_leg },
            group.as_deref(),
        ) {
            Ok(frame) => {
                self.actual_frame = true;
                for v in &frame.violations {
                    if spatial::planar_proxy(v.name) {
                        self.planar_proxy_count += 1;
                    } else {
                        faults.insert(v.name.to_owned());
                    }
                    self.last_faults
                        .push(format!("planar {}: {}", v.name, v.detail));
                }
                let sample = spatial::from_frame(self.species, &frame, Some(&self.sample))?;
                for (i, delta) in self.reach_delta.iter_mut().enumerate() {
                    *delta = sample.reach[i] - self.sample.reach[i];
                }
                faults.extend(sample.faults.iter().map(|s| (*s).to_owned()));
                self.last_faults.extend(sample.details.iter().cloned());
                self.sample = sample;
            }
            Err(e) => {
                faults.insert("scheduler_error".into());
                self.last_faults.push(e);
            }
        }
        let alive = faults.is_empty();
        if alive {
            env.alive += 1;
        } else {
            for name in faults {
                *env.violations.entry(name).or_default() += 1;
            }
        }
        if alive {
            env.reward += 1.0
                - (env.sim.body.vel - command.v).abs() / self.species.legacy.v_ref
                - (env.sim.body.omega - command.omega).abs() / self.species.legacy.omega_ref;
        }
        env.done = !alive || env.ticks >= env.budget;
        if !env.done && env.ticks >= env.until {
            env.next_command();
        } else {
            env.previous = env.command;
        }
        Ok(())
    }
    pub fn trace_row(&self, out: &mut impl Write) -> Result<(), String> {
        trace::write_sample(
            out,
            self.env.ticks,
            &self.sample,
            self.species,
            &self.last_faults,
            self.env.sim.body,
            self.actual_frame,
        )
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
    pub fn initial(seed: u64) -> Self {
        let mut p = Self::zero();
        let mut rng = Rng(seed);
        for w in &mut p.weights[..HIDDEN * (OBS + 1)] {
            *w = rng.normal() / (OBS as f64).sqrt();
        }
        p
    }
    /// Transfer legacy hidden features and duplicate the shared tetrad head by
    /// the actual species leg order. New input columns start at zero. Wider
    /// action scales mean this is an initialization, NOT trajectory equivalence.
    pub fn migrate(species: &Species, old: &super::Policy) -> Self {
        let mut p = Self::zero();
        for (new, old) in p.weights[..HIDDEN * (OBS + 1)]
            .as_chunks_mut::<{ OBS + 1 }>()
            .0
            .iter_mut()
            .zip(
                old.weights[..HIDDEN * (super::OBS + 1)]
                    .as_chunks::<{ super::OBS + 1 }>()
                    .0,
            )
        {
            new[..super::OBS].copy_from_slice(&old[..super::OBS]);
            new[OBS] = old[super::OBS];
        }
        let old_rows = old.weights[HIDDEN * (super::OBS + 1)..]
            .as_chunks::<{ HIDDEN + 1 }>()
            .0;
        let new_rows = p.weights[HIDDEN * (OBS + 1)..]
            .as_chunks_mut::<{ HIDDEN + 1 }>()
            .0;
        for group in &species.legacy.config.gait.groups {
            for (slot, (i, _)) in species
                .legacy
                .config
                .legs
                .iter()
                .enumerate()
                .filter(|(_, l)| l.group == group.name)
                .enumerate()
            {
                for j in 0..4 {
                    for (w, old) in new_rows[4 * i + j].iter_mut().zip(old_rows[4 * slot + j]) {
                        *w = old * 0.5;
                    }
                }
            }
        }
        // R2 never learned early launch in the audited sample. Start the two
        // new heads at zero with a small negative bias, not the old -2 bias.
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
                + if i >= 32 { EARLY_BIAS } else { 0.0 })
            .tanh();
        }
        out
    }
}
fn noise(seed: u64) -> Vec<f64> {
    let mut rng = Rng(seed);
    (0..WEIGHTS).map(|_| rng.normal()).collect()
}
pub fn rollout(
    species: &Species,
    policy: Option<&Policy>,
    seed: u64,
    ticks: u64,
    fraction: f64,
) -> Result<Outcome, String> {
    let mut env = Environment::reset(species, seed, fraction, ticks)?;
    while !env.done() {
        let action = if let Some(p) = policy {
            p.action(&env.observation()?)
        } else {
            [0.0; ACTION]
        };
        env.step(&action)?;
    }
    Ok(env.outcome())
}

#[derive(Clone)]
struct Trainer {
    config: Config,
    generation: u64,
    curriculum: u32,
    policy: Policy,
}
impl Trainer {
    fn new(config: Config) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            config,
            generation: 0,
            curriculum: 30,
            policy: Policy::initial(derive(config.seed, 1, 0)),
        })
    }
    fn fraction(&self) -> f64 {
        f64::from(self.curriculum) / 100.0
    }
    fn encode(&self, species: &Species, commit: &str) -> String {
        let c = self.config;
        let mut s = format!("spider-train-r4-spatial-neutral-160-34\ncommit={commit}\nspecies={}\nv_ref={:016x}\nomega_ref={:016x}\nseed={}\ngeneration={}\ncurriculum={}\npopulation={}\nsigma={:016x}\nlearning_rate={:016x}\nticks={}\nweights={}\n", species.legacy.name,species.legacy.v_ref.to_bits(),species.legacy.omega_ref.to_bits(),c.seed,self.generation,self.curriculum,c.population,c.sigma.to_bits(),c.learning_rate.to_bits(),c.ticks,WEIGHTS);
        for w in &self.policy.weights {
            s.push_str(&format!("{:016x}\n", w.to_bits()));
        }
        format!("{s}hash={:016x}\n", checksum(s.as_bytes()))
    }
    fn decode(text: &str, species: &Species, commit: &str) -> Result<Self, String> {
        let (body, hash) = text.rsplit_once("hash=").ok_or("missing hash")?;
        if hash != format!("{:016x}\n", checksum(body.as_bytes())) {
            return Err("R4 checksum mismatch".into());
        }
        let mut lines = body.lines();
        if lines.next() != Some("spider-train-r4-spatial-neutral-160-34") {
            return Err("R4 network version mismatch".into());
        }
        fn field<'a>(lines: &mut std::str::Lines<'a>, key: &str) -> Result<&'a str, String> {
            let (k, v) = lines
                .next()
                .and_then(|s| s.split_once('='))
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
            || field(&mut lines, "species")? != species.legacy.name
            || hex(field(&mut lines, "v_ref")?)? != species.legacy.v_ref.to_bits()
            || hex(field(&mut lines, "omega_ref")?)? != species.legacy.omega_ref.to_bits()
        {
            return Err("R4 checkpoint identity mismatch".into());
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
            return Err("R4 curriculum/weights mismatch".into());
        }
        let weights = lines
            .map(|s| hex(s).map(f64::from_bits))
            .collect::<Result<Vec<_>, _>>()?;
        if weights.len() != WEIGHTS || weights.iter().any(|w| !w.is_finite()) {
            return Err("invalid R4 weights".into());
        }
        Ok(Self {
            config,
            generation,
            curriculum,
            policy: Policy { weights },
        })
    }
}

pub fn import_policy(species: &Species, text: &str, commit: &str) -> Result<(Policy, u32), String> {
    if text.starts_with("spider-train-r4\n") {
        let t = optimizer::R4Trainer::decode(text, species, commit)?;
        return Ok((t.policy().clone(), t.level()));
    }
    if text.starts_with("spider-train-r4-spatial-neutral-160-34\n") {
        let t = Trainer::decode(text, species, commit)?;
        return Ok((t.policy, t.curriculum));
    }
    let (old, level) = if text.starts_with("spider-train-r3\n") {
        let t = super::es_r3::R3Trainer::decode(text, &species.legacy, commit)?;
        (t.policy().clone(), t.level())
    } else if text.starts_with("spider-train-r2\n") {
        let t = super::es_r2::R2Trainer::decode(text, &species.legacy, commit)?;
        (t.policy().clone(), t.level())
    } else {
        let t = super::Trainer::decode(text, &species.legacy, commit)?;
        (t.policy, t.curriculum)
    };
    Ok((Policy::migrate(species, &old), level))
}
