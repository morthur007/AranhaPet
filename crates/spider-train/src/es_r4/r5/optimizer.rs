//! Deterministic parallel ES with paired maximin admission across all acquired strata.
use super::{checksum, derive, rollout, Episode, Model, Policy, ResultRow, Rng, WEIGHTS};
use std::{
    cmp::Ordering,
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering as AtomicOrdering},
};

pub mod r51;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub seed: u64,
    pub population: usize,
    pub episodes: usize,
    pub validation: usize,
    pub finalists: usize,
    pub seconds: u64,
    pub sigma: f64,
    pub learning_rate: f64,
    pub threshold: f64,
    pub promotion: u32,
    pub stall_limit: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            seed: 123,
            population: 32,
            episodes: 16,
            validation: 8,
            finalists: 8,
            seconds: 20,
            sigma: 0.02,
            learning_rate: 0.01,
            threshold: 0.95,
            promotion: 3,
            stall_limit: 150,
        }
    }
}
impl Settings {
    fn validate(self) -> Result<(), String> {
        if !(2..=256).contains(&self.population)
            || !self.population.is_multiple_of(2)
            || !(4..=256).contains(&self.episodes)
            || !self.episodes.is_multiple_of(4)
            || !(4..=64).contains(&self.validation)
            || !self.validation.is_multiple_of(2)
            || !(1..=self.population).contains(&self.finalists)
            || !(2..=120).contains(&self.seconds)
            || !(0.001..=0.1).contains(&self.sigma)
            || !(0.0001..=0.1).contains(&self.learning_rate)
            || !(0.95..=1.0).contains(&self.threshold)
            || !(3..=100).contains(&self.promotion)
            || self.stall_limit < 25
        {
            return Err("invalid R5 settings".into());
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct Trainer {
    settings: Settings,
    champion: Policy,
    center: Policy,
    generation: u64,
    frontier: usize,
    streak: u32,
    stagnant: u32,
    sigma: f64,
    finished: bool,
}
impl Trainer {
    pub fn new(settings: Settings, policy: Policy) -> Result<Self, String> {
        settings.validate()?;
        Ok(Self {
            settings,
            center: policy.clone(),
            champion: policy,
            generation: 0,
            frontier: 0,
            streak: 0,
            stagnant: 0,
            sigma: settings.sigma,
            finished: false,
        })
    }
    pub fn policy(&self) -> &Policy {
        &self.champion
    }
    pub fn frontier(&self) -> usize {
        self.frontier
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn finished(&self) -> bool {
        self.finished
    }
    pub fn stalled(&self) -> bool {
        self.stagnant >= self.settings.stall_limit
    }
    pub fn encode(&self, model: &Model, commit: &str) -> String {
        let s = self.settings;
        let mut body=format!("spider-train-r5-196-34-v1\ncommit={commit}\nspecies={}\nv_ref={:016x}\nomega_ref={:016x}\nseed={}\npopulation={}\nepisodes={}\nvalidation={}\nfinalists={}\nseconds={}\ninitial_sigma={:016x}\nlr={:016x}\nthreshold={:016x}\npromotion={}\nstall_limit={}\ngeneration={}\nfrontier={}\nstreak={}\nstagnant={}\nsigma={:016x}\nfinished={}\nweights={}\n",model.name(),model.species.legacy.v_ref.to_bits(),model.species.legacy.omega_ref.to_bits(),s.seed,s.population,s.episodes,s.validation,s.finalists,s.seconds,s.sigma.to_bits(),s.learning_rate.to_bits(),s.threshold.to_bits(),s.promotion,s.stall_limit,self.generation,self.frontier,self.streak,self.stagnant,self.sigma.to_bits(),self.finished,WEIGHTS);
        use std::fmt::Write as _;
        for w in self.champion.weights.iter().chain(&self.center.weights) {
            let _ = writeln!(body, "{:016x}", w.to_bits());
        }
        format!("{body}hash={:016x}\n", checksum(body.as_bytes()))
    }
    pub fn decode(text: &str, model: &Model, commit: &str) -> Result<Self, String> {
        let (body, hash) = text.rsplit_once("hash=").ok_or("missing R5 hash")?;
        if hash != format!("{:016x}\n", checksum(body.as_bytes())) {
            return Err("R5 checksum mismatch".into());
        }
        let mut l = body.lines();
        if l.next() != Some("spider-train-r5-196-34-v1") {
            return Err("R5 version mismatch".into());
        }
        fn field<'a>(l: &mut std::str::Lines<'a>, name: &str) -> Result<&'a str, String> {
            let (k, v) = l
                .next()
                .and_then(|x| x.split_once('='))
                .ok_or("missing R5 field")?;
            if k != name {
                return Err(format!("expected {name}"));
            }
            Ok(v)
        }
        fn number<T: std::str::FromStr>(
            l: &mut std::str::Lines<'_>,
            name: &str,
        ) -> Result<T, String> {
            field(l, name)?
                .parse()
                .map_err(|_| format!("invalid {name}"))
        }
        fn hex(s: &str) -> Result<f64, String> {
            u64::from_str_radix(s, 16)
                .map(f64::from_bits)
                .map_err(|e| e.to_string())
        }
        if field(&mut l, "commit")? != commit
            || field(&mut l, "species")? != model.name()
            || hex(field(&mut l, "v_ref")?)?.to_bits() != model.species.legacy.v_ref.to_bits()
            || hex(field(&mut l, "omega_ref")?)?.to_bits()
                != model.species.legacy.omega_ref.to_bits()
        {
            return Err("R5 identity mismatch".into());
        }
        let settings = Settings {
            seed: number(&mut l, "seed")?,
            population: number(&mut l, "population")?,
            episodes: number(&mut l, "episodes")?,
            validation: number(&mut l, "validation")?,
            finalists: number(&mut l, "finalists")?,
            seconds: number(&mut l, "seconds")?,
            sigma: hex(field(&mut l, "initial_sigma")?)?,
            learning_rate: hex(field(&mut l, "lr")?)?,
            threshold: hex(field(&mut l, "threshold")?)?,
            promotion: number(&mut l, "promotion")?,
            stall_limit: number(&mut l, "stall_limit")?,
        };
        settings.validate()?;
        let generation = number(&mut l, "generation")?;
        let frontier = number(&mut l, "frontier")?;
        let streak = number(&mut l, "streak")?;
        let stagnant = number(&mut l, "stagnant")?;
        let sigma = hex(field(&mut l, "sigma")?)?;
        let finished = number(&mut l, "finished")?;
        if frontier >= model.levels.len()
            || streak >= settings.promotion
            || !(0.001..=0.1).contains(&sigma)
            || number::<usize>(&mut l, "weights")? != WEIGHTS
        {
            return Err("invalid R5 state".into());
        }
        let w = l.map(hex).collect::<Result<Vec<_>, _>>()?;
        if w.len() != 2 * WEIGHTS || w.iter().any(|x| !x.is_finite()) {
            return Err("invalid R5 weights".into());
        }
        Ok(Self {
            settings,
            champion: Policy {
                weights: w[..WEIGHTS].to_vec(),
            },
            center: Policy {
                weights: w[WEIGHTS..].to_vec(),
            },
            generation,
            frontier,
            streak,
            stagnant,
            sigma,
            finished,
        })
    }
}
#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub alive: u64,
    pub budget: u64,
    pub reward: f64,
    pub episodes: u64,
    pub complete: u64,
    pub fast: u64,
    pub fast_budget: u64,
    pub speed_sum: f64,
    pub speed_max: f64,
}
impl Cell {
    pub fn survival(&self) -> f64 {
        self.alive as f64 / self.budget.max(1) as f64
    }
    pub fn mean_bl_s(&self) -> f64 {
        self.speed_sum / self.alive.max(1) as f64
    }
    pub fn speed(&self) -> f64 {
        if self.fast_budget == 0 {
            1.0
        } else {
            self.fast as f64 / self.fast_budget as f64
        }
    }
}
#[derive(Clone, Debug)]
pub struct SuiteScore {
    pub cells: Vec<Cell>,
    pub ticks: u64,
    pub violations: BTreeMap<String, u64>,
}
impl SuiteScore {
    pub fn worst(&self) -> f64 {
        self.cells
            .iter()
            .filter(|c| c.episodes > 0)
            .map(Cell::survival)
            .fold(1.0, f64::min)
    }
    pub fn mean(&self) -> f64 {
        let mut n = 0;
        let mut sum = 0.0;
        for c in &self.cells {
            if c.episodes > 0 {
                sum += c.survival();
                n += 1;
            }
        }
        sum / f64::from(n.max(1))
    }
    pub fn reward(&self) -> f64 {
        let n: u64 = self.cells.iter().map(|c| c.episodes).sum();
        self.cells.iter().map(|c| c.reward).sum::<f64>() / n.max(1) as f64
    }
    fn cmp(&self, b: &Self) -> Ordering {
        self.worst()
            .total_cmp(&b.worst())
            .then_with(|| self.mean().total_cmp(&b.mean()))
            .then_with(|| self.reward().total_cmp(&b.reward()))
    }
    fn passes(&self, threshold: f64) -> bool {
        self.cells
            .iter()
            .all(|c| c.episodes > 0 && c.survival() >= threshold && c.speed() >= 0.90)
    }
    pub fn min_speed(&self) -> f64 {
        self.cells.iter().map(Cell::speed).fold(1.0, f64::min)
    }
}
fn workers() -> usize {
    std::env::var("SPIDER_TRAIN_THREADS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
        .min(256)
}
fn parallel<T: Send, F: Fn(usize) -> Result<T, String> + Sync>(
    count: usize,
    n: usize,
    f: F,
) -> Result<Vec<T>, String> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let cursor = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..n.min(count).max(1) {
            let f = &f;
            let cursor = &cursor;
            handles.push(scope.spawn(move || {
                let mut out = Vec::new();
                loop {
                    let i = cursor.fetch_add(1, AtomicOrdering::Relaxed);
                    if i >= count {
                        break;
                    }
                    out.push((i, f(i)));
                }
                out
            }));
        }
        let mut all = Vec::with_capacity(count);
        for h in handles {
            all.extend(h.join().map_err(|_| "R5 worker panic")?);
        }
        all.sort_by_key(|(i, _)| *i);
        all.into_iter().map(|(_, x)| x).collect()
    })
}
fn train_seeds(s: Settings, frontier: usize, epoch: u64) -> Vec<Episode> {
    let root = derive(s.seed, 0x52355452, epoch);
    let mut rng = Rng(root);
    let mut out = Vec::with_capacity(s.episodes);
    for i in 0..s.episodes {
        let pair = i / 2;
        let level = if !i.is_multiple_of(2) {
            out.last().map_or(frontier, |e: &Episode| e.level)
        } else if frontier == 0 || pair < s.episodes / 4 {
            frontier
        } else {
            (rng.next() as usize) % frontier
        };
        out.push(Episode {
            level,
            suspension: !i.is_multiple_of(2),
            seed: derive(root, 0x4550, pair as u64),
        });
    }
    out
}
fn validation_seeds(
    seed: u64,
    domain: u64,
    epoch: u64,
    frontier: usize,
    n: usize,
    anchor: bool,
) -> Vec<Episode> {
    let mut out = Vec::new();
    for level in 0..=frontier {
        for suspension in [false, true] {
            for i in 0..n {
                let e = if anchor && i < n / 2 { 0 } else { epoch + 1 };
                let base = derive(seed, domain, e);
                out.push(Episode {
                    level,
                    suspension,
                    seed: derive(base, level as u64 + 1, i as u64),
                });
            }
        }
    }
    out
}
fn reduce(rows: impl IntoIterator<Item = (Episode, ResultRow)>, frontier: usize) -> SuiteScore {
    let mut b = SuiteScore {
        cells: vec![Cell::default(); 2 * (frontier + 1)],
        ticks: 0,
        violations: BTreeMap::new(),
    };
    for (e, r) in rows {
        let c = &mut b.cells[e.level * 2 + e.suspension as usize];
        c.alive += r.alive;
        c.budget += r.budget;
        c.reward += r.reward / r.budget as f64;
        c.episodes += 1;
        c.complete += u64::from(r.alive == r.budget);
        c.fast += r.fast;
        c.fast_budget += r.fast_budget;
        c.speed_sum += r.speed_sum;
        c.speed_max = c.speed_max.max(r.speed_max);
        b.ticks += r.ticks;
        for (name, n) in r.violations {
            *b.violations.entry(name).or_default() += n;
        }
    }
    b
}
fn batches(
    model: &Model,
    policies: &[&Policy],
    episodes: &[Episode],
    frontier: usize,
    seconds: u64,
    n: usize,
) -> Result<Vec<SuiteScore>, String> {
    let m = episodes.len();
    let rows = parallel(policies.len() * m, n, |i| {
        rollout(model, Some(policies[i / m]), episodes[i % m], seconds)
    })?;
    let mut iter = rows.into_iter();
    Ok((0..policies.len())
        .map(|_| {
            reduce(
                episodes.iter().copied().zip(iter.by_ref().take(m)),
                frontier,
            )
        })
        .collect())
}
fn noise(epoch: u64, pair: usize) -> Vec<f64> {
    let mut rng = Rng(derive(epoch, 0x52354e4f, pair as u64));
    (0..WEIGHTS).map(|_| rng.normal()).collect()
}
fn amplitude(sigma: f64, pair: usize) -> f64 {
    (sigma * [0.2, 1.0, 2.0][pair % 3]).clamp(0.001, 0.1)
}
fn perturb(center: &Policy, sigma: f64, epoch: u64, index: usize) -> Policy {
    let a = amplitude(sigma, index / 2) * if index.is_multiple_of(2) { 1.0 } else { -1.0 };
    Policy {
        weights: center
            .weights
            .iter()
            .zip(noise(epoch, index / 2))
            .map(|(w, e)| w + a * e)
            .collect(),
    }
}
#[derive(Clone)]
pub struct Generation {
    pub used: usize,
    pub selection: SuiteScore,
    pub confirmation: SuiteScore,
    pub archive: SuiteScore,
    pub holdout: SuiteScore,
    pub population_mean: f64,
    pub accepted: bool,
    pub ticks: u64,
    pub sigma: f64,
    pub streak: u32,
    pub stagnant: u32,
    pub best: Trainer,
}
pub fn generation(model: &Model, t: &mut Trainer) -> Result<Generation, String> {
    generation_workers(model, t, workers())
}
fn generation_workers(model: &Model, t: &mut Trainer, n: usize) -> Result<Generation, String> {
    if t.finished || t.stalled() {
        return Err("R5 training is terminal".into());
    }
    let s = t.settings;
    let used = t.frontier;
    let epoch = t.generation;
    let noise_epoch = derive(s.seed, 0x4e4f4953, epoch);
    let training = train_seeds(s, used, epoch);
    let population: Vec<_> = (0..s.population)
        .map(|i| perturb(&t.center, t.sigma, noise_epoch, i))
        .collect();
    let refs: Vec<_> = population.iter().collect();
    let pop = batches(model, &refs, &training, used, s.seconds, n)?;
    let mut ticks = pop.iter().map(|r| r.ticks).sum::<u64>();
    let population_mean = pop.iter().map(SuiteScore::mean).sum::<f64>() / s.population as f64;
    // Rank utilities from the shared mixture. Finalist selection and admission use maximin.
    let mut order: Vec<_> = (0..s.population).collect();
    order.sort_by(|&a, &b| pop[a].cmp(&pop[b]).then(a.cmp(&b)));
    let mut u = vec![0.0; s.population];
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len() && pop[order[i]].cmp(&pop[order[j]]).is_eq() {
            j += 1;
        }
        let rank = (i + j - 1) as f64 * 0.5 / (s.population - 1) as f64 - 0.5;
        for &k in &order[i..j] {
            u[k] = rank;
        }
        i = j;
    }
    let mut grad = vec![0.0; WEIGHTS];
    for pair in 0..s.population / 2 {
        let d = (u[2 * pair] - u[2 * pair + 1]) / amplitude(t.sigma, pair) / s.population as f64;
        for (g, e) in grad.iter_mut().zip(noise(noise_epoch, pair)) {
            *g += d * e;
        }
    }
    let mut proposals = vec![t.champion.clone(), t.center.clone()];
    for scale in [0.25, 1.0, 2.0] {
        proposals.push(Policy {
            weights: t
                .center
                .weights
                .iter()
                .zip(&grad)
                .map(|(w, g)| w + s.learning_rate * scale * g)
                .collect(),
        });
    }
    for &i in order.iter().rev().take(s.finalists) {
        proposals.push(population[i].clone());
    }
    if proposals
        .iter()
        .any(|p| p.weights.iter().any(|w| !w.is_finite()))
    {
        return Err("nonfinite R5 proposal".into());
    }
    let selection = validation_seeds(s.seed, 0x53454c45, epoch, used, s.validation, true);
    let refs: Vec<_> = proposals.iter().collect();
    let scores = batches(model, &refs, &selection, used, s.seconds, n)?;
    ticks += scores.iter().map(|r| r.ticks).sum::<u64>();
    let explorer = (1..proposals.len()).fold(1, |best, i| {
        if scores[i].cmp(&scores[best]).is_gt() {
            i
        } else {
            best
        }
    });
    let confirm = validation_seeds(s.seed, 0x434f4e46, epoch, used, s.validation, false);
    let confirmation = batches(
        model,
        &[&proposals[0], &proposals[explorer]],
        &confirm,
        used,
        s.seconds,
        n,
    )?;
    ticks += confirmation.iter().map(|r| r.ticks).sum::<u64>();
    // Fixed archive suite is a monotone guard, not the only selection objective.
    // It is disjoint from training, rotating selection, confirmation and promotion.
    let archive_seeds = validation_seeds(s.seed, 0x41524348, 0, used, s.validation, false);
    let archive = batches(
        model,
        &[&proposals[0], &proposals[explorer]],
        &archive_seeds,
        used,
        s.seconds,
        n,
    )?;
    ticks += archive.iter().map(|r| r.ticks).sum::<u64>();
    let accepted = scores[explorer].cmp(&scores[0]).is_gt()
        && confirmation[1].cmp(&confirmation[0]).is_gt()
        && !archive[1].cmp(&archive[0]).is_lt();
    let selected = if accepted { explorer } else { 0 };
    let mut next = t.clone();
    next.center = proposals[explorer].clone();
    if accepted {
        next.champion = proposals[explorer].clone();
        next.stagnant = 0;
        next.streak = 0;
        next.sigma = (t.sigma * 0.9).max(0.001);
    } else {
        next.stagnant += 1;
        if next.stagnant.is_multiple_of(5) {
            next.sigma = if scores[0].worst() >= s.threshold {
                (t.sigma * 0.8).max(0.001)
            } else {
                (t.sigma * 1.25).min(0.1)
            };
        }
        if next.stagnant.is_multiple_of(25) {
            next.center = next.champion.clone();
            next.sigma = (next.sigma * 0.5).max(0.001);
        }
    }
    let hold = validation_seeds(s.seed, 0x484f4c44, epoch, used, s.validation, false);
    let holdout = batches(model, &[&next.champion], &hold, used, s.seconds, n)?.remove(0);
    ticks += holdout.ticks;
    let chosen = scores[selected].clone();
    let confirmed = confirmation[accepted as usize].clone();
    let archived = archive[accepted as usize].clone();
    if chosen.passes(s.threshold)
        && confirmed.passes(s.threshold)
        && archived.passes(s.threshold)
        && holdout.passes(s.threshold)
    {
        next.streak += 1;
    } else {
        next.streak = 0;
    }
    next.generation += 1;
    let mut best = next.clone();
    best.streak = 0;
    let streak = next.streak;
    if next.streak >= s.promotion {
        next.streak = 0;
        if used + 1 == model.levels.len() {
            next.finished = true;
            best.finished = true;
        } else {
            next.frontier += 1;
            next.center = next.champion.clone();
            next.stagnant = 0;
            next.sigma = s.sigma;
        }
    }
    let result = Generation {
        used,
        selection: chosen,
        confirmation: confirmed,
        archive: archived,
        holdout,
        population_mean,
        accepted,
        ticks,
        sigma: next.sigma,
        streak,
        stagnant: next.stagnant,
        best,
    };
    *t = next;
    Ok(result)
}
/// Independent paired zero-policy comparison across every acquired level.
pub fn evaluate(
    model: &Model,
    policy: &Policy,
    frontier: usize,
    seed: u64,
    episodes: usize,
    seconds: u64,
) -> Result<(SuiteScore, SuiteScore), String> {
    if frontier >= model.levels.len()
        || !(1..=4096).contains(&episodes)
        || !(2..=120).contains(&seconds)
    {
        return Err("invalid eval bounds".into());
    }
    let e = validation_seeds(seed, 0x4556414c, 0, frontier, episodes, false);
    let rows = parallel(2 * e.len(), workers(), |i| {
        rollout(
            model,
            if i < e.len() { None } else { Some(policy) },
            e[i % e.len()],
            seconds,
        )
    })?;
    let mut iter = rows.into_iter();
    let baseline = reduce(e.iter().copied().zip(iter.by_ref().take(e.len())), frontier);
    let policy = reduce(e.iter().copied().zip(iter), frontier);
    Ok((baseline, policy))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn balanced_mixture() {
        let s = Settings::default();
        for f in 0..11 {
            let e = train_seeds(s, f, 42);
            assert_eq!(e.len(), s.episodes);
            assert_eq!(e.iter().filter(|x| x.suspension).count(), s.episodes / 2);
            assert_eq!(
                e.iter().filter(|x| x.level == f).count(),
                if f == 0 { s.episodes } else { s.episodes / 2 }
            );
            for p in e.as_chunks::<2>().0 {
                assert_eq!(p[0].level, p[1].level);
                assert_eq!(p[0].seed, p[1].seed);
            }
        }
    }
    #[test]
    fn ordered_reduction() {
        let a = parallel(100, 1, |i| Ok(i * i)).unwrap();
        let b = parallel(100, 4, |i| Ok(i * i)).unwrap();
        assert_eq!(a, b);
    }
    #[test]
    fn maximin() {
        let cell = |a| Cell {
            alive: a,
            budget: 100,
            episodes: 1,
            ..Cell::default()
        };
        let suite = |a, b| SuiteScore {
            cells: vec![cell(a), cell(b)],
            ticks: 0,
            violations: BTreeMap::new(),
        };
        assert!(suite(95, 95).cmp(&suite(94, 100)).is_gt());
        assert!(suite(95, 95).passes(0.95));
        assert!(!suite(94, 100).passes(0.95));
    }
}
