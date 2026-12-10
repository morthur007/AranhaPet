//! The sole physical-to-canonical adapter for autonomous prey.

pub mod jumping;
use crate::{
    brain_host::{BrainHost, BrainTick, ScreenStimulus},
    canonical_reach, CanonVec2, Scale, ScreenVec2, ScreenWorldInput,
};
use spider_brain::Kind;
use spider_core::Vec2;
use spider_eco::{
    CaptureQuery, Eco, EcoEvent, Habitat, Prey, PreyKind, ScreenPoint, Span, Spider, FIRST_PREY_ID,
};
use spider_world::World;

fn eco_point(p: ScreenVec2) -> ScreenPoint {
    let (x, y) = p.xy();
    ScreenPoint::new(x, y)
}
fn screen_point(p: ScreenPoint) -> ScreenVec2 {
    let (x, y) = p.xy();
    ScreenVec2::new(x, y)
}
fn point(scale: Scale, p: Vec2) -> Result<ScreenPoint, String> {
    scale
        .to_screen(CanonVec2::from_core(p))
        .map(eco_point)
        .map_err(|e| e.to_string())
}

/// Split visible arcs into physical straight spans. Prey can exist on small
/// rails; the brain's independent walkability filter still excludes them.
pub fn habitat_from_world(world: &World, scale: Scale) -> Result<Habitat, String> {
    let mut spans = Vec::new();
    for rail in &world.rails {
        for (i, visible) in rail.visible.iter().enumerate() {
            for (j, segment) in rail.cumulative.windows(2).enumerate() {
                let a = visible.start.max(segment[0]);
                let b = visible.end.min(segment[1]);
                if b <= a {
                    continue;
                }
                let a = point(scale, rail.point_at(a))?;
                let b = point(scale, rail.point_at(b))?;
                if a.distance(b) <= 1e-6 {
                    continue;
                }
                spans.push(Span {
                    id: format!("{}:{j}:{i}", rail.id),
                    a,
                    b,
                });
            }
        }
    }
    Habitat::new(
        point(scale, world.screen.min)?,
        point(scale, world.screen.max)?,
        spans,
    )
}

/// Whole physical screen, not the inset for the spider center. The ecology
/// retains pixel sizes/speeds regardless of the canonical spider scale.
pub fn habitat_from_continuous(
    world: spider_world::continuous::ContinuousWorld,
    scale: Scale,
) -> Result<Habitat, String> {
    let screen = world.screen();
    Habitat::continuous(point(scale, screen.min)?, point(scale, screen.max)?)
}

/// Read-only pre-motor observation for the future continuous brain host.
pub fn spider_from_free(
    runtime: &crate::free_runtime::FreeRuntime,
    scale: Scale,
) -> Result<Spider, String> {
    let body = runtime.simulation().body;
    let velocity = scale
        .vector_to_screen(CanonVec2::from_core(body.vel_world()))
        .map(eco_point)
        .map_err(|e| e.to_string())?;
    Ok(Spider {
        center: point(scale, body.pos)?,
        mouth: point(scale, runtime.mouth_position())?,
        velocity,
    })
}

