//! J2c opt-in owner of the canonical walking pipeline and a preflighted jump.
//! Desktop geometry is frozen during a jump. Inputs are queued, then applied
//! through the ordinary world transaction after touchdown. This is a static
//! snapshot contract, not moving-platform or arbitrary airborne collision physics.
use crate::{
    dynamic_jump::SpringContext, envelope::Envelope, invariants::check_envelope_frame,
    spatial_audit::AuditLimits, spatial_runtime::SpatialRuntime, CanonicalSpecies,
};
use spider_core::{
    biomechanics::{
        jump::{
            dynamics::{SpringEvidence, SpringJump, SpringJumpConfig},
            JumpSample, SUBSTEPS_PER_TICK,
        },
        Frame3D,
    },
    Body, BodyLimits, Simulation,
};
use spider_runtime::{
    transaction::{TickContext, TickDisposition},
    Pace, Runtime, RuntimeFrame, Source, WorldInput,
};
use spider_world::{NavCommand, NavConfig, NavigationGraph, Navigator, SupportFrame, World};
use std::path::Path;

const STRIDE: usize = SUBSTEPS_PER_TICK as usize;
const MAX_PENDING: usize = 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JumpStats {
    pub ground_ticks: u64,
    pub jump_ticks: u64,
    pub jumps: u64,
    pub deferred_inputs: u64,
}

/// All airborne poses retain their local 960 Hz sample indices. `tick` is
/// the authoritative global 60 Hz clock. No fake planar frame in midair.
pub struct JumpTick {
    pub tick: u64,
    pub samples: Vec<JumpSample>,
    pub landed: bool,
    pub deferred: usize,
    pub released_support: bool,
}

pub enum Tick {
    Ground {
        frame: Box<RuntimeFrame>,
        disposition: TickDisposition,
    },
    Jump(JumpTick),
}

/// Owned ground state used for an atomic handoff to/from the behavioural host.
pub(crate) struct GroundParts {
    pub(crate) sim: Simulation,
    pub(crate) spatial: SpatialRuntime,
    pub(crate) runtime: Runtime,
    pub(crate) nav: Navigator,
    pub(crate) world: World,
    pub(crate) graph: NavigationGraph,
}

struct Landing {
    sim: Simulation,
    spatial: SpatialRuntime,
    runtime: Runtime,
    nav: Navigator,
}

struct Active {
    start_tick: u64,
    cursor: usize,
    jump: SpringJump,
    landing: Landing,
}

/// Owns the states so clients cannot accidentally call the ordinary scheduler
/// or edit the world while airborne. Construct once, advance via `tick` only.
/// The opt-in behavioural adapter borrows the certified ground state through
/// an owned snapshot and returns it only after a completed jump.
pub struct JumpRuntime {
    sim: Simulation,
    spatial: SpatialRuntime,
    runtime: Runtime,
    nav: Navigator,
    world: World,
    graph: NavigationGraph,
    config: NavConfig,
    envelope: Envelope,
    limits: AuditLimits,
    active: Option<Active>,
    pending: Vec<WorldInput>,
    stats: JumpStats,
}

impl JumpRuntime {
    pub(crate) fn from_ground(parts: GroundParts, config: NavConfig, envelope: Envelope) -> Self {
        let limits = parts.spatial.limits();
        Self {
            sim: parts.sim,
            spatial: parts.spatial,
            runtime: parts.runtime,
            nav: parts.nav,
            world: parts.world,
            graph: parts.graph,
            config,
            envelope,
            limits,
            active: None,
            pending: Vec::new(),
            stats: JumpStats::default(),
        }
    }

    pub(crate) fn current_sample(&self) -> Option<&JumpSample> {
        self.active.as_ref().map(|a| &a.jump.plan.samples[a.cursor])
    }

    pub(crate) fn into_ground(self) -> Result<(GroundParts, Vec<WorldInput>), String> {
        if self.active.is_some() {
            return Err("cannot hand off an unfinished jump".into());
        }
        Ok((
            GroundParts {
                sim: self.sim,
                spatial: self.spatial,
                runtime: self.runtime,
                nav: self.nav,
                world: self.world,
                graph: self.graph,
            },
            self.pending,
        ))
    }

