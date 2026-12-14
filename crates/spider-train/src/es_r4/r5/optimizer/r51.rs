//! R5.1: per-level authority, baseline-paired admission. The R5 simulator,
//! normalizers, reward, hard gates and original checkpoint codec are unchanged.
use super::super::{Trial, ACTION};
use super::{
    amplitude, checksum, derive, noise, parallel, perturb, reduce, rollout, train_seeds,
    validation_seeds, workers, Episode, Model, Policy, ResultRow, SuiteScore, Trainer, WEIGHTS,
};
use spider_core::{
    geometry::{convex_hull, point_in_convex_polygon, point_segment_distance},
    vec3::Vec3,
    Vec2,
};
use std::{cmp::Ordering, io::Write};

const LEVELS: usize = 11;
const WIDTH: usize = 5;
type Authority = [f64; WIDTH];
const ZERO: Authority = [0.0; WIDTH];
const FULL: Authority = [1.0; WIDTH];
const SMALL: Authority = [0.125, 0.125, 0.125, 0.125, 0.0];
const MAGIC: &str = "spider-train-r51-v1";

fn disabled(a: Authority) -> bool {
    a.iter().all(|x| *x == 0.0)
}
fn scaled(mut action: [f64; ACTION], authority: Authority) -> [f64; ACTION] {
    for (i, x) in action[..32].iter_mut().enumerate() {
        *x *= authority[i % 4];
    }
    // Early start is a discrete event. Multiplication alone would preserve its sign.
    // Keep ordering between the two outputs; alpha=0 disables, alpha=1 is exact R5.
    if authority[4] < 1.0 {
        for x in &mut action[32..] {
            if authority[4] == 0.0 || *x <= 1.0 - authority[4] {
                *x = 0.0;
            }
        }
    }
    action
}
#[derive(Clone)]
struct Candidate {
    policy: Policy,
    authority: [Authority; LEVELS],
}
impl Candidate {
    fn action(&self, trial: &Trial<'_>) -> Result<[f64; ACTION], String> {
        let a = self.authority[trial.episode.level];
        if disabled(a) {
            return Ok([0.0; ACTION]);
        }
        Ok(scaled(self.policy.action(&trial.observation()?), a))
    }
}
fn simulate<'a>(
    model: &'a Model,
    c: &Candidate,
    e: Episode,
    seconds: u64,
) -> Result<Trial<'a>, String> {
    let mut t = Trial::new(model, e, seconds)?;
    while !t.inner.done() {
        t.prepare_command();
        let a = c.action(&t)?;
        t.step(&a)?;
    }
    Ok(t)
}
fn run(model: &Model, c: &Candidate, e: Episode, seconds: u64) -> Result<ResultRow, String> {
    if disabled(c.authority[e.level]) {
        return rollout(model, None, e, seconds);
    }
    let t = simulate(model, c, e, seconds)?;
    let o = t.inner.outcome();
    Ok(ResultRow {
        ticks: o.ticks,
        alive: o.alive,
        budget: t.inner.env.budget,
        reward: o.reward,
        fast: t.fast,
        fast_budget: t.fast_budget,
        speed_sum: t.speed_sum,
        speed_max: t.speed_max,
        violations: o.violations,
    })
}

fn batch(
    model: &Model,
    candidates: &[&Candidate],
    episodes: &[Episode],
    frontier: usize,
    seconds: u64,
    n: usize,
) -> Result<Vec<SuiteScore>, String> {
    let m = episodes.len();
    let rows = parallel(candidates.len() * m, n, |i| {
        run(model, candidates[i / m], episodes[i % m], seconds)
    })?;
    let mut iter = rows.into_iter();
    Ok((0..candidates.len())
        .map(|_| {
            reduce(
                episodes.iter().copied().zip(iter.by_ref().take(m)),
                frontier,
            )
        })
        .collect())
}

