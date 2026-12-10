//! Opt-in ecological session for the J2c motor. Both clocks advance exactly
//! once even during preload/flight/recovery. Capture never uses a future pose.
use super::{eco_point, habitat_from_world, point, prey_stimulus, CaptureEvidence};
use crate::{
    brain_host::{
        jump_behavior::{BehaviorTick, JumpBrainHost},
        ScreenStimulus,
    },
    canonical_reach, CanonVec2, Scale, ScreenWorldInput,
};
use spider_core::Vec2;
use spider_eco::{CaptureQuery, Eco, EcoEvent, Spider, FIRST_PREY_ID};

pub struct JumpEcoTick {
    pub brain: BehaviorTick,
    pub events: Vec<EcoEvent>,
    pub confirmed: Option<u64>,
    pub acknowledged: Option<u64>,
    pub rejected: Option<u64>,
    pub evidence: Option<CaptureEvidence>,
}

pub struct JumpEcoSession {
    host: JumpBrainHost,
    eco: Eco,
    scale: Scale,
    pending: Option<u64>,
    failed: bool,
}

impl JumpEcoSession {
    pub fn new(host: JumpBrainHost, eco: Eco, scale: Scale) -> Result<Self, String> {
        if host.clock() != 0 || eco.tick() != 0 || !host.brain().trace().is_empty() {
            return Err("jump ecological session requires fresh clocks".into());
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
    pub fn host(&self) -> &JumpBrainHost {
        &self.host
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
    ) -> Result<JumpEcoTick, String> {
        if self.failed {
            return Err("jump ecological session halted after failure".into());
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
    ) -> Result<JumpEcoTick, String> {
        let clock = self.host.clock();
        if clock != self.eco.tick()
            || external
                .iter()
                .any(|s| s.id >= FIRST_PREY_ID || s.kind.prey())
        {
            return Err("jump ecological clock mismatch or external prey impersonation".into());
        }
        let changes = changes
            .iter()
            .cloned()
            .map(|c| self.scale.world_input_to_canon(c))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let mut stimuli = external
            .iter()
            .map(|s| s.to_canon(self.scale))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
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
        let capture_allowed =
            !self.host.jumping() && self.host.pending_inputs().is_empty() && changes.is_empty();
        let mut events = self.eco.advance(&habitat, spider)?;
        for prey in self.eco.prey() {
            stimuli.push(
                prey_stimulus(&self.eco, prey)
                    .to_canon(self.scale)
                    .map_err(|e| e.to_string())?,
            );
        }
        let acknowledged = self.pending.take();
        let brain =
            self.host
                .tick_canonical(&stimuli, &changes, hour, quiet, urgent, acknowledged)?;
        if brain.tick() != clock + 1
            || self.host.clock() != self.eco.tick()
            || brain.decision().tick != clock
        {
            return Err("jump ecological nonsequential tick".into());
        }
        let mut confirmed = None;
        let mut rejected = None;
        let mut evidence = None;
        if let Some(id) = brain.decision().capture {
            // The pre-tick was grounded, no deferred changes and the motor
            // actually executed a ground tick. Even the final jump tick is
            // ineligible; the next ordinary tick can request a real capture.
            if !capture_allowed || !matches!(&brain, BehaviorTick::Ground(_)) {
                return Err("capture requested on an ineligible jump/mutation tick".into());
            }
            let cfg = self.host.brain().temperament();
            let radius_px = self
                .scale
                .linear_to_screen(cfg.capture_radius * canonical_reach())
                .map_err(|e| e.to_string())?;
            let max_size_px = self
                .scale
                .linear_to_screen(cfg.max_prey_ratio * canonical_reach())
                .map_err(|e| e.to_string())?;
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
        }
        Ok(JumpEcoTick {
            brain,
            events,
            confirmed,
            acknowledged,
            rejected,
            evidence,
        })
    }
}