    pub fn new(
        species: &CanonicalSpecies,
        anatomy: &Path,
        limits: AuditLimits,
        world: World,
        body: Body,
    ) -> Result<Self, String> {
        let loaded = species.loaded();
        let config = loaded.nav.clone();
        let mut sim = Simulation::new(
            body,
            BodyLimits {
                max_accel: config.max_accel,
                max_decel: config.max_decel,
                max_omega: config.max_omega,
            },
            loaded.gait.clone(),
            1.0 / 60.0,
        )?;
        if !world.safe_zone.contains(sim.body.pos) || !sim.turn_entry().settled {
            return Err("jump runtime requires a settled safe initial body".into());
        }
        check_envelope_frame(species.envelope(), &sim.initial_frame()?)?;
        let mut runtime = Runtime::new(&config, &sim)?;
        runtime.enable_planar_margin_guard(&sim)?;
        runtime.set_pace(Pace::Walk)?;
        runtime.request_source(Source::Hold)?;
        let graph = NavigationGraph::build(&world);
        Ok(Self {
            sim,
            spatial: SpatialRuntime::new(species, anatomy, limits)?,
            runtime,
            nav: Navigator::default(),
            world,
            graph,
            config,
            envelope: species.envelope().clone(),
            limits,
            active: None,
            pending: Vec::new(),
            stats: JumpStats::default(),
        })
    }

    pub fn stats(&self) -> JumpStats {
        self.stats
    }
    pub fn jumping(&self) -> bool {
        self.active.is_some()
    }
    pub fn clock(&self) -> u64 {
        self.active
            .as_ref()
            .map_or(self.sim.tick, |a| a.start_tick + (a.cursor / STRIDE) as u64)
    }
    pub fn ground_state(&self) -> Option<&Simulation> {
        self.active.is_none().then_some(&self.sim)
    }
    pub fn pose(&self) -> Option<&Frame3D> {
        if let Some(a) = &self.active {
            Some(&a.jump.plan.samples[a.cursor].pose)
        } else {
            self.spatial.last_pose()
        }
    }
    /// Frozen snapshot while jumping; pending desktop changes are not hidden.
    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn pending_inputs(&self) -> &[WorldInput] {
        &self.pending
    }
    /// Explicitly return a rejected deferred batch to the application. Never
    /// discard it implicitly. The application owns reconciliation/retry.
    pub fn take_deferred_inputs(&mut self) -> Result<Vec<WorldInput>, String> {
        if self.jumping() {
            return Err("cannot remove inputs during jump".into());
        }
        Ok(std::mem::take(&mut self.pending))
    }
    pub fn ground_audit(&self) -> &crate::spatial_audit::Audit {
        self.spatial.audit()
    }
    pub fn transport_ticks(&self) -> u64 {
        self.spatial.transport_ticks()
    }

    fn idle_command(&self) -> Result<(), String> {
        if self.active.is_some() {
            return Err("jump in progress; command not applied".into());
        }
        if !self.pending.is_empty() {
            return Err("apply deferred world inputs before new commands".into());
        }
        if self.spatial.policy().latched() {
            return Err("spatial guard latched; resume first".into());
        }
        Ok(())
    }

    pub fn set_pace(&mut self, pace: Pace) -> Result<(), String> {
        self.idle_command()?;
        self.runtime.set_pace(pace)
    }
    pub fn issue(&mut self, command: NavCommand) -> Result<(), String> {
        self.idle_command()?;
        let stop = command == NavCommand::Stop;
        self.runtime.issue(
            &mut self.nav,
            &self.world,
            &self.graph,
            &self.sim,
            command,
            &self.config,
        )?;
        if stop {
            self.runtime.request_source(Source::Hold)?;
        }
        Ok(())
    }
    pub fn resume_ground(&mut self) -> Result<(), String> {
        if self.jumping() || !self.pending.is_empty() {
            return Err("resume requires idle and no deferred inputs".into());
        }
        self.spatial.resume(
            &mut self.runtime,
            TickContext {
                sim: &mut self.sim,
                nav: &mut self.nav,
                world: &mut self.world,
                graph: &mut self.graph,
                config: &self.config,
                changes: &[],
            },
        )
    }