#[derive(Clone)]
pub struct R51 {
    base: Trainer,
    authority: [Authority; LEVELS],
}
impl R51 {
    /// Import without mutating the original file or any neural weight.
    /// Previously acquired A5 strata must be requalified with the new authority rules.
    pub fn import(text: &str, model: &Model, commit: &str) -> Result<Self, String> {
        let mut base = Trainer::decode(text, model, commit)?;
        base.frontier = base.frontier.min(1);
        base.center = base.champion.clone();
        base.finished = false;
        base.streak = 0;
        base.stagnant = 0;
        base.sigma = base.settings.sigma;
        let mut authority = [ZERO; LEVELS];
        authority[0] = FULL;
        Ok(Self { base, authority })
    }
    pub fn generation(&self) -> u64 {
        self.base.generation
    }
    pub fn frontier(&self) -> usize {
        self.base.frontier
    }
    pub fn finished(&self) -> bool {
        self.base.finished()
    }
    pub fn stalled(&self) -> bool {
        self.base.stalled() && self.base.streak == 0
    }
    pub fn authority(&self) -> &[[f64; WIDTH]; LEVELS] {
        &self.authority
    }
    fn candidate(&self) -> Candidate {
        Candidate {
            policy: self.base.champion.clone(),
            authority: self.authority,
        }
    }
    pub fn encode(&self, model: &Model, commit: &str) -> String {
        let mut body = format!("{MAGIC}\ncommit={commit}\n");
        for row in self.authority {
            for x in row {
                let _ =
                    std::fmt::Write::write_fmt(&mut body, format_args!("{:016x}\n", x.to_bits()));
            }
        }
        body.push_str("inner\n");
        body.push_str(&self.base.encode(model, commit));
        format!("{body}r51_hash={:016x}\n", checksum(body.as_bytes()))
    }
    pub fn decode(text: &str, model: &Model, commit: &str) -> Result<Self, String> {
        let (body, hash) = text
            .rsplit_once("r51_hash=")
            .ok_or("missing R5.1 checksum")?;
        if hash != format!("{:016x}\n", checksum(body.as_bytes())) {
            return Err("R5.1 checksum mismatch".into());
        }
        let (header, inner) = body
            .split_once("\ninner\n")
            .ok_or("missing inner R5 state")?;
        let mut lines = header.lines();
        if lines.next() != Some(MAGIC)
            || lines.next().and_then(|l| l.strip_prefix("commit=")) != Some(commit)
        {
            return Err("R5.1 version/commit mismatch".into());
        }
        let mut authority = [ZERO; LEVELS];
        for row in &mut authority {
            for x in row {
                *x = f64::from_bits(
                    u64::from_str_radix(lines.next().ok_or("missing authority")?, 16)
                        .map_err(|e| e.to_string())?,
                );
                if !(0.0..=1.0).contains(x) {
                    return Err("invalid authority".into());
                }
            }
        }
        if lines.next().is_some() || authority[0] != FULL {
            return Err("invalid authority header/legacy row".into());
        }
        let base = Trainer::decode(inner, model, commit)?;
        if model.levels.len() != LEVELS
            || authority[base.frontier + 1..].iter().any(|a| !disabled(*a))
        {
            return Err("invalid unopened authority".into());
        }
        Ok(Self { base, authority })
    }
}

