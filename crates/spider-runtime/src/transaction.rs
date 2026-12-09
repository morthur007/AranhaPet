//! Explicit, opt-in transactional runtime driver. The ordinary tick is unchanged.
use crate::{Runtime, RuntimeFrame, Source, WorldInput};
use spider_core::Simulation;
use spider_world::{NavConfig, NavigationGraph, Navigator, World};

/// Borrowed inputs to a single canonical tick. World changes are consumed by
/// the caller only when a tick commits; an error leaves the batch unapplied.
pub struct TickContext<'a> {
    pub sim: &'a mut Simulation,
    pub nav: &'a mut Navigator,
    pub world: &'a mut World,
    pub graph: &'a mut NavigationGraph,
    pub config: &'a NavConfig,
    pub changes: &'a [WorldInput],
}

pub fn legacy_tick(runtime: &mut Runtime, ctx: TickContext<'_>) -> Result<RuntimeFrame, String> {
    runtime.tick(
        ctx.sim,
        ctx.nav,
        ctx.world,
        ctx.graph,
        ctx.config,
        ctx.changes,
    )
}

/// A rejected speculative tick cannot mutate any of these five states.
/// Validator state must be owned/cloneable; the callback must not publish I/O.
struct Candidate<T> {
    runtime: Runtime,
    sim: Simulation,
    nav: Navigator,
    world: World,
    graph: NavigationGraph,
    validator: T,
    frame: RuntimeFrame,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TickDisposition {
    Requested,
    Brake { rejected: String },
    Held,
}

/// A fallback explicitly latches Hold. Recovery requires an explicit resume
/// after the motor is settled, rather than repeatedly retrying a rejected tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransactionPolicy {
    saved_source: Option<Source>,
    pub accepted: u64,
    pub brakes: u64,
    pub holds: u64,
    pub rejected: u64,
}

impl TransactionPolicy {
    pub fn latched(&self) -> bool {
        self.saved_source.is_some()
    }

    /// Resume the previous source only from a fully stopped motor. Navigation
    /// is replanned from the actual stopping position. This operation is atomic.
    pub fn resume(&mut self, runtime: &mut Runtime, ctx: TickContext<'_>) -> Result<(), String> {
        if !ctx.changes.is_empty() {
            return Err("apply world inputs in a tick before resume".into());
        }
        let source = self.saved_source.ok_or("no spatial hold to resume")?;
        if !runtime.body_status(ctx.sim).stopped {
            return Err("spatial hold has not settled".into());
        }
        let mut next_runtime = runtime.clone();
        let mut next_nav = ctx.nav.clone();
        match source {
            Source::Navigation => {
                let command = next_nav.command.clone();
                next_runtime.issue(
                    &mut next_nav,
                    ctx.world,
                    ctx.graph,
                    ctx.sim,
                    command,
                    ctx.config,
                )?;
            }
            other => next_runtime.request_source(other)?,
        }
        *runtime = next_runtime;
        *ctx.nav = next_nav;
        self.saved_source = None;
        Ok(())
    }

    /// Requested tick first, then a real Stop via the existing source switch.
    /// Both candidates start from identical state and receive the same batch.
    /// On double failure only the diagnostic rejection counter changes.
    pub fn tick<T: Clone>(
        &mut self,
        runtime: &mut Runtime,
        ctx: TickContext<'_>,
        validator: &mut T,
        validate: impl Fn(&mut T, &RuntimeFrame, &World, f64) -> Result<(), String>,
    ) -> Result<(RuntimeFrame, TickDisposition), String> {
        let preview = |hold: bool| -> Result<Candidate<T>, String> {
            let mut r = runtime.clone();
            let mut sim = ctx.sim.clone();
            let mut nav = ctx.nav.clone();
            let mut world = ctx.world.clone();
            let mut graph = ctx.graph.clone();
            let mut v = validator.clone();
            if hold {
                r.request_source(Source::Hold)?;
            }
            let frame = r.tick(
                &mut sim,
                &mut nav,
                &mut world,
                &mut graph,
                ctx.config,
                ctx.changes,
            )?;
            validate(&mut v, &frame, &world, sim.dt)?;
            Ok(Candidate {
                runtime: r,
                sim,
                nav,
                world,
                graph,
                validator: v,
                frame,
            })
        };
        let (candidate, disposition) = if self.latched() {
            match preview(true) {
                Ok(c) => (c, TickDisposition::Held),
                Err(e) => {
                    self.rejected += 1;
                    return Err(format!("held tick rejected: {e}"));
                }
            }
        } else {
            match preview(false) {
                Ok(c) => (c, TickDisposition::Requested),
                Err(rejected) => match preview(true) {
                    Ok(c) => (c, TickDisposition::Brake { rejected }),
                    Err(brake) => {
                        self.rejected += 1;
                        return Err(format!("requested: {rejected}; brake: {brake}"));
                    }
                },
            }
        };
        match &disposition {
            TickDisposition::Requested => self.accepted += 1,
            TickDisposition::Brake { .. } => {
                self.saved_source = Some(runtime.requested_source);
                self.brakes += 1;
            }
            TickDisposition::Held => self.holds += 1,
        }
        *runtime = candidate.runtime;
        *ctx.sim = candidate.sim;
        *ctx.nav = candidate.nav;
        *ctx.world = candidate.world;
        *ctx.graph = candidate.graph;
        *validator = candidate.validator;
        Ok((candidate.frame, disposition))
    }
}
