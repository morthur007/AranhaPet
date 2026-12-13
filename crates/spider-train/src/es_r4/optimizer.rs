//! Multi-scale residual ES. Separate exploratory center from validated champion.
use super::{checksum, derive, noise, rollout, Config, Policy, Species, Trainer, WEIGHTS};
use crate::es_r2::Score;
use std::{cmp::Ordering, collections::BTreeMap};

const TRAIN: u64 = 0x5234_5452;
const NOISE: u64 = 0x5234_4e4f;
const ANCHOR: u64 = 0x5234_414e;
const ROTATE: u64 = 0x5234_524f;
const CONFIRM: u64 = 0x5234_434f;
const PROMOTE: u64 = 0x5234_5052;

#[derive(Clone, Copy, Debug)]
pub struct R4Config {
    pub es: Config,
    pub training_episodes: usize,
    pub validation_episodes: usize,
    pub finalists: usize,
    pub promotion_streak: u32,
}
impl R4Config {
    fn validate(self) -> Result<(), String> {
        self.es.validate()?;
        if !(1..=64).contains(&self.training_episodes)
            || !(4..=256).contains(&self.validation_episodes)
            || !(1..=self.es.population).contains(&self.finalists)
            || !(1..=100).contains(&self.promotion_streak)
            || !(0.005..=0.1).contains(&self.es.sigma)
            || self.es.ticks > 1_000_000
        {
            return Err("invalid R4 configuration".into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct Batch {
    score: Score,
    ticks: u64,
    violations: BTreeMap<String, u64>,
}
fn compare(a: Score, b: Score) -> Ordering {
    a.alive
        .cmp(&b.alive)
        .then_with(|| a.reward.total_cmp(&b.reward))
}
fn seeds(seed: u64, domain: u64, epoch: u64, count: usize) -> Vec<u64> {
    (0..count)
        .map(|i| derive(derive(seed, domain, epoch), domain, i as u64))
        .collect()
}
fn batch(
    species: &Species,
    policy: &Policy,
    seeds: &[u64],
    ticks: u64,
    fraction: f64,
) -> Result<Batch, String> {
    let mut b = Batch::default();
    for &seed in seeds {
        let r = rollout(species, Some(policy), seed, ticks, fraction)?;
        b.ticks += r.ticks;
        b.score.alive += r.alive;
        b.score.budget += ticks;
        b.score.reward += r.reward;
        for (name, count) in r.violations {
            *b.violations.entry(name).or_default() += count;
        }
    }
    if !b.score.reward.is_finite() {
        return Err("nonfinite reward".into());
    }
    Ok(b)
}

#[derive(Clone)]
pub struct R4Trainer {
    settings: R4Config,
    state: Trainer, // validated champion
    center: Policy,
    sigma: f64,
    stagnant: u32,
    streak: u32,
}
impl R4Trainer {
    pub fn new(settings: R4Config, level: u32, policy: Policy) -> Result<Self, String> {
        settings.validate()?;
        if !(30..=100).contains(&level) || !level.is_multiple_of(10) {
            return Err("invalid curriculum level".into());
        }
        let mut state = Trainer::new(settings.es)?;
        state.curriculum = level;
        state.policy = policy.clone();
        Ok(Self {
            settings,
            state,
            center: policy,
            sigma: settings.es.sigma,
            stagnant: 0,
            streak: 0,
        })
    }
    pub fn episode_ticks(&self) -> u64 {
        self.settings.es.ticks
    }
    pub fn level(&self) -> u32 {
        self.state.curriculum
    }
    pub fn generation(&self) -> u64 {
        self.state.generation
    }
    pub fn policy(&self) -> &Policy {
        &self.state.policy
    }
    pub fn fraction(&self) -> f64 {
        self.state.fraction()
    }
    pub fn encode(&self, species: &Species, commit: &str) -> String {
        let mut center = self.state.clone();
        center.policy = self.center.clone();
        let champion = self.state.encode(species, commit);
        let mut body = format!("spider-train-r4\ntraining={}\nvalidation={}\nfinalists={}\npromotion={}\nstreak={}\nstagnant={}\nsigma={:016x}\nchampion_bytes={}\n", self.settings.training_episodes, self.settings.validation_episodes, self.settings.finalists, self.settings.promotion_streak, self.streak, self.stagnant, self.sigma.to_bits(), champion.len());
        body.push_str(&champion);
        body.push_str(&center.encode(species, commit));
        format!("{body}r4_hash={:016x}\n", checksum(body.as_bytes()))
    }
    pub fn decode(text: &str, species: &Species, commit: &str) -> Result<Self, String> {
        let (body, hash) = text.rsplit_once("r4_hash=").ok_or("missing R4 checksum")?;
        if hash != format!("{:016x}\n", checksum(body.as_bytes())) {
            return Err("R4 checksum mismatch".into());
        }
        let mut lines = body.splitn(10, '\n');
        if lines.next() != Some("spider-train-r4") {
            return Err("invalid R4 version".into());
        }
        fn field<T: std::str::FromStr>(
            lines: &mut std::str::SplitN<'_, char>,
            name: &str,
        ) -> Result<T, String> {
            let (key, value) = lines
                .next()
                .and_then(|l| l.split_once('='))
                .ok_or("missing R4 field")?;
            if key != name {
                return Err(format!("expected R4 field {name}"));
            }
            value
                .parse()
                .map_err(|_| format!("invalid R4 field {name}"))
        }
        let training_episodes = field(&mut lines, "training")?;
        let validation_episodes = field(&mut lines, "validation")?;
        let finalists = field(&mut lines, "finalists")?;
        let promotion_streak = field(&mut lines, "promotion")?;
        let streak = field(&mut lines, "streak")?;
        let stagnant = field(&mut lines, "stagnant")?;
        let sigma_bits: String = field(&mut lines, "sigma")?;
        let sigma =
            f64::from_bits(u64::from_str_radix(&sigma_bits, 16).map_err(|e| e.to_string())?);
        let n: usize = field(&mut lines, "champion_bytes")?;
        let payload = lines.next().ok_or("missing R4 payload")?;
        if n > payload.len() || !payload.is_char_boundary(n) {
            return Err("invalid R4 payload length".into());
        }
        let (a, b) = payload.split_at(n);
        let state = Trainer::decode(a, species, commit)?;
        let center = Trainer::decode(b, species, commit)?;
        let settings = R4Config {
            es: state.config,
            training_episodes,
            validation_episodes,
            finalists,
            promotion_streak,
        };
        settings.validate()?;
        // Both inner payloads must have identical metadata (not just generation).
        let mut same = center.clone();
        same.policy = state.policy.clone();
        if same.encode(species, commit) != a
            || !(0.005..=0.1).contains(&sigma)
            || streak >= promotion_streak
            || stagnant >= 25
        {
            return Err("invalid R4 optimizer state".into());
        }
        Ok(Self {
            settings,
            state,
            center: center.policy,
            sigma,
            stagnant,
            streak,
        })
    }
    pub fn champion_weights(&self, species: &Species, commit: &str) -> String {
        self.state.encode(species, commit)
    }
}

pub struct R4Generation {
    pub ticks: u64,
    pub population: Score,
    pub incumbent: Score,
    pub champion: Score,
    pub confirmation: Score,
    pub holdout: Score,
    pub accepted: bool,
    pub sigma_used: f64,
    pub sigma_next: f64,
    pub stagnant: u32,
    pub streak: u32,
    pub used_level: u32,
    pub violations: BTreeMap<String, u64>,
    pub best: R4Trainer,
}
fn pair_sigma(sigma: f64, pair: usize) -> f64 {
    // Equal numbers of narrow, ordinary and broad search pairs, cycling in index order.
    (sigma * [0.2, 1.0, 2.0][pair % 3]).clamp(0.005, 0.1)
}
fn perturbed(center: &Policy, sigma: f64, epoch: u64, index: usize) -> Policy {
    let pair = index / 2;
    let sign = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
    let amplitude = sign * pair_sigma(sigma, pair);
    Policy {
        weights: center
            .weights
            .iter()
            .zip(noise(derive(epoch, NOISE, pair as u64)))
            .map(|(w, e)| w + amplitude * e)
            .collect(),
    }
}
fn gradient(cfg: Config, sigma: f64, epoch: u64, results: &[Batch]) -> Vec<f64> {
    let mut order: Vec<_> = (0..results.len()).collect();
    order.sort_by(|&a, &b| {
        results[a]
            .score
            .reward
            .total_cmp(&results[b].score.reward)
            .then(a.cmp(&b))
    });
    let n = results.len() as f64;
    let mut utility = vec![0.0; results.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len()
            && results[order[i]].score.reward.to_bits() == results[order[j]].score.reward.to_bits()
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
        let diff = (utility[2 * pair] - utility[2 * pair + 1]) / pair_sigma(sigma, pair);
        for (g, e) in grad
            .iter_mut()
            .zip(noise(derive(epoch, NOISE, pair as u64)))
        {
            *g += diff * e / n;
        }
    }
    grad
}
fn updated(center: &Policy, gradient: &[f64], lr: f64) -> Policy {
    Policy {
        weights: center
            .weights
            .iter()
            .zip(gradient)
            .map(|(w, g)| w + lr * g)
            .collect(),
    }
}
fn strict_pass(s: Score) -> bool {
    s.alive * 10 > s.budget * 9
}

pub fn generation(species: &Species, trainer: &mut R4Trainer) -> Result<R4Generation, String> {
    let settings = trainer.settings;
    settings.validate()?;
    let cfg = settings.es;
    let epoch = trainer.generation();
    let used_level = trainer.level();
    let fraction = trainer.fraction();
    let sigma = trainer.sigma;
    let noise_epoch = derive(cfg.seed, NOISE, epoch);
    let training = seeds(cfg.seed, TRAIN, epoch, settings.training_episodes);
    let center = &trainer.center;
    let results = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(cfg.population);
        for index in 0..cfg.population {
            let training = &training;
            handles.push(scope.spawn(move || {
                batch(
                    species,
                    &perturbed(center, sigma, noise_epoch, index),
                    training,
                    cfg.ticks,
                    fraction,
                )
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().map_err(|_| "R4 worker panicked".to_owned())?)
            .collect::<Result<Vec<_>, String>>()
    })?;
    let mut ticks = 0;
    let mut population = Score::default();
    let mut violations = BTreeMap::new();
    for r in &results {
        ticks += r.ticks;
        population.alive += r.score.alive;
        population.budget += r.score.budget;
        population.reward += r.score.reward;
        for (name, count) in &r.violations {
            *violations.entry(name.clone()).or_default() += count;
        }
    }
    let mut order: Vec<_> = (0..results.len()).collect();
    order.sort_by(|&a, &b| compare(results[b].score, results[a].score).then(a.cmp(&b)));
    let gradient = gradient(cfg, sigma, noise_epoch, &results);
    let mut proposals = vec![center.clone()];
    for scale in [0.25, 1.0, 2.0] {
        proposals.push(updated(center, &gradient, cfg.learning_rate * scale));
    }
    for &index in order.iter().take(settings.finalists) {
        proposals.push(perturbed(center, sigma, noise_epoch, index));
    }
    if proposals
        .iter()
        .any(|p| p.weights.iter().any(|x| !x.is_finite()))
    {
        return Err("nonfinite R4 policy".into());
    }
    // 1/4 anchor episodes, 3/4 new each generation. Every finalist and champion see the same suite.
    let anchor = settings.validation_episodes / 4;
    let mut selection = seeds(cfg.seed, ANCHOR, 0, anchor);
    selection.extend(seeds(
        cfg.seed,
        ROTATE,
        epoch,
        settings.validation_episodes - anchor,
    ));
    let incumbent = batch(species, trainer.policy(), &selection, cfg.ticks, fraction)?;
    ticks += incumbent.ticks;
    let mut best: Option<(Policy, Score)> = None;
    for proposal in proposals {
        let r = batch(species, &proposal, &selection, cfg.ticks, fraction)?;
        ticks += r.ticks;
        if best
            .as_ref()
            .is_none_or(|(_, score)| compare(r.score, *score).is_gt())
        {
            best = Some((proposal, r.score));
        }
    }
    let (explorer, explorer_score) = best.ok_or("empty R4 finalists")?;
    // A promising explorer can move even if it has not beaten the champion.
    // Champion replacement requires strict improvement on BOTH paired suites.
    let confirmation_seeds = seeds(cfg.seed, CONFIRM, epoch, settings.validation_episodes);
    let old_confirmation = batch(
        species,
        trainer.policy(),
        &confirmation_seeds,
        cfg.ticks,
        fraction,
    )?;
    let new_confirmation = batch(species, &explorer, &confirmation_seeds, cfg.ticks, fraction)?;
    ticks += old_confirmation.ticks + new_confirmation.ticks;
    let accepted = compare(explorer_score, incumbent.score).is_gt()
        && compare(new_confirmation.score, old_confirmation.score).is_gt();
    let mut next = trainer.clone();
    next.center = explorer.clone();
    let (champion, confirmation) = if accepted {
        next.state.policy = explorer;
        next.stagnant = 0;
        next.sigma = (sigma * 0.9).max(0.005);
        (explorer_score, new_confirmation.score)
    } else {
        next.stagnant += 1;
        // Broaden exploration, then restart around protected champion after 25 misses.
        if next.stagnant.is_multiple_of(5) {
            next.sigma = (sigma * 1.25).min(0.1);
        }
        if next.stagnant >= 25 {
            next.center = next.state.policy.clone();
            next.stagnant = 0;
            next.sigma = (sigma * 0.5).clamp(0.005, 0.1);
        }
        (incumbent.score, old_confirmation.score)
    };
    let holdout = batch(
        species,
        next.policy(),
        &seeds(cfg.seed, PROMOTE, epoch, settings.validation_episodes),
        cfg.ticks,
        fraction,
    )?;
    ticks += holdout.ticks;
    next.state.generation = epoch.checked_add(1).ok_or("generation overflow")?;
    // Count consecutive approvals of the same champion only.
    if accepted {
        next.streak = 0;
    }
    next.streak = if used_level < 100
        && strict_pass(champion)
        && strict_pass(confirmation)
        && strict_pass(holdout.score)
    {
        next.streak + 1
    } else {
        0
    };
    let mut best = next.clone();
    best.streak = 0;
    if next.streak >= settings.promotion_streak {
        next.state.curriculum += 10;
        next.center = next.state.policy.clone();
        next.streak = 0;
        next.stagnant = 0;
        next.sigma = settings.es.sigma.clamp(0.005, 0.1);
    }
    let stats = R4Generation {
        ticks,
        population,
        incumbent: incumbent.score,
        champion,
        confirmation,
        holdout: holdout.score,
        accepted,
        sigma_used: sigma,
        sigma_next: next.sigma,
        stagnant: next.stagnant,
        streak: next.streak,
        used_level,
        violations,
        best,
    };
    *trainer = next;
    Ok(stats)
}