// Comparison is paired on the same stratum/seed list. No claims about unobserved seeds.
fn guard(score: &SuiteScore, baseline: &SuiteScore) -> bool {
    score.cells.len() == baseline.cells.len()
        && score.cells.iter().zip(&baseline.cells).all(|(a, b)| {
            a.episodes > 0
                && a.episodes == b.episodes
                && a.budget == b.budget
                && a.alive >= b.alive
                && a.speed() + 1e-12 >= b.speed()
        })
}
fn retained(candidate: &SuiteScore, old: &SuiteScore, frontier: usize, threshold: f64) -> bool {
    candidate
        .cells
        .iter()
        .zip(&old.cells)
        .take(frontier * 2)
        .all(|(a, b)| {
            (b.survival() < threshold || a.survival() >= threshold)
                && (b.speed() < 0.90 || a.speed() >= 0.90)
        })
}
fn effort(c: &Candidate, frontier: usize) -> f64 {
    c.authority[..=frontier].iter().flatten().sum()
}
fn rank(
    a: &SuiteScore,
    ca: &Candidate,
    b: &SuiteScore,
    cb: &Candidate,
    baseline: &SuiteScore,
    frontier: usize,
) -> Ordering {
    guard(a, baseline)
        .cmp(&guard(b, baseline))
        .then_with(|| a.cmp(b))
        .then_with(|| effort(cb, frontier).total_cmp(&effort(ca, frontier)))
}
fn approved(
    candidate: &SuiteScore,
    old: &SuiteScore,
    baseline: &SuiteScore,
    frontier: usize,
    threshold: f64,
) -> bool {
    guard(candidate, baseline) && retained(candidate, old, frontier, threshold)
}
fn qualified(score: &SuiteScore, baseline: &SuiteScore, threshold: f64) -> bool {
    guard(score, baseline) && score.passes(threshold)
}
fn authority_proposals(old: &Candidate, frontier: usize) -> Vec<Candidate> {
    let mut rows = vec![
        ZERO,
        FULL,
        SMALL,
        [0.25, 0.25, 0.25, 0.25, 0.0],
        [0.5, 0.5, 0.5, 0.5, 0.0],
        [0.75, 0.75, 0.75, 0.75, 0.0],
    ];
    let current = old.authority[frontier];
    for k in 0..WIDTH {
        for delta in [-0.25, 0.25] {
            let mut a = current;
            a[k] = (a[k] + delta).clamp(0.0, 1.0);
            rows.push(a);
        }
        let mut a = ZERO;
        a[k] = if k == 4 { 1.0 } else { 0.25 };
        rows.push(a);
    }
    let mut unique = vec![current];
    rows.into_iter()
        .filter_map(|row| {
            if unique.contains(&row) {
                return None;
            }
            unique.push(row);
            let mut c = old.clone();
            c.authority[frontier] = row;
            Some(c)
        })
        .collect()
}

pub struct Generation {
    pub used: usize,
    pub ticks: u64,
    pub stage: &'static str,
    pub accepted: bool,
    pub selection: SuiteScore,
    pub confirmation: SuiteScore,
    pub archive: SuiteScore,
    pub holdout: SuiteScore,
    pub baseline_holdout: SuiteScore,
    pub streak: u32,
    pub sigma: f64,
    pub stagnant: u32,
    pub best: R51,
}

// A selection and two independent admission suites. Every suite also contains
// the no-residual baseline. Holdout is never used to select a proposal.
struct Admission {
    episodes: Vec<Episode>,
    baseline: SuiteScore,
    incumbent: SuiteScore,
}
impl Admission {
    #[allow(clippy::too_many_arguments)]
    fn new(
        model: &Model,
        old: &Candidate,
        zero: &Candidate,
        episodes: Vec<Episode>,
        f: usize,
        seconds: u64,
        n: usize,
        ticks: &mut u64,
    ) -> Result<Self, String> {
        let mut scores = batch(model, &[zero, old], &episodes, f, seconds, n)?;
        *ticks += scores.iter().map(|s| s.ticks).sum::<u64>();
        let incumbent = scores.pop().ok_or("missing incumbent")?;
        let baseline = scores.pop().ok_or("missing baseline")?;
        Ok(Self {
            episodes,
            baseline,
            incumbent,
        })
    }
    fn score(
        &self,
        model: &Model,
        c: &Candidate,
        f: usize,
        seconds: u64,
        n: usize,
        ticks: &mut u64,
    ) -> Result<SuiteScore, String> {
        let s = batch(model, &[c], &self.episodes, f, seconds, n)?.remove(0);
        *ticks += s.ticks;
        Ok(s)
    }
}
#[allow(clippy::too_many_arguments)]
fn admit(
    model: &Model,
    old: &Candidate,
    candidate: &Candidate,
    selected: &SuiteScore,
    selection: &Admission,
    confirmation: &Admission,
    archive: &Admission,
    f: usize,
    seconds: u64,
    threshold: f64,
    n: usize,
    ticks: &mut u64,
) -> Result<Option<(SuiteScore, SuiteScore)>, String> {
    if !approved(
        selected,
        &selection.incumbent,
        &selection.baseline,
        f,
        threshold,
    ) || !rank(
        selected,
        candidate,
        &selection.incumbent,
        old,
        &selection.baseline,
        f,
    )
    .is_gt()
    {
        return Ok(None);
    }
    let confirmed = confirmation.score(model, candidate, f, seconds, n, ticks)?;
    if !approved(
        &confirmed,
        &confirmation.incumbent,
        &confirmation.baseline,
        f,
        threshold,
    ) || rank(
        &confirmed,
        candidate,
        &confirmation.incumbent,
        old,
        &confirmation.baseline,
        f,
    )
    .is_lt()
    {
        return Ok(None);
    }
    let archived = archive.score(model, candidate, f, seconds, n, ticks)?;
    if !approved(
        &archived,
        &archive.incumbent,
        &archive.baseline,
        f,
        threshold,
    ) || rank(
        &archived,
        candidate,
        &archive.incumbent,
        old,
        &archive.baseline,
        f,
    )
    .is_lt()
    {
        return Ok(None);
    }
    Ok(Some((confirmed, archived)))
}