    /// Entire operation is speculative. Search and validate every substep,
    /// future planar landing, observer continuity and next clock before publish.
    /// Entry is explicitly stopped on a visible straight rail. A command does
    /// not start a jump while walking or alter the current heading to align it.
    pub fn begin_jump(
        &mut self,
        rail_id: &str,
        distance: f64,
        tolerance: f64,
    ) -> Result<(SpringJumpConfig, SpringEvidence), String> {
        self.idle_command()?;
        if !(20.0..=100.0).contains(&distance)
            || !tolerance.is_finite()
            || tolerance <= 0.0
            || tolerance > 10.0
            || self.nav.command != NavCommand::Stop
            || !self.runtime.body_status(&self.sim).stopped
        {
            return Err(
                "active jump requires Hold, settled motor, 20..100 u target and <=10 u tolerance"
                    .into(),
            );
        }
        let rail = self.world.rail(rail_id).ok_or("jump rail absent")?;
        if let SupportFrame::Surface(id) = &self.nav.support {
            if rail.surface != spider_world::SurfaceRef::Window(id.clone()) {
                return Err("jump rail differs from current attached support".into());
            }
        }
        let start = self.spatial.jump_start_pose(&self.sim)?;
        let ctx = SpringContext {
            sim: &self.sim,
            pose: &start,
            world: &self.world,
            rail_id,
            envelope: &self.envelope,
            limits: self.limits,
        };
        let (cfg, jump) = ctx.search(distance, tolerance)?;
        let mut sim = self.sim.clone();
        let frame = sim.commit_preflighted_jump(&jump.plan)?;
        check_envelope_frame(&self.envelope, &frame)?;
        let endpoint = &jump.plan.samples.last().ok_or("empty jump")?.pose;
        let spatial = self.spatial.landing_observer(&frame, endpoint, sim.dt)?;
        let mut runtime = self.runtime.clone();
        let mut nav = self.nav.clone();
        runtime.issue(
            &mut nav,
            &self.world,
            &self.graph,
            &sim,
            NavCommand::Stop,
            &self.config,
        )?;
        runtime.request_source(Source::Hold)?;
        let evidence = jump.evidence;
        self.active = Some(Active {
            start_tick: self.sim.tick,
            cursor: 0,
            jump,
            landing: Landing {
                sim,
                spatial,
                runtime,
                nav,
            },
        });
        Ok((cfg, evidence))
    }

    /// Consume exactly sixteen previously validated samples. During flight,
    /// world events are accepted into an ordered queue, never applied as fake
    /// support motion. On landing with pending events, release attachment so
    /// old window moves cannot carry the spider retroactively. The queue is
    /// applied by the first subsequent ordinary transactional tick.
    pub fn tick(&mut self, changes: &[WorldInput]) -> Result<Tick, String> {
        if self.active.is_some() {
            if changes.len() > MAX_PENDING.saturating_sub(self.pending.len()) {
                // No sample consumed. Caller retains the overflowing batch;
                // it can advance with [] and deliver inputs after landing.
                return Err(
                    "jump deferred input queue full; retain batch and advance without inputs"
                        .into(),
                );
            }
            let mut active = self.active.take().ok_or("missing active jump")?;
            self.pending.extend_from_slice(changes);
            self.stats.deferred_inputs += changes.len() as u64;
            let next = active.cursor + STRIDE;
            let samples = active.jump.plan.samples[active.cursor + 1..=next].to_vec();
            active.cursor = next;
            self.stats.jump_ticks += 1;
            let tick = active.start_tick + (next / STRIDE) as u64;
            let landed = next + 1 == active.jump.plan.samples.len();
            let mut released_support = false;
            if landed {
                let mut landing = active.landing;
                if !self.pending.is_empty() && landing.nav.support != SupportFrame::World {
                    landing.nav.support = SupportFrame::World;
                    released_support = true;
                }
                self.sim = landing.sim;
                self.spatial = landing.spatial;
                self.runtime = landing.runtime;
                self.nav = landing.nav;
                self.stats.jumps += 1;
            } else {
                self.active = Some(active);
            }
            return Ok(Tick::Jump(JumpTick {
                tick,
                samples,
                landed,
                deferred: self.pending.len(),
                released_support,
            }));
        }
        let mut batch = self.pending.clone();
        batch.extend_from_slice(changes);
        // Additional envelope validation is part of this owner's transaction.
        // The ordinary B6 SpatialRuntime implementation is unchanged.
        let mut sim = self.sim.clone();
        let mut nav = self.nav.clone();
        let mut world = self.world.clone();
        let mut graph = self.graph.clone();
        let mut runtime = self.runtime.clone();
        let mut spatial = self.spatial.clone();
        let (frame, disposition) = spatial.tick(
            &mut runtime,
            TickContext {
                sim: &mut sim,
                nav: &mut nav,
                world: &mut world,
                graph: &mut graph,
                config: &self.config,
                changes: &batch,
            },
        )?;
        check_envelope_frame(&self.envelope, &frame.frame)?;
        self.sim = sim;
        self.nav = nav;
        self.world = world;
        self.graph = graph;
        self.runtime = runtime;
        self.spatial = spatial;
        // Only a successful ground transaction consumes pending inputs.
        self.pending.clear();
        self.stats.ground_ticks += 1;
        Ok(Tick::Ground {
            frame: Box::new(frame),
            disposition,
        })
    }
}
