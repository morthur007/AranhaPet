use spider_core::{Simulation, Vec2};
use spider_world::{
    NavConfig, NavState, NavigationGraph, Navigator, Rect, SupportFrame, Window, WindowChange,
    World,
};

use crate::{NavEvent, Runtime};

/// Changes already converted to canonical world coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldInput {
    Move { id: String, delta: Vec2 },
    Resize { id: String, rect: Rect },
    Close { id: String },
}

pub struct SupportTransition {
    pub before: SupportFrame,
    pub after: SupportFrame,
    pub released: bool,
}

#[derive(Default)]
pub struct WorldUpdate {
    pub changed: bool,
    pub carried: bool,
    pub delta: Vec2,
    pub distance: f64,
    pub transitions: Vec<SupportTransition>,
}

impl Runtime {
    /// Applies the batch in order before the next tick. Replans once at the end.
    /// If a change fails, none of the batch is committed.
    pub(crate) fn apply_world_changes(
        &mut self,
        sim: &mut Simulation,
        nav: &mut Navigator,
        world: &mut World,
        graph: &mut NavigationGraph,
        config: &NavConfig,
        changes: &[WorldInput],
    ) -> Result<WorldUpdate, String> {
        let mut update = WorldUpdate::default();
        if changes.is_empty() {
            return Ok(update);
        }
        let (mut next_world, mut next_nav, mut next_sim) =
            (world.clone(), nav.clone(), sim.clone());
        let mut events = Vec::new();
        for input in changes {
            let change = match input {
                WorldInput::Move { id, delta } => {
                    let old = next_world
                        .window_by_id(id)
                        .ok_or_else(|| format!("janela {id} não existe"))?;
                    next_world.replace_window(Window {
                        id: id.clone(),
                        rect: Rect::new(old.rect.min + *delta, old.rect.max + *delta)?,
                        z: old.z,
                    })
                }
                WorldInput::Resize { id, rect } => {
                    let old = next_world
                        .window_by_id(id)
                        .ok_or_else(|| format!("janela {id} não existe"))?;
                    next_world.replace_window(Window {
                        id: id.clone(),
                        rect: *rect,
                        z: old.z,
                    })
                }
                WorldInput::Close { id } => next_world.close_window(id),
            }
            .map_err(|error| error.to_string())?;
            update.changed |= match &change {
                WindowChange::RigidMove { delta, .. } => delta.len() > 0.0,
                WindowChange::Resize { .. } | WindowChange::Closed { .. } => true,
            };
            let before = next_nav.support.clone();
            let applied = next_nav.reconcile_window_change(
                &next_world,
                &change,
                &mut next_sim,
                sim.dt,
                config,
            )?;
            if applied {
                if let WindowChange::RigidMove { delta, .. } = change {
                    update.delta = update.delta + delta;
                    update.distance += delta.len();
                    update.carried = true;
                }
            }
            let released = matches!(before, SupportFrame::Surface(_))
                && next_nav.support == SupportFrame::World;
            if released {
                events.push(NavEvent::SupportReleased);
            }
            update.transitions.push(SupportTransition {
                before,
                after: next_nav.support.clone(),
                released,
            });
        }
        if update.changed {
            *graph = NavigationGraph::build(&next_world);
        }
        let before = next_nav.support.clone();
        if next_nav
            .replan_or_reenter_with_graph(&next_world, graph, next_sim.body.pos, config)
            .is_err()
        {
            next_nav.state = NavState::Blocked;
            next_nav.path.clear();
        }
        self.pending_events.append(&mut events);
        self.note_replaced(&nav.command, &next_nav.command);
        update.transitions.push(SupportTransition {
            before,
            after: next_nav.support.clone(),
            released: false,
        });
        *world = next_world;
        *nav = next_nav;
        *sim = next_sim;
        Ok(update)
    }
}