pub fn generation(model: &Model, t: &mut R51) -> Result<Generation, String> {
    generation_workers(model, t, workers())
}
fn generation_workers(model: &Model, t: &mut R51, n: usize) -> Result<Generation, String> {
    if t.finished() || t.stalled() {
        return Err("R5.1 training is terminal".into());
    }
    let s = t.base.settings;
    let f = t.frontier();
    let epoch = t.generation();
    let mut ticks = 0;
    let old = t.candidate();
    let mut zero = old.clone();
    zero.authority = [ZERO; LEVELS];
    let selection = Admission::new(
        model,
        &old,
        &zero,
        validation_seeds(s.seed, 0x51315345, epoch, f, s.validation, true),
        f,
        s.seconds,
        n,
        &mut ticks,
    )?;
    let confirmation = Admission::new(
        model,
        &old,
        &zero,
        validation_seeds(s.seed, 0x51314346, epoch, f, s.validation, false),
        f,
        s.seconds,
        n,
        &mut ticks,
    )?;
    // Fixed archive from a fresh R5.1 seed domain; independent of old R5 suites.
    let archive = Admission::new(
        model,
        &old,
        &zero,
        validation_seeds(s.seed, 0x51314152, 0, f, s.validation, false),
        f,
        s.seconds,
        n,
        &mut ticks,
    )?;
    let mut chosen = old.clone();
    let mut selected = selection.incumbent.clone();
    let mut confirmed = confirmation.incumbent.clone();
    let mut archived = archive.incumbent.clone();
    let mut accepted = false;
    let mut stage = "verify";
    let mut exploratory = t.base.center.clone();
    let ready = qualified(&selected, &selection.baseline, s.threshold)
        && qualified(&confirmed, &confirmation.baseline, s.threshold)
        && qualified(&archived, &archive.baseline, s.threshold);
    // A perfectly competent current hybrid needs no perturbations. After three misses
    // in fresh holdout, exploration is enabled even if the other suites pass.
    if !ready || (t.base.streak == 0 && t.base.stagnant >= 3) {
        if f > 0 {
            stage = "authority";
            let mut proposals = authority_proposals(&old, f);
            // Recover an older stratum without modifying neural weights if it
            // regresses against its own baseline on the selection suite.
            let mut repaired = old.clone();
            for level in 1..=f {
                if (0..2).any(|j| {
                    let a = &selection.incumbent.cells[2 * level + j];
                    let b = &selection.baseline.cells[2 * level + j];
                    a.alive < b.alive || a.speed() + 1e-12 < b.speed()
                }) {
                    repaired.authority[level] = ZERO;
                }
            }
            if repaired.authority != old.authority
                && !proposals.iter().any(|p| p.authority == repaired.authority)
            {
                proposals.push(repaired);
            }

            let refs: Vec<_> = proposals.iter().collect();
            let scores = batch(model, &refs, &selection.episodes, f, s.seconds, n)?;
            ticks += scores.iter().map(|v| v.ticks).sum::<u64>();
            let mut order: Vec<_> = (0..proposals.len()).collect();
            order.sort_by(|&a, &b| {
                rank(
                    &scores[b],
                    &proposals[b],
                    &scores[a],
                    &proposals[a],
                    &selection.baseline,
                    f,
                )
                .then(a.cmp(&b))
            });
            for i in order.into_iter().take(3) {
                if let Some((c, a)) = admit(
                    model,
                    &old,
                    &proposals[i],
                    &scores[i],
                    &selection,
                    &confirmation,
                    &archive,
                    f,
                    s.seconds,
                    s.threshold,
                    n,
                    &mut ticks,
                )? {
                    chosen = proposals[i].clone();
                    selected = scores[i].clone();
                    confirmed = c;
                    archived = a;
                    accepted = true;
                    exploratory = chosen.policy.clone();
                    break;
                }
            }
        }
        if !accepted {
            stage = "weights";
            let mut search = old.clone();
            search.policy = t.base.center.clone();
            // Zero authority has no neural gradient. Explore a small nonzero residual
            // in the new stratum, without giving it to the protected champion.
            if f > 0 && disabled(search.authority[f]) {
                search.authority[f] = SMALL;
            }
            let noise_epoch = derive(s.seed, 0x51314e4f, epoch);
            let mut training_settings = s;
            training_settings.seed = derive(s.seed, 0x51315452, 0);
            let training = train_seeds(training_settings, f, epoch);
            let pop: Vec<_> = (0..s.population)
                .map(|i| Candidate {
                    policy: perturb(&search.policy, t.base.sigma, noise_epoch, i),
                    authority: search.authority,
                })
                .collect();
            let refs: Vec<_> = pop.iter().collect();
            let results = batch(model, &refs, &training, f, s.seconds, n)?;
            ticks += results.iter().map(|r| r.ticks).sum::<u64>();
            let mut order: Vec<_> = (0..pop.len()).collect();
            order.sort_by(|&a, &b| results[a].cmp(&results[b]).then(a.cmp(&b)));
            let mut u = vec![0.0; s.population];
            let mut i = 0;
            while i < order.len() {
                let mut j = i + 1;
                while j < order.len() && results[order[i]].cmp(&results[order[j]]).is_eq() {
                    j += 1;
                }
                let r = (i + j - 1) as f64 * 0.5 / (s.population - 1) as f64 - 0.5;
                for &k in &order[i..j] {
                    u[k] = r;
                }
                i = j;
            }
            let mut grad = vec![0.0; WEIGHTS];
            for pair in 0..s.population / 2 {
                let d = (u[2 * pair] - u[2 * pair + 1])
                    / amplitude(t.base.sigma, pair)
                    / s.population as f64;
                for (g, e) in grad.iter_mut().zip(noise(noise_epoch, pair)) {
                    *g += d * e;
                }
            }
            let mut proposals = vec![search.clone()];
            for scale in [0.25, 1.0, 2.0] {
                proposals.push(Candidate {
                    policy: Policy {
                        weights: search
                            .policy
                            .weights
                            .iter()
                            .zip(&grad)
                            .map(|(w, g)| w + s.learning_rate * scale * g)
                            .collect(),
                    },
                    authority: search.authority,
                });
            }
            for &i in order.iter().rev().take(s.finalists) {
                proposals.push(pop[i].clone());
            }
            if proposals
                .iter()
                .any(|p| p.policy.weights.iter().any(|w| !w.is_finite()))
            {
                return Err("nonfinite R5.1 proposal".into());
            }
            let refs: Vec<_> = proposals.iter().collect();
            let scores = batch(model, &refs, &selection.episodes, f, s.seconds, n)?;
            ticks += scores.iter().map(|r| r.ticks).sum::<u64>();
            let mut order: Vec<_> = (0..proposals.len()).collect();
            order.sort_by(|&a, &b| {
                rank(
                    &scores[b],
                    &proposals[b],
                    &scores[a],
                    &proposals[a],
                    &selection.baseline,
                    f,
                )
                .then(a.cmp(&b))
            });
            exploratory = proposals[order[0]].policy.clone();
            for i in order.into_iter().take(3) {
                if let Some((c, a)) = admit(
                    model,
                    &old,
                    &proposals[i],
                    &scores[i],
                    &selection,
                    &confirmation,
                    &archive,
                    f,
                    s.seconds,
                    s.threshold,
                    n,
                    &mut ticks,
                )? {
                    chosen = proposals[i].clone();
                    selected = scores[i].clone();
                    confirmed = c;
                    archived = a;
                    accepted = true;
                    exploratory = chosen.policy.clone();
                    break;
                }
            }
        }
    }
    // New seeds are consumed only AFTER the choice has been made.
    let hold = Admission::new(
        model,
        &chosen,
        &zero,
        validation_seeds(s.seed, 0x5131484f, epoch, f, s.validation, false),
        f,
        s.seconds,
        n,
        &mut ticks,
    )?;
    let pass = qualified(&selected, &selection.baseline, s.threshold)
        && qualified(&confirmed, &confirmation.baseline, s.threshold)
        && qualified(&archived, &archive.baseline, s.threshold)
        && qualified(&hold.incumbent, &hold.baseline, s.threshold);
    let mut next = t.clone();
    next.authority = chosen.authority;
    next.base.champion = chosen.policy;
    next.base.center = exploratory;
    if accepted {
        next.base.streak = 0;
    }
    next.base.streak = if pass { next.base.streak + 1 } else { 0 };
    // Exploration responds to generalization, not just the easy selection suite.
    next.base.stagnant = if accepted { 0 } else { next.base.stagnant + 1 };
    if accepted && stage == "authority" {
        next.base.sigma = s.sigma;
    } else if accepted && pass {
        next.base.sigma = (next.base.sigma * 0.9).max(0.001);
    } else if !pass && next.base.stagnant > 0 && next.base.stagnant.is_multiple_of(5) {
        next.base.sigma = (next.base.sigma * 1.25).min(0.1);
    }
    if next.base.stagnant > 0 && next.base.stagnant.is_multiple_of(25) {
        next.base.center = next.base.champion.clone();
        next.base.sigma = next.base.sigma.max(s.sigma);
    }
    next.base.generation = epoch.checked_add(1).ok_or("generation overflow")?;
    let streak = next.base.streak;
    let mut best = next.clone();
    best.base.streak = 0;
    if streak >= s.promotion {
        next.base.streak = 0;
        if f + 1 == model.levels.len() {
            next.base.finished = true;
            best.base.finished = true;
        } else {
            next.base.frontier += 1;
            next.authority[f + 1] = ZERO;
            next.base.center = next.base.champion.clone();
            next.base.stagnant = 0;
            next.base.sigma = s.sigma;
        }
    }
    let result = Generation {
        used: f,
        ticks,
        stage,
        accepted,
        selection: selected,
        confirmation: confirmed,
        archive: archived,
        holdout: hold.incumbent,
        baseline_holdout: hold.baseline,
        streak,
        sigma: next.base.sigma,
        stagnant: next.base.stagnant,
        best,
    };
    *t = next;
    Ok(result)
}