pub fn prey_stimulus(eco: &Eco, prey: &Prey) -> ScreenStimulus {
    ScreenStimulus {
        id: prey.id,
        kind: match prey.kind {
            PreyKind::Ant => Kind::Ant,
            PreyKind::Fly => Kind::Fly,
        },
        pos: screen_point(prey.pos),
        vel: screen_point(prey.velocity),
        intensity: 1.0,
        novelty: eco.novelty(prey),
        age: prey.age_s(eco.tick()),
        size_px: prey.size_px,
        landed: prey.landed(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptureEvidence {
    pub kind: PreyKind,
    pub distance_px: f64,
    pub radius_px: f64,
    pub size_px: f64,
    pub max_size_px: f64,
    pub landed: bool,
}

pub struct EcoTick {
    pub brain: BrainTick,
    pub events: Vec<EcoEvent>,
    pub confirmed: Option<u64>,
    pub acknowledged: Option<u64>,
    pub rejected: Option<u64>,
    pub evidence: Option<CaptureEvidence>,
}
/// Owns both independent clocks. Only EcoSession can acknowledge consumption.
/// A failed tick is terminal; neither brain nor ecosystem silently resumes
/// after a partial failure.
pub struct EcoSession {
    host: BrainHost,
    eco: Eco,
    scale: Scale,
    pending: Option<u64>,
    failed: bool,
}
impl EcoSession {
    pub fn new(host: BrainHost, eco: Eco, scale: Scale) -> Result<Self, String> {
        if eco.tick() != 0 || !host.brain().trace().is_empty() {
            return Err("EcoSession requires fresh clocks".into());
        }
        habitat_from_world(host.world(), scale)?;
        Ok(Self {
            host,
            eco,
            scale,
            pending: None,
            failed: false,
        })
    }
    pub fn host(&self) -> &BrainHost {
        &self.host
    }
    /// Explicit recovery uses the same host policy, without advancing either clock.
    pub fn resume_spatial(&mut self) -> Result<(), String> {
        if self.failed {
            return Err("ecology session halted after failure".into());
        }
        self.host.resume_spatial()
    }
    pub fn ecology(&self) -> &Eco {
        &self.eco
    }
    pub fn tick(
        &mut self,
        external: &[ScreenStimulus],
        changes: &[ScreenWorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
    ) -> Result<EcoTick, String> {
        if self.failed {
            return Err("ecology session halted after failure".into());
        }
        let result = self.tick_inner(external, changes, hour, quiet, urgent);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn tick_inner(
        &mut self,
        external: &[ScreenStimulus],
        changes: &[ScreenWorldInput],
        hour: u8,
        quiet: bool,
        urgent: bool,
    ) -> Result<EcoTick, String> {
        if external
            .iter()
            .any(|s| s.id >= FIRST_PREY_ID || s.kind.prey())
        {
            return Err("external stimuli cannot impersonate ecology prey".into());
        }
        let habitat = habitat_from_world(self.host.world(), self.scale)?;
        let pose = self.host.pose();
        let velocity = self
            .scale
            .vector_to_screen(CanonVec2::from_core(
                Vec2::from_angle(pose.heading) * pose.speed,
            ))
            .map(eco_point)
            .map_err(|e| e.to_string())?;
        let spider = Spider {
            center: point(self.scale, pose.center.vec())?,
            mouth: point(self.scale, pose.mouth.vec())?,
            velocity,
        };
        let mut events = self.eco.advance(&habitat, spider)?;
        let mut stimuli = external.to_vec();
        stimuli.extend(self.eco.prey().iter().map(|p| prey_stimulus(&self.eco, p)));
        let acknowledged = self.pending.take();
        let brain = self.host.tick_screen(
            self.scale,
            &stimuli,
            changes,
            hour,
            quiet,
            urgent,
            acknowledged,
        )?;
        let mut confirmed = None;
        let mut rejected = None;
        let mut evidence = None;
        if let Some(id) = brain.decision.capture {
            let cfg = self.host.brain().temperament();
            let radius_px = self
                .scale
                .linear_to_screen(cfg.capture_radius * canonical_reach())
                .map_err(|e| e.to_string())?;
            let max_size_px = self
                .scale
                .linear_to_screen(cfg.max_prey_ratio * canonical_reach())
                .map_err(|e| e.to_string())?;
            // Capture uses exactly the same pre-tick mouth as the perception,
            // never the body pose after the motor tick. World changes suppress
            // capture requests in BrainHost itself.
            if changes.is_empty() {
                let proof = self
                    .eco
                    .prey()
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| CaptureEvidence {
                        kind: p.kind,
                        distance_px: p.pos.distance(spider.mouth),
                        radius_px,
                        size_px: p.size_px,
                        max_size_px,
                        landed: p.landed(),
                    });
                if let Some(event) = self.eco.capture(CaptureQuery {
                    id,
                    mouth: spider.mouth,
                    radius_px,
                    max_size_px,
                }) {
                    evidence = Some(proof.ok_or("confirmed capture without pre-tick evidence")?);
                    events.push(event);
                    confirmed = Some(id);
                    self.pending = Some(id);
                } else {
                    rejected = Some(id);
                }
            } else {
                rejected = Some(id);
            }
        }
        Ok(EcoTick {
            brain,
            events,
            confirmed,
            acknowledged,
            rejected,
            evidence,
        })
    }
}
