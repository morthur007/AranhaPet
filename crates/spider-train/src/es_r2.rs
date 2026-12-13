//! Deterministic, elitist OpenAI-ES with common command sequences.
//! The simulator, policy architecture and per-tick reward remain R1.
use super::{checksum, derive, noise, rollout, Config, Policy, Species, Trainer, WEIGHTS};
use std::{cmp::Ordering, collections::BTreeMap};

const TRAIN_SEEDS: u64 = 0x5232_5452;
const VALID_SEEDS: u64 = 0x5232_5641;
const PROMOTION_SEEDS: u64 = 0x5232_5052;
const NOISE_SEEDS: u64 = 0x5232_4e4f;

#[derive(Clone, Copy, Debug)]
pub struct R2Config {
    pub es: Config,
    pub training_episodes: usize,
    pub validation_episodes: usize,
    pub promotion_streak: u32,
}

impl R2Config {
    fn validate(self) -> Result<(), String> {
        self.es.validate()?;
        if !(1..=64).contains(&self.training_episodes)
            || !(1..=256).contains(&self.validation_episodes)
            || !(1..=100).contains(&self.promotion_streak)
            || self.es.ticks > 1_000_000
        {
            return Err("invalid R2 episode count, promotion streak or tick budget".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Score {
    pub alive: u64,
    pub budget: u64,
    pub reward: f64,
}

impl Score {
    #[must_use]
    pub fn survival(self) -> f64 {
        self.alive as f64 / self.budget as f64
    }

    fn compare(self, other: Self) -> Ordering {
        // Scores are compared ONLY on identical seeds, level and budget.
        self.alive
            .cmp(&other.alive)
            .then_with(|| self.reward.total_cmp(&other.reward))
    }

    #[must_use]
    pub fn at_least(self, other: Self) -> bool {
        self.budget == other.budget && !self.compare(other).is_lt()
    }
}

#[derive(Default)]
struct Batch {
    score: Score,
    ticks: u64,
    violations: BTreeMap<String, u64>,
}

fn seeds(seed: u64, domain: u64, epoch: u64, count: usize) -> Vec<u64> {
    (0..count)
        .map(|i| derive(derive(seed, domain, epoch), domain, i as u64))
        .collect()
}

fn batch(
    species: &Species,
    policy: &Policy,
    sequence_seeds: &[u64],
    ticks: u64,
    fraction: f64,
) -> Result<Batch, String> {
    let mut result = Batch::default();
    for &seed in sequence_seeds {
        let run = rollout(species, Some(policy), seed, ticks, fraction)?;
        result.score.alive += run.alive;
        result.score.budget += ticks;
        result.score.reward += run.reward;
        result.ticks += run.ticks;
        for (name, count) in run.violations {
            *result.violations.entry(name).or_default() += count;
        }
    }
    if !result.score.reward.is_finite() {
        return Err("nonfinite R2 batch reward".into());
    }
    Ok(result)
}

#[derive(Clone)]
pub struct R2Trainer {
    settings: R2Config,
    state: Trainer,
    streak: u32,
}

impl R2Trainer {
    pub fn new(settings: R2Config) -> Result<Self, String> {
        settings.validate()?;
        Ok(Self {
            state: Trainer::new(settings.es)?,
            settings,
            streak: 0,
        })
    }

    #[must_use]
    pub fn level(&self) -> u32 {
        self.state.curriculum
    }

    #[must_use]
    pub fn generation(&self) -> u64 {
        self.state.generation
    }

    #[must_use]
    pub fn policy(&self) -> &Policy {
        &self.state.policy
    }

    #[must_use]
    pub fn fraction(&self) -> f64 {
        self.state.fraction()
    }

    // Optional R1 import: compare with the zero-residual initial policy on the
    // actual R2 selection suite; do not inherit its curriculum or optimizer.
    pub fn warm_start(&mut self, species: &Species, policy: &Policy) -> Result<bool, String> {
        if self.generation() != 0 || self.streak != 0 {
            return Err("warm start is only valid before the first generation".into());
        }
        let cfg = self.settings;
        let fixed = seeds(cfg.es.seed, VALID_SEEDS, 0, cfg.validation_episodes);
        let old = batch(
            species,
            self.policy(),
            &fixed,
            cfg.es.ticks,
            self.fraction(),
        )?;
        let proposed = batch(species, policy, &fixed, cfg.es.ticks, self.fraction())?;
        if proposed.score.compare(old.score).is_gt() {
            self.state.policy = policy.clone();
            return Ok(true);
        }
        Ok(false)
    }

    // Wrap the existing exact-bit checkpoint; both checksums are verified.
    #[must_use]
    pub fn encode(&self, species: &Species, commit: &str) -> String {
        let mut body = format!(
            "spider-train-r2\ntraining_episodes={}\nvalidation_episodes={}\npromotion_streak={}\nstreak={}\n",
            self.settings.training_episodes,
            self.settings.validation_episodes,
            self.settings.promotion_streak,
            self.streak,
        );
        body.push_str(&self.state.encode(species, commit));
        let hash = checksum(body.as_bytes());
        body.push_str(&format!("r2_hash={hash:016x}\n"));
        body
    }

    pub fn decode(text: &str, species: &Species, commit: &str) -> Result<Self, String> {
        let (body, hash) = text.rsplit_once("r2_hash=").ok_or("missing R2 checksum")?;
        if hash != format!("{:016x}\n", checksum(body.as_bytes())) {
            return Err("R2 checkpoint checksum mismatch".into());
        }
        let mut lines = body.splitn(6, '\n');
        if lines.next() != Some("spider-train-r2") {
            return Err("R2 checkpoint version".into());
        }
        fn field<T: std::str::FromStr>(
            lines: &mut std::str::SplitN<'_, char>,
            name: &str,
        ) -> Result<T, String> {
            let line = lines.next().ok_or("missing R2 field")?;
            let (key, value) = line.split_once('=').ok_or("invalid R2 field")?;
            if key != name {
                return Err(format!("expected R2 field {name}"));
            }
            value
                .parse()
                .map_err(|_| format!("invalid R2 field {name}"))
        }
        let training_episodes = field(&mut lines, "training_episodes")?;
        let validation_episodes = field(&mut lines, "validation_episodes")?;
        let promotion_streak = field(&mut lines, "promotion_streak")?;
        let streak = field(&mut lines, "streak")?;
        let state = Trainer::decode(lines.next().ok_or("missing R1 payload")?, species, commit)?;
        let settings = R2Config {
            es: state.config,
            training_episodes,
            validation_episodes,
            promotion_streak,
        };
        settings.validate()?;
        if streak >= promotion_streak || (state.curriculum == 100 && streak != 0) {
            return Err("invalid R2 promotion state".into());
        }
        Ok(Self {
            settings,
            state,
            streak,
        })
    }
}

pub struct R2Generation {
    pub ticks: u64,
    pub survival: f64,
    pub mean_reward: f64,
    pub incumbent: Score,
    pub score: Score,
    pub holdout: Score,
    pub selected: &'static str,
    pub used_level: u32,
    pub streak: u32,
    pub violations: BTreeMap<String, u64>,
    // Snapshot at the EVALUATED level, never label a promoted policy as
    // validated on the new level before it is actually evaluated there.
    pub best: R2Trainer,
}

fn perturbed(center: &Policy, cfg: Config, epoch: u64, index: usize) -> Policy {
    let epsilon = noise(derive(epoch, NOISE_SEEDS, (index / 2) as u64));
    let sign = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
    Policy {
        weights: center
            .weights
            .iter()
            .zip(epsilon)
            .map(|(w, e)| w + sign * cfg.sigma * e)
            .collect(),
    }
}

fn ranked_update(center: &Policy, cfg: Config, epoch: u64, results: &[Batch]) -> Policy {
    let n = cfg.population as f64;
    let mut order: Vec<usize> = (0..results.len()).collect();
    order.sort_by(|&a, &b| {
        results[a]
            .score
            .reward
            .total_cmp(&results[b].score.reward)
            .then(a.cmp(&b))
    });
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
        for &index in &order[i..j] {
            utility[index] = rank;
        }
        i = j;
    }
    let mut grad = vec![0.0; WEIGHTS];
    for pair in 0..cfg.population / 2 {
        let diff = utility[2 * pair] - utility[2 * pair + 1];
        for (g, e) in grad
            .iter_mut()
            .zip(noise(derive(epoch, NOISE_SEEDS, pair as u64)))
        {
            *g += diff * e;
        }
    }
    let mut proposed = center.clone();
    for (w, g) in proposed.weights.iter_mut().zip(grad) {
        *w += cfg.learning_rate * g / (n * cfg.sigma);
    }
    proposed
}

fn promote(level: u32, streak: u32, required: u32, fixed: Score, holdout: Score) -> (u32, u32) {
    // Strictly greater than 90%, exact integer comparison.
    if level == 100
        || fixed.alive * 10 <= fixed.budget * 9
        || holdout.alive * 10 <= holdout.budget * 9
    {
        return (level, 0);
    }
    if streak + 1 >= required {
        (level + 10, 0)
    } else {
        (level, streak + 1)
    }
}

pub fn generation(species: &Species, trainer: &mut R2Trainer) -> Result<R2Generation, String> {
    let settings = trainer.settings;
    settings.validate()?;
    let cfg = settings.es;
    let used_level = trainer.level();
    let fraction = trainer.fraction();
    let epoch = trainer.generation();
    let noise_epoch = derive(cfg.seed, NOISE_SEEDS, epoch);
    // Common random numbers across the ENTIRE population, refreshed each gen.
    let training = seeds(cfg.seed, TRAIN_SEEDS, epoch, settings.training_episodes);
    let center = trainer.policy();
    let results = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(cfg.population);
        for index in 0..cfg.population {
            let training = &training;
            handles.push(scope.spawn(move || {
                let candidate = perturbed(center, cfg, noise_epoch, index);
                batch(species, &candidate, training, cfg.ticks, fraction)
            }));
        }
        // Join in submission order, not completion order.
        handles
            .into_iter()
            .map(|h| h.join().map_err(|_| "R2 worker panicked".to_owned())?)
            .collect::<Result<Vec<_>, String>>()
    })?;
    let mut ticks = results.iter().map(|r| r.ticks).sum::<u64>();
    let alive = results.iter().map(|r| r.score.alive).sum::<u64>();
    let budget = results.iter().map(|r| r.score.budget).sum::<u64>();
    let mean_reward = results.iter().map(|r| r.score.reward).sum::<f64>()
        / (cfg.population * settings.training_episodes) as f64;
    let mut violations = BTreeMap::new();
    for result in &results {
        for (name, count) in &result.violations {
            *violations.entry(name.clone()).or_default() += count;
        }
    }
    // Validate both the ES mean update and the best sampled policy against
    // the incumbent on a FIXED, disjoint suite. Never accept a regression.
    let fixed = seeds(cfg.seed, VALID_SEEDS, 0, settings.validation_episodes);
    let incumbent = batch(species, center, &fixed, cfg.ticks, fraction)?;
    ticks += incumbent.ticks;
    let mut score = incumbent.score;
    let mut champion = center.clone();
    let mut selected = "incumbent";
    let proposal = ranked_update(center, cfg, noise_epoch, &results);
    if proposal.weights.iter().any(|w| !w.is_finite()) {
        return Err("nonfinite R2 update".into());
    }
    let sampled_index = (0..results.len())
        .max_by(|&a, &b| {
            results[a]
                .score
                .reward
                .total_cmp(&results[b].score.reward)
                .then(b.cmp(&a))
        })
        .ok_or("empty R2 population")?;
    let sampled = perturbed(center, cfg, noise_epoch, sampled_index);
    for (label, candidate) in [("es_mean", proposal), ("sampled", sampled)] {
        let result = batch(species, &candidate, &fixed, cfg.ticks, fraction)?;
        ticks += result.ticks;
        if result.score.compare(score).is_gt() {
            champion = candidate;
            score = result.score;
            selected = label;
        }
    }
    // Promotion never uses training seeds or the fixed selection suite alone.
    // Fresh, reproducible holdout batch at each generation, not optimized.
    let promotion = seeds(
        cfg.seed,
        PROMOTION_SEEDS,
        epoch,
        settings.validation_episodes,
    );
    let holdout = batch(species, &champion, &promotion, cfg.ticks, fraction)?;
    ticks += holdout.ticks;
    let (next_level, next_streak) = promote(
        used_level,
        trainer.streak,
        settings.promotion_streak,
        score,
        holdout.score,
    );
    let mut next = trainer.clone();
    next.state.policy = champion;
    next.state.generation = epoch.checked_add(1).ok_or("generation overflow")?;
    let mut best = next.clone();
    best.streak = 0;
    next.state.curriculum = next_level;
    next.streak = next_streak;
    *trainer = next;
    Ok(R2Generation {
        ticks,
        survival: alive as f64 / budget as f64,
        mean_reward,
        incumbent: incumbent.score,
        score,
        holdout: holdout.score,
        selected,
        used_level,
        streak: next_streak,
        violations,
        best,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(alive: u64) -> Score {
        Score {
            alive,
            budget: 100,
            reward: alive as f64,
        }
    }

    #[test]
    fn promotion_requires_five_consecutive_strict_passes() {
        let mut level = 30;
        let mut streak = 0;
        for _ in 0..4 {
            (level, streak) = promote(level, streak, 5, score(100), score(91));
        }
        assert_eq!((level, streak), (30, 4));
        assert_eq!(promote(level, streak, 5, score(100), score(90)), (30, 0));
        assert_eq!(promote(level, streak, 5, score(90), score(100)), (30, 0));
        assert_eq!(promote(level, streak, 5, score(91), score(91)), (40, 0));
        assert_eq!(promote(100, 0, 5, score(100), score(100)), (100, 0));
    }

    #[test]
    fn seed_sets_are_disjoint_and_fixed_suite_is_reproducible() {
        let fixed = seeds(123, VALID_SEEDS, 0, 32);
        assert_eq!(fixed, seeds(123, VALID_SEEDS, 0, 32));
        let mut all = std::collections::BTreeSet::new();
        for seed in fixed
            .into_iter()
            .chain(seeds(123, TRAIN_SEEDS, 0, 4))
            .chain(seeds(123, TRAIN_SEEDS, 1, 4))
            .chain(seeds(123, PROMOTION_SEEDS, 0, 32))
            .chain(seeds(123, PROMOTION_SEEDS, 1, 32))
        {
            assert!(all.insert(seed));
        }
    }

    #[test]
    fn survival_has_priority_over_reward_and_ties_keep_incumbent() {
        let a = Score {
            alive: 91,
            budget: 100,
            reward: 70.0,
        };
        let b = Score {
            alive: 90,
            budget: 100,
            reward: 89.0,
        };
        assert!(a.at_least(b));
        assert!(!b.at_least(a));
        assert!(!a.compare(a).is_gt());
    }
}