#[derive(Debug)]
pub struct Pair {
    pub level: usize,
    pub suspension: bool,
    pub seed: u64,
    pub baseline_alive: u64,
    pub champion_alive: u64,
    pub budget: u64,
    pub baseline_faults: BTreeMap<String, u64>,
    pub champion_faults: BTreeMap<String, u64>,
}
use std::collections::BTreeMap;
pub fn evaluate(
    model: &Model,
    t: &R51,
    seed: u64,
    episodes: usize,
    seconds: u64,
) -> Result<(SuiteScore, SuiteScore, Vec<Pair>), String> {
    if !(1..=4096).contains(&episodes) || !(2..=120).contains(&seconds) {
        return Err("invalid R5.1 eval bounds".into());
    }
    let f = t.frontier();
    let e = validation_seeds(seed, 0x4556414c, 0, f, episodes, false);
    let c = t.candidate();
    let m = e.len();
    let rows = parallel(2 * m, workers(), |i| {
        if i < m {
            rollout(model, None, e[i], seconds)
        } else {
            run(model, &c, e[i - m], seconds)
        }
    })?;
    let pairs = e
        .iter()
        .enumerate()
        .map(|(i, e)| Pair {
            level: e.level,
            suspension: e.suspension,
            seed: e.seed,
            baseline_alive: rows[i].alive,
            champion_alive: rows[i + m].alive,
            budget: rows[i].budget,
            baseline_faults: rows[i].violations.clone(),
            champion_faults: rows[i + m].violations.clone(),
        })
        .collect();
    let mut iter = rows.into_iter();
    let a = reduce(e.iter().copied().zip(iter.by_ref().take(m)), f);
    let b = reduce(e.iter().copied().zip(iter), f);
    Ok((a, b, pairs))
}

