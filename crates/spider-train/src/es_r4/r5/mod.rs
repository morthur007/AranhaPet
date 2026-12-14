//! R5: mixed-fidelity absolute-speed residual experiment. No runtime admission.
use super::{
    checksum, derive, Environment, Policy as OldPolicy, Rng, Species, ACTION, DT, DURATION_SCALE,
    EARLY_BIAS, HEIGHT_SCALE, HIDDEN, OBS as OLD_OBS, XY_SCALE,
};
use spider_bridge::{r5_profile::RunProfile, spatial_audit::AuditLimits};
use spider_core::{
    biomechanics::{joint_angles, BodyPose3D},
    gait::PlanOverride,
    vec3::Vec3,
    FrameReport, Simulation, Vec2,
};
use std::{collections::BTreeSet, path::Path};
mod optimizer;
mod spatial;
pub use optimizer::r51;
pub use optimizer::{evaluate, generation, Cell, Generation, Settings, SuiteScore, Trainer};
pub const OBS: usize = 196;
const WEIGHTS: usize = HIDDEN * (OBS + 1) + ACTION * (HIDDEN + 1);

#[derive(Clone)]
pub struct Policy {
    weights: Vec<f64>,
}
impl Policy {
    fn migrate(old: &OldPolicy) -> Self {
        let mut weights = vec![0.0; WEIGHTS];
        for (new, old) in weights[..HIDDEN * (OBS + 1)]
            .as_chunks_mut::<{ OBS + 1 }>()
            .0
            .iter_mut()
            .zip(
                old.weights[..HIDDEN * (OLD_OBS + 1)]
                    .as_chunks::<{ OLD_OBS + 1 }>()
                    .0,
            )
        {
            new[..OLD_OBS].copy_from_slice(&old[..OLD_OBS]);
            new[OBS] = old[OLD_OBS];
        }
        weights[HIDDEN * (OBS + 1)..].copy_from_slice(&old.weights[HIDDEN * (OLD_OBS + 1)..]);
        Self { weights }
    }
    pub fn action(&self, x: &[f64; OBS]) -> [f64; ACTION] {
        let mut h = [0.0; HIDDEN];
        for (y, row) in h.iter_mut().zip(
            self.weights[..HIDDEN * (OBS + 1)]
                .as_chunks::<{ OBS + 1 }>()
                .0,
        ) {
            let old = row[OBS]
                + row[..OLD_OBS]
                    .iter()
                    .zip(&x[..OLD_OBS])
                    .map(|(w, x)| w * x)
                    .sum::<f64>();
            let extra = row[OLD_OBS..OBS]
                .iter()
                .zip(&x[OLD_OBS..])
                .map(|(w, x)| w * x)
                .sum::<f64>();
            *y = (if extra == 0.0 { old } else { old + extra }).tanh();
        }
        let mut a = [0.0; ACTION];
        for (i, (y, row)) in a
            .iter_mut()
            .zip(
                self.weights[HIDDEN * (OBS + 1)..]
                    .as_chunks::<{ HIDDEN + 1 }>()
                    .0,
            )
            .enumerate()
        {
            *y = (row[HIDDEN]
                + row[..HIDDEN].iter().zip(h).map(|(w, x)| w * x).sum::<f64>()
                + if i >= 32 { EARLY_BIAS } else { 0.0 })
            .tanh();
        }
        a
    }
}
#[derive(Clone)]
pub struct Model {
    pub species: Species,
    pub profile: RunProfile,
    pub levels: Vec<f64>,
    templates: Vec<Simulation>,
}
impl Model {
    pub fn load(name: &str) -> Result<Self, String> {
        let species = Species::load(name, None)?;
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../species/gaits/a6-r3")
            .join(format!("{name}.ron"));
        let profile = RunProfile::load(name, &species.rig, species.limits, &path)?;
        let initial = species.legacy.v_ref / species.legacy.bl;
        let mut levels = vec![initial];
        // Ten increments in BL/s for each species, exactly reaching its own A5 maximum.
        for i in 1..=10 {
            levels.push(if i == 10 {
                profile.max_bl
            } else {
                initial + (profile.max_bl - initial) * f64::from(i) / 10.0
            });
        }
        let mut templates = vec![species.legacy.simulation()?];
        for &cap in &levels[1..] {
            templates.push(profile.simulation(
                &species.rig,
                species.legacy.config.clone(),
                species.legacy.limits,
                cap,
            )?);
        }
        let model = Self {
            species,
            profile,
            levels,
            templates,
        };
        for level in 0..model.levels.len() {
            for suspension in [false, true] {
                let _ = Trial::new(
                    &model,
                    Episode {
                        level,
                        suspension,
                        seed: 123,
                    },
                    2,
                )?;
            }
        }
        Ok(model)
    }
    pub fn import(&self, text: &str, commit: &str) -> Result<Policy, String> {
        if !text.starts_with("spider-train-r4\n")
            && !text.starts_with("spider-train-r4-spatial-neutral-160-34\n")
        {
            return Err("R5 warm-start requires R4 checkpoint".into());
        }
        let (old, level) = super::import_policy(&self.species, text, commit)?;
        if level != 100 {
            return Err("R5 requires completed R4 curriculum".into());
        }
        Ok(Policy::migrate(&old))
    }
    pub fn name(&self) -> &str {
        &self.species.legacy.name
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Episode {
    pub level: usize,
    pub suspension: bool,
    pub seed: u64,
}
#[derive(Clone, Debug)]
pub(super) struct ResultRow {
    pub ticks: u64,
    pub alive: u64,
    pub budget: u64,
    pub reward: f64,
    pub fast: u64,
    pub fast_budget: u64,
    pub speed_sum: f64,
    pub speed_max: f64,
    pub violations: std::collections::BTreeMap<String, u64>,
}
struct Trial<'a> {
    model: &'a Model,
    inner: Environment<'a>,
    episode: Episode,
    pose: BodyPose3D,
    prev_pose: BodyPose3D,
    prev_v: f64,
    dt: f64,
    limits: AuditLimits,
    stop: Option<(u64, u64)>,
    fast: u64,
    fast_budget: u64,
    speed_sum: f64,
    speed_max: f64,
}
fn body_pose(
    model: &Model,
    frame: &FrameReport,
    previous: BodyPose3D,
    dt: f64,
    suspension: bool,
    h_max: f64,
) -> BodyPose3D {
    let mut body = BodyPose3D {
        origin: Vec3::from_xy(frame.body.pos, model.species.rig.height),
        yaw: frame.body.heading,
        pitch: 0.0,
        roll: 0.0,
        abdomen_pitch: 0.0,
        abdomen_yaw: 0.0,
    };
    if suspension {
        let activity = (frame
            .legs
            .iter()
            .filter(|l| !l.stance)
            .map(|l| l.swing_height)
            .sum::<f64>()
            / (4.0 * h_max))
            .clamp(0.0, 1.0);
        let sign = match frame.active_group.as_deref() {
            Some("A") => 1.0,
            Some("B") => -1.0,
            _ => 0.0,
        };
        let gain = model.profile.gain * activity;
        let relax = |old: f64, target: f64| {
            let next = old + (target - old) * (1.0 - (-dt / 0.08).exp());
            if (next - target).abs() < 1e-8 {
                target
            } else {
                next
            }
        };
        body.origin.z = relax(
            previous.origin.z,
            model.species.rig.height + gain * model.species.legacy.bl * 0.01,
        );
        body.pitch = relax(previous.pitch, gain * 1.5_f64.to_radians());
        body.roll = relax(previous.roll, gain * sign * 2.0_f64.to_radians());
    }
    body
}
fn sample(
    model: &Model,
    frame: &FrameReport,
    pose: BodyPose3D,
    previous: Option<&super::spatial::Sample>,
    dt: f64,
    limits: AuditLimits,
    max_speed: f64,
) -> Result<super::spatial::Sample, String> {
    let mut contacts = [super::spatial::Contact {
        target: Vec3::ZERO,
        stance: true,
    }; 8];
    for (i, l) in model.species.rig.legs.iter().enumerate() {
        let p = frame
            .legs
            .iter()
            .find(|p| p.name == l.name)
            .ok_or("missing leg")?;
        contacts[i] = super::spatial::Contact {
            target: Vec3::from_xy(p.foot_world, if p.stance { 0.0 } else { p.swing_height }),
            stance: p.stance,
        };
    }
    Ok(spatial::reconstruct(
        &model.species,
        pose,
        contacts,
        previous,
        dt,
        limits,
        max_speed,
    ))
}
fn fast_tick(tick: u64, dt: f64, stop: Option<(u64, u64)>) -> bool {
    let ramp = (0.3 / dt).ceil() as u64;
    tick > ramp && !stop.is_some_and(|(a, b)| (a + 1..=b + ramp).contains(&tick))
}
impl<'a> Trial<'a> {
    fn new(model: &'a Model, e: Episode, seconds: u64) -> Result<Self, String> {
        let sim = model.templates[e.level].clone();
        let dt = sim.dt;
        let budget = (seconds as f64 / dt).round() as u64;
        let mut inner = Environment::reset(&model.species, e.seed, 1.0, budget)?;
        let limits = if e.level == 0 {
            model.species.limits
        } else {
            model.profile.limits
        };
        inner.env.sim = sim;
        let frame = inner.env.sim.initial_frame()?;
        let initial = BodyPose3D {
            origin: Vec3::from_xy(frame.body.pos, model.species.rig.height),
            yaw: frame.body.heading,
            pitch: 0.0,
            roll: 0.0,
            abdomen_pitch: 0.0,
            abdomen_yaw: 0.0,
        };
        if e.level > 0 || e.suspension {
            inner.sample = sample(
                model,
                &frame,
                initial,
                None,
                dt,
                limits,
                inner.env.sim.gait.max_foot_speed,
            )?;
        }
        if !inner.sample.faults.is_empty()
            || frame
                .violations
                .iter()
                .any(|v| !super::spatial::planar_proxy(v.name))
        {
            return Err(format!(
                "invalid R5 initial level {}: {:?} {:?}",
                e.level, inner.sample.details, frame.violations
            ));
        }
        let mut rng = Rng(e.seed);
        // High-speed episodes are straight, sustained at the requested cap.
        // Half include a seed-dependent stop/restart; yaw remains in R4 replay.
        let stop = if e.level > 0 && rng.next().is_multiple_of(2) {
            let start = budget / 3 + rng.next() % (budget / 3).max(1);
            Some((start, start + (0.5 / dt).round() as u64))
        } else {
            None
        };
        if e.level > 0 {
            inner.env.command.v = model.levels[e.level] * model.species.legacy.bl;
            inner.env.command.omega = 0.0;
            inner.env.previous = inner.env.command;
            inner.env.until = budget;
        }
        let fast_budget = if e.level > 0 {
            (1..=budget)
                .filter(|&tick| fast_tick(tick, dt, stop))
                .count() as u64
        } else {
            0
        };
        Ok(Self {
            model,
            inner,
            episode: e,
            pose: initial,
            prev_pose: initial,
            prev_v: 0.0,
            dt,
            limits,
            stop,
            fast: 0,
            fast_budget,
            speed_sum: 0.0,
            speed_max: 0.0,
        })
    }
    fn observation(&self) -> Result<[f64; OBS], String> {
        let mut x = [0.0; OBS];
        x[..OLD_OBS].copy_from_slice(&self.inner.observation()?);
        let env = &self.inner.env;
        let bl = self.model.species.legacy.bl;
        // Preserve old group channel order even though A5 launches B first.
        if env.sim.gait.groups[0].name != self.model.species.legacy.config.gait.groups[0].name {
            x.swap(54, 55);
            x.swap(153, 154);
            x.swap(155, 156);
        }
        if self.episode.level > 0 {
            // R4 defines durations in seconds and velocities per 60-Hz reference tick.
            // Deadline remains a one-second prediction, using the actual integrator.
            let mut future = env.sim.body;
            let horizon = (1.0 / self.dt).round() as usize;
            let mut deadline = [horizon; 8];
            for t in 1..=horizon {
                future
                    .update(
                        env.command.v,
                        env.command.omega,
                        self.dt,
                        env.sim.body_limits,
                    )
                    .map_err(|e| format!("deadline {e:?}"))?;
                for (i, d) in deadline.iter_mut().enumerate() {
                    if *d == horizon
                        && self.inner.sample.contacts[i].stance
                        && self.model.species.legacy.reach[i]
                            .nominal_margin(future, self.inner.sample.contacts[i].target)
                            < self.limits.min_reach
                    {
                        *d = t;
                    }
                }
            }
            for (i, leg) in env.sim.legs.iter().enumerate() {
                x[6 * i + 5] = ((env
                    .sim
                    .tick
                    .saturating_sub(leg.last_transition_tick.unwrap_or(0))
                    as f64
                    * self.dt)
                    .min(3.0))
                    / 3.0;
                x[56 + 12 * i + 10] = deadline[i] as f64 / horizon as f64;
            }
            x[152] = (env.until.saturating_sub(env.ticks) as f64 * self.dt / 3.0).min(1.0);
        }
        let b = env.sim.body;
        let com = self
            .pose
            .transform(Vec3::from_xy(self.model.species.rig.com, 0.0));
        let rel = (com.xy() - b.pos).rotate(-b.heading).scale(1.0 / bl);
        x[160..172].copy_from_slice(&[
            self.pose.origin.z / bl,
            (self.pose.origin.z - self.prev_pose.origin.z) * DT / (self.dt * bl),
            self.pose.pitch,
            self.pose.roll,
            (self.pose.pitch - self.prev_pose.pitch) * DT / self.dt,
            (self.pose.roll - self.prev_pose.roll) * DT / self.dt,
            self.pose.abdomen_pitch,
            self.pose.abdomen_yaw,
            rel.x,
            rel.y,
            (b.vel - self.prev_v) * DT / (self.dt * bl),
            b.vel * b.omega * DT / bl,
        ]);
        let stance = self
            .inner
            .sample
            .contacts
            .iter()
            .filter(|c| c.stance)
            .count()
            .max(1) as f64;
        for i in 0..8 {
            x[172 + i] = self.inner.sample.reach[i] / bl;
            x[180 + i] = if self.inner.sample.contacts[i].stance {
                1.0 / stance
            } else {
                0.0
            };
            x[188 + i] = self.inner.sample.geometry[i]
                .as_ref()
                .and_then(joint_angles)
                .map_or(0.0, |a| {
                    a.iter()
                        .enumerate()
                        .map(|(j, v)| {
                            (v.to_degrees() - self.limits.min_deg[j])
                                .min(self.limits.max_deg[j] - v.to_degrees())
                                / 180.0
                        })
                        .fold(f64::INFINITY, f64::min)
                });
        }
        if x.iter().any(|v| !v.is_finite()) {
            return Err("nonfinite R5 observation".into());
        }
        Ok(x)
    }
    fn prepare_command(&mut self) {
        if self.episode.level > 0 {
            let env = &mut self.inner.env;
            let stopped = self.stop.is_some_and(|(a, b)| (a..b).contains(&env.ticks));
            env.command.v = if stopped {
                0.0
            } else {
                self.model.levels[self.episode.level] * self.model.species.legacy.bl
            };
            let next = self.stop.map_or(env.budget, |(a, b)| {
                if env.ticks < a {
                    a
                } else if env.ticks < b {
                    b
                } else {
                    env.budget
                }
            });
            env.until = next;
        }
    }
    fn step(&mut self, a: &[f64; ACTION]) -> Result<(), String> {
        if self.inner.done() {
            return Ok(());
        }
        if a.iter().any(|v| !v.is_finite()) {
            return Err("nonfinite R5 action".into());
        }
        let env = &mut self.inner.env;
        self.prev_pose = self.pose;
        self.prev_v = env.sim.body.vel;
        let command = env.command;
        let bl = self.model.species.legacy.bl;
        let groups = &self.model.species.legacy.config.gait.groups;
        let early = if a[32] > 0.0 || a[33] > 0.0 {
            let i = (a[33] > a[32]) as usize;
            Some(groups[i].name.clone())
        } else {
            None
        };
        // Phase scheduler accepts only the next phase; mismatched neural requests are ignored,
        // while all eight residual rows remain available at the actual launch.
        let early = if self.episode.level > 0 {
            early.filter(|g| env.sim.residual_phase_group() == Some(g.as_str()))
        } else {
            early
        };
        let per_leg = env
            .sim
            .legs
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let a = &a[4 * i..4 * i + 4];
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
        self.inner.actual_frame = false;
        self.inner.last_faults.clear();
        let fast_expected = self.episode.level > 0 && fast_tick(env.ticks, self.dt, self.stop);
        match env.sim.step_with_residuals(
            command.v,
            command.omega,
            PlanOverride { per_leg },
            early.as_deref(),
        ) {
            Ok(frame) => {
                self.inner.actual_frame = true;
                for v in &frame.violations {
                    if !super::spatial::planar_proxy(v.name) {
                        faults.insert(v.name.to_owned());
                        self.inner
                            .last_faults
                            .push(format!("{}: {}", v.name, v.detail));
                    }
                }
                self.pose = body_pose(
                    self.model,
                    &frame,
                    self.prev_pose,
                    self.dt,
                    self.episode.suspension,
                    env.sim.gait.h_max,
                );
                let next = if self.episode.level == 0 && !self.episode.suspension {
                    super::spatial::from_frame(
                        &self.model.species,
                        &frame,
                        Some(&self.inner.sample),
                    )?
                } else {
                    sample(
                        self.model,
                        &frame,
                        self.pose,
                        Some(&self.inner.sample),
                        self.dt,
                        self.limits,
                        env.sim.gait.max_foot_speed,
                    )?
                };
                for (i, d) in self.inner.reach_delta.iter_mut().enumerate() {
                    *d = next.reach[i] - self.inner.sample.reach[i];
                    if self.dt != DT {
                        *d *= DT / self.dt;
                    }
                }
                faults.extend(next.faults.iter().map(|s| (*s).to_owned()));
                self.inner.last_faults.extend(next.details.iter().cloned());
                self.inner.sample = next;
            }
            Err(e) => {
                faults.insert("scheduler_error".into());
                self.inner.last_faults.push(e);
            }
        }
        let alive = faults.is_empty();
        if alive {
            env.alive += 1;
            let speed = env.sim.body.vel / bl;
            self.speed_sum += speed;
            self.speed_max = self.speed_max.max(speed);
            if fast_expected && env.sim.body.vel >= 0.95 * command.v {
                self.fast += 1;
            }
            env.reward += 1.0
                - (env.sim.body.vel - command.v).abs()
                    / (if self.episode.level == 0 {
                        self.model.species.legacy.v_ref
                    } else {
                        self.model.levels[self.episode.level] * bl
                    })
                - (env.sim.body.omega - command.omega).abs() / self.model.species.legacy.omega_ref;
        } else {
            for f in faults {
                *env.violations.entry(f).or_default() += 1;
            }
        }
        env.done = !alive || env.ticks >= env.budget;
        if self.episode.level == 0 && !env.done && env.ticks >= env.until {
            env.next_command();
        } else {
            env.previous = command;
        }
        Ok(())
    }
}
pub(super) fn rollout(
    model: &Model,
    policy: Option<&Policy>,
    e: Episode,
    seconds: u64,
) -> Result<ResultRow, String> {
    let mut t = Trial::new(model, e, seconds)?;
    while !t.inner.done() {
        t.prepare_command();
        let a = if let Some(p) = policy {
            p.action(&t.observation()?)
        } else {
            [0.0; ACTION]
        };
        t.step(&a)?;
    }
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
/// Diagnostic trace, with actual R5 pose and original anatomical joint samples.
pub fn trace(
    model: &Model,
    policy: Option<&Policy>,
    level: usize,
    suspension: bool,
    seed: u64,
    seconds: u64,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    if level >= model.levels.len() || !(2..=120).contains(&seconds) {
        return Err("invalid trace settings".into());
    }
    let mut t = Trial::new(
        model,
        Episode {
            level,
            suspension,
            seed,
        },
        seconds,
    )?;
    writeln!(
        out,
        "M\t{}\t{}\t{}\t{}\t{}\t{}",
        model.name(),
        seed,
        model.levels[level] / model.profile.max_bl,
        t.inner.env.budget,
        model.species.legacy.bl,
        t.dt
    )
    .map_err(|e| e.to_string())?;
    loop {
        super::trace::write_sample(
            out,
            t.inner.env.ticks,
            &t.inner.sample,
            &model.species,
            &t.inner.last_faults,
            t.inner.env.sim.body,
            t.inner.actual_frame,
        )?;
        writeln!(
            out,
            "B\t{}\t{}\t{}\t{}\t{}",
            t.pose.origin.z,
            t.pose.pitch,
            t.pose.roll,
            t.inner.env.command.v / model.species.legacy.bl,
            t.inner.env.command.omega
        )
        .map_err(|e| e.to_string())?;
        if t.inner.done() {
            break;
        }
        t.prepare_command();
        let a = if let Some(p) = policy {
            p.action(&t.observation()?)
        } else {
            [0.0; ACTION]
        };
        t.step(&a)?;
    }
    let r = t.inner.outcome();
    writeln!(
        out,
        "S\t{}\t{}\t{:016x}\t{:?}",
        r.ticks, r.alive, r.hash, r.violations
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_rollout_preserved() {
        let model = Model::load("phidippus_regius").expect("profiles");
        let mut old = OldPolicy::initial(123);
        for (i, w) in old.weights.iter_mut().enumerate() {
            *w = (i as f64 * 0.013).sin() * 0.02;
        }
        let new = Policy::migrate(&old);
        let baseline = super::super::rollout(&model.species, Some(&old), 456, 120, 1.0).unwrap();
        let mut trial = Trial::new(
            &model,
            Episode {
                level: 0,
                suspension: false,
                seed: 456,
            },
            2,
        )
        .unwrap();
        while !trial.inner.done() {
            let action = new.action(&trial.observation().unwrap());
            trial.step(&action).unwrap();
        }
        let actual = trial.inner.outcome();
        assert_eq!(baseline.hash, actual.hash);
        assert_eq!(baseline.alive, actual.alive);
        assert_eq!(baseline.violations, actual.violations);
        assert_eq!(baseline.reward.to_bits(), actual.reward.to_bits());
    }
    #[test]
    fn migration_exact() {
        let mut old = OldPolicy::initial(123);
        for (i, w) in old.weights.iter_mut().enumerate() {
            *w = (i as f64 * 0.031).sin() * 0.05;
        }
        let new = Policy::migrate(&old);
        for i in 0..20 {
            let x = std::array::from_fn(|j| ((i * 197 + j * 31) as f64).sin());
            let a: [f64; OLD_OBS] = x[..OLD_OBS].try_into().unwrap();
            assert_eq!(
                old.action(&a).map(f64::to_bits),
                new.action(&x).map(f64::to_bits)
            );
        }
    }
}