fn signed_margin(com: Vec2, points: &[Vec2]) -> f64 {
    let hull = convex_hull(points);
    if hull.len() < 3 {
        return f64::NAN;
    }
    let d = (0..hull.len())
        .map(|i| point_segment_distance(com, hull[i], hull[(i + 1) % hull.len()]))
        .fold(f64::INFINITY, f64::min);
    if point_in_convex_polygon(com, &hull, 1e-9) {
        d
    } else {
        -d
    }
}
// R4 HTML-compatible trace plus an explicit pose/support sidecar. No diagnostic
// changes simulation, sensors or reward. All three margins are measured, not gates.
#[allow(clippy::too_many_arguments)]
pub fn trace(
    model: &Model,
    t: &R51,
    level: usize,
    suspension: bool,
    seed: u64,
    seconds: u64,
    baseline: bool,
    out: &mut impl Write,
    diag: &mut impl Write,
) -> Result<(), String> {
    if level > t.frontier() || !(2..=120).contains(&seconds) {
        return Err("invalid R5.1 trace settings".into());
    }
    let e = Episode {
        level,
        suspension,
        seed,
    };
    let mut trial = Trial::new(model, e, seconds)?;
    let mut c = t.candidate();
    if baseline {
        c.authority = [ZERO; LEVELS];
    }
    let io = |e: std::io::Error| e.to_string();
    writeln!(
        out,
        "M\t{}\t{}\t{}\t{}\t{}\t{}",
        model.name(),
        seed,
        model.levels[level] / model.profile.max_bl,
        trial.inner.env.budget,
        model.species.legacy.bl,
        trial.dt
    )
    .map_err(io)?;
    writeln!(diag,"tick\tactual\tz\tpitch\troll\tcom_x\tcom_y\tsupport_u\tgroup_a_u\tgroup_b_u\tcommand_bl_s\tactual_bl_s").map_err(io)?;
    loop {
        let tick = trial.inner.env.ticks;
        let actual = trial.inner.actual_frame;
        super::super::super::trace::write_sample(
            out,
            tick,
            &trial.inner.sample,
            &model.species,
            &trial.inner.last_faults,
            trial.inner.env.sim.body,
            actual,
        )?;
        let com = trial
            .pose
            .transform(Vec3::from_xy(model.species.rig.com, 0.0))
            .xy();
        let margin = |group: Option<&str>| {
            if !actual {
                return f64::NAN;
            }
            let points: Vec<_> = trial
                .inner
                .sample
                .contacts
                .iter()
                .enumerate()
                .filter(|(i, c)| {
                    c.stance
                        && group.is_none_or(|g| {
                            trial.inner.env.sim.legs.iter().any(|leg| {
                                leg.config.name == model.species.rig.legs[*i].name
                                    && leg.config.group == g
                            })
                        })
                })
                .map(|(_, c)| c.target.xy())
                .collect();
            signed_margin(com, &points)
        };
        let fault = !actual || !trial.inner.last_faults.is_empty();
        let command = if tick == 0 {
            trial.inner.env.command
        } else {
            trial.inner.env.previous
        };
        writeln!(
            out,
            "P\tR51\t{}\t{}\t{}",
            if fault { "FAIL" } else { "PASS" },
            command.v,
            command.omega
        )
        .map_err(io)?;
        writeln!(
            diag,
            "{tick}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            u8::from(actual),
            trial.pose.origin.z,
            trial.pose.pitch,
            trial.pose.roll,
            com.x,
            com.y,
            margin(None),
            margin(Some("A")),
            margin(Some("B")),
            command.v / model.species.legacy.bl,
            trial.inner.env.sim.body.vel / model.species.legacy.bl
        )
        .map_err(io)?;
        if trial.inner.done() {
            break;
        }
        trial.prepare_command();
        let a = c.action(&trial)?;
        write!(out, "A").map_err(io)?;
        for x in a {
            write!(out, "\t{x}").map_err(io)?;
        }
        writeln!(out).map_err(io)?;
        trial.step(&a)?;
    }
    let r = trial.inner.outcome();
    let reference = simulate(model, &c, e, seconds)?.inner.outcome();
    if r.hash != reference.hash
        || r.alive != reference.alive
        || r.ticks != reference.ticks
        || r.reward.to_bits() != reference.reward.to_bits()
        || r.violations != reference.violations
    {
        return Err("R5.1 trace changed rollout".into());
    }
    writeln!(
        out,
        "S\t{}\t{}\t{:016x}\t{}\t{:?}",
        r.alive,
        r.ticks,
        r.hash,
        if r.alive == trial.inner.env.budget {
            "PASS"
        } else {
            "FAIL"
        },
        r.violations
    )
    .map_err(io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scaling_endpoints_and_early_gate() {
        let mut a = [0.75; ACTION];
        a[33] = -0.5;
        assert_eq!(scaled(a, FULL).map(f64::to_bits), a.map(f64::to_bits));
        assert!(scaled(a, ZERO).iter().all(|x| *x == 0.0));
        let x = scaled(a, [0.25, 0.5, 1.0, 0.0, 0.1]);
        assert_eq!(x[0].to_bits(), 0.1875_f64.to_bits());
        assert_eq!(x[32].to_bits(), 0.0_f64.to_bits());
        assert!(scaled(a, [1.0, 1.0, 1.0, 1.0, 0.5])[32] > 0.0);
    }
    #[test]
    fn checkpoint_and_workers() {
        let model = Model::load("phidippus_regius").expect("model");
        let s = super::super::Settings {
            population: 2,
            episodes: 4,
            validation: 4,
            finalists: 1,
            seconds: 2,
            ..Default::default()
        };
        let policy = Policy {
            weights: (0..WEIGHTS)
                .map(|i| (i as f64 * 0.031).sin() * 0.01)
                .collect(),
        };
        let legacy = Trainer::new(s, policy).expect("legacy");
        let text = legacy.encode(&model, "test");
        let mut a = R51::import(&text, &model, "test").expect("import");
        assert_eq!(
            a.base
                .champion
                .weights
                .iter()
                .map(|w| w.to_bits())
                .collect::<Vec<_>>(),
            legacy
                .champion
                .weights
                .iter()
                .map(|w| w.to_bits())
                .collect::<Vec<_>>()
        );
        for suspension in [false, true] {
            let e = Episode {
                level: 0,
                suspension,
                seed: 123,
            };
            let actual = run(&model, &a.candidate(), e, 2).expect("full authority");
            let original = rollout(&model, Some(&legacy.champion), e, 2).expect("original R5");
            assert_eq!(actual.ticks, original.ticks);
            assert_eq!(actual.alive, original.alive);
            assert_eq!(actual.reward.to_bits(), original.reward.to_bits());
            assert_eq!(actual.violations, original.violations);
        }
        a.base.frontier = 1;
        let mut b = a.clone();
        let zero = a.candidate();
        let e = Episode {
            level: 1,
            suspension: false,
            seed: 456,
        };
        let r = run(&model, &zero, e, 2).expect("zero");
        let orig = rollout(&model, None, e, 2).expect("baseline");
        assert_eq!(r.alive, orig.alive);
        assert_eq!(r.reward.to_bits(), orig.reward.to_bits());
        assert_eq!(r.violations, orig.violations);
        generation_workers(&model, &mut a, 1).expect("serial");
        generation_workers(&model, &mut b, 4).expect("parallel");
        let encoded = a.encode(&model, "test");
        assert_eq!(encoded, b.encode(&model, "test"));
        assert_eq!(
            encoded,
            R51::decode(&encoded, &model, "test")
                .expect("decode")
                .encode(&model, "test")
        );
    }
}
