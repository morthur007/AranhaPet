//! Host-only planar safety reserve. The certified motor and scheduler stay intact.
//! Accept a command only if its next tick AND a complete sampled Stop tail
//! preserve the host's existing 8 u margin. This is not a continuous proof.
use spider_core::{geometry::segment_distance, FrameReport, Simulation};
use spider_world::{
    continuous::ContinuousWorld,
    invariants::{body_is_in_safe_zone, foot_is_on_screen, foot_is_within_r_max},
    motor::{MotorController, MotorIntent, MotorPhase},
    World,
};

const MIN_GAP: f64 = 8.0;
const MAX_STOP_TICKS: usize = 240;
const MAX_FALLBACK_STOPS: u64 = 180;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarginStats {
    pub interventions: u64,
    pub stop_interventions: u64,
    pub preview_ticks: u64,
    pub max_stop_streak: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarginGuard {
    pub(crate) stats: MarginStats,
    stop_streak: u64,
}

// The legacy and continuous worlds share exactly the same motor reserve.
trait MotorBounds {
    fn accepts(&self, frame: &FrameReport) -> bool;
}

impl MotorBounds for World {
    fn accepts(&self, frame: &FrameReport) -> bool {
        body_is_in_safe_zone(self, frame.body.pos)
            && frame.legs.iter().all(|leg| {
                foot_is_on_screen(self, leg.foot_world)
                    && foot_is_within_r_max(frame.body.pos, leg.foot_world, self.r_max)
            })
    }
}

impl MotorBounds for ContinuousWorld {
    fn accepts(&self, frame: &FrameReport) -> bool {
        self.contains_center(frame.body.pos)
            && frame.legs.iter().all(|leg| {
                self.contains_foot(frame.body.pos, leg.foot_world)
                    && self.contains_ground(leg.hip_world)
                    && self.contains_ground(leg.joint_world)
                    && self.contains_ground(leg.ik_foot_world)
            })
    }
}

fn checked_frame(
    sim: &Simulation,
    frame: &FrameReport,
    world: &impl MotorBounds,
) -> Result<(), String> {
    if !frame.violations.is_empty() || !world.accepts(frame) {
        return Err(format!(
            "margin preflight physical/world tick {}: {:?}",
            frame.tick, frame.violations
        ));
    }
    for (a, b) in &sim.neighbor_pairs {
        let x = frame
            .legs
            .iter()
            .find(|l| &l.name == a)
            .ok_or("missing neighbor")?;
        let y = frame
            .legs
            .iter()
            .find(|l| &l.name == b)
            .ok_or("missing neighbor")?;
        for (p, q) in [
            (x.hip_world, x.joint_world),
            (x.joint_world, x.ik_foot_world),
        ] {
            for (r, s) in [
                (y.hip_world, y.joint_world),
                (y.joint_world, y.ik_foot_world),
            ] {
                let gap = segment_distance(p, q, r, s);
                if !gap.is_finite() || gap < MIN_GAP {
                    return Err(format!(
                        "margin preflight tick {} {a}/{b}: {gap:.12} < {MIN_GAP}",
                        frame.tick
                    ));
                }
            }
        }
    }
    Ok(())
}

// A Stop tail must finish in a settled posture. A timeout is a rejection,
// never evidence of safety. No speculative controller/simulation is published.
fn stop_tail(
    sim: &Simulation,
    motor: &MotorController,
    world: &impl MotorBounds,
    work: &mut u64,
) -> Result<(), String> {
    if motor.phase() == MotorPhase::Walking && sim.turn_entry().settled {
        return Ok(());
    }
    let mut sim = sim.clone();
    let mut motor = motor.clone();
    for i in 0..=MAX_STOP_TICKS {
        if motor.phase() == MotorPhase::Walking && sim.turn_entry().settled {
            return Ok(());
        }
        if i == MAX_STOP_TICKS {
            break;
        }
        *work += 1;
        let frame = motor.step(&mut sim, MotorIntent::Stop)?;
        checked_frame(&sim, &frame, world)?;
    }
    Err("margin preflight Stop tail did not settle".into())
}

fn alternatives(intent: MotorIntent) -> Vec<MotorIntent> {
    let mut out = vec![intent];
    match intent {
        MotorIntent::Walk { v, omega } => {
            // Reduce yaw first, then translation too. The real motor still
            // enforces acceleration and all gait/turn transitions.
            out.extend([
                MotorIntent::Walk {
                    v,
                    omega: omega * 0.5,
                },
                MotorIntent::Walk { v, omega: 0.0 },
                MotorIntent::Walk {
                    v: v * 0.75,
                    omega: omega * 0.5,
                },
                MotorIntent::Walk {
                    v: v * 0.5,
                    omega: 0.0,
                },
                MotorIntent::Walk {
                    v: v.min(45.0),
                    omega: 0.0,
                },
                MotorIntent::Stop,
            ]);
        }
        MotorIntent::Turn { omega } => out.extend([
            MotorIntent::Turn { omega: omega * 0.5 },
            MotorIntent::Turn {
                omega: omega * 0.25,
            },
            MotorIntent::Stop,
        ]),
        MotorIntent::Stop => {}
    }
    let mut unique = Vec::with_capacity(out.len());
    for candidate in out {
        if !unique.contains(&candidate) {
            unique.push(candidate);
        }
    }
    unique
}

impl MarginGuard {
    pub(crate) fn step(
        &mut self,
        sim: &mut Simulation,
        motor: &mut MotorController,
        intent: MotorIntent,
        world: &World,
    ) -> Result<(FrameReport, MotorIntent), String> {
        self.step_with_bounds(sim, motor, intent, world)
            .map(|(frame, applied, _)| (frame, applied))
    }

    pub fn stats(&self) -> MarginStats {
        self.stats
    }

    /// Same 8 u reserve and full sampled Stop tail as the legacy host.
    /// This checks planar geometry; the caller still owns spatial validation.
    pub fn step_continuous(
        &mut self,
        sim: &mut Simulation,
        motor: &mut MotorController,
        intent: MotorIntent,
        world: &ContinuousWorld,
    ) -> Result<(FrameReport, MotorIntent), String> {
        self.step_continuous_detailed(sim, motor, intent, world)
            .map(|(frame, applied, _)| (frame, applied))
    }

    /// Same candidate order, gates and accounting, with rejection evidence
    /// retained even when a later alternative succeeds.
    pub fn step_continuous_detailed(
        &mut self,
        sim: &mut Simulation,
        motor: &mut MotorController,
        intent: MotorIntent,
        world: &ContinuousWorld,
    ) -> Result<(FrameReport, MotorIntent, Vec<String>), String> {
        self.step_with_bounds(sim, motor, intent, world)
    }

    pub fn validate_continuous(
        sim: &Simulation,
        frame: &FrameReport,
        world: &ContinuousWorld,
    ) -> Result<(), String> {
        checked_frame(sim, frame, world)
    }

    fn step_with_bounds(
        &mut self,
        sim: &mut Simulation,
        motor: &mut MotorController,
        intent: MotorIntent,
        world: &impl MotorBounds,
    ) -> Result<(FrameReport, MotorIntent, Vec<String>), String> {
        let mut errors = Vec::new();
        let mut work = 0;
        for candidate in alternatives(intent) {
            let mut next_sim = sim.clone();
            let mut next_motor = motor.clone();
            work += 1;
            let frame = match next_motor.step(&mut next_sim, candidate).and_then(|f| {
                checked_frame(&next_sim, &f, world)?;
                stop_tail(&next_sim, &next_motor, world, &mut work)?;
                Ok(f)
            }) {
                Ok(f) => f,
                Err(e) => {
                    errors.push(format!("{candidate:?}: {e}"));
                    continue;
                }
            };
            let intervened = candidate != intent;
            let stopped = intervened && candidate == MotorIntent::Stop;
            let streak = if stopped { self.stop_streak + 1 } else { 0 };
            if streak > MAX_FALLBACK_STOPS {
                return Err(format!(
                    "margin preflight stalled at tick {}: {errors:?}",
                    sim.tick + 1
                ));
            }
            self.stats.interventions += u64::from(intervened);
            self.stats.stop_interventions += u64::from(stopped);
            self.stats.preview_ticks += work;
            self.stats.max_stop_streak = self.stats.max_stop_streak.max(streak);
            self.stop_streak = streak;
            *sim = next_sim;
            *motor = next_motor;
            return Ok((frame, candidate, errors));
        }
        Err(format!(
            "margin preflight rejected tick {} body={:?} phase={:?} intent={intent:?}: {errors:?}",
            sim.tick + 1,
            sim.body,
            motor.phase()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spider_core::{Body, BodyLimits, Vec2};
    use spider_world::{Rect, WorldConfig};
    use std::path::Path;

    fn fixture() -> (World, Simulation, MotorController) {
        let species = crate::scenario::load_species(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron"),
        )
        .unwrap();
        let world = World::build(
            WorldConfig {
                screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0)).unwrap(),
                windows: vec![],
                rail_offset: 0.0,
                margin_extra: 10.0,
            },
            spider_world::calculate_r_max(&species.gait.legs),
        )
        .unwrap();
        let sim = Simulation::new(
            Body::new(Vec2::new(world.safe_zone.max.x - 0.01, 900.0), 0.0),
            BodyLimits {
                max_accel: species.nav.max_accel,
                max_decel: species.nav.max_decel,
                max_omega: species.nav.max_omega,
            },
            species.gait,
            1.0 / 60.0,
        )
        .unwrap();
        let motor = MotorController::new(species.nav.motor.unwrap(), &sim).unwrap();
        (world, sim, motor)
    }

    #[test]
    fn boundary_rejects_walk_and_commits_real_stop_only() {
        let (world, mut sim, mut motor) = fixture();
        let pos = sim.body.pos;
        let mut guard = MarginGuard::default();
        let (frame, intent) = guard
            .step(
                &mut sim,
                &mut motor,
                MotorIntent::Walk {
                    v: 45.0,
                    omega: 0.0,
                },
                &world,
            )
            .unwrap();
        assert_eq!(intent, MotorIntent::Stop);
        assert_eq!(frame.tick, 1);
        assert_eq!(sim.body.pos, pos);
        assert_eq!(guard.stats.stop_interventions, 1);
        checked_frame(&sim, &frame, &world).unwrap();
    }

    #[test]
    fn double_failure_does_not_commit_motor_or_simulation() {
        let (mut world, mut sim, mut motor) = fixture();
        world.safe_zone.max.x -= 1.0;
        let before = sim.trajectory_hash();
        let old_motor = motor.clone();
        let mut guard = MarginGuard::default();
        assert!(guard
            .step(&mut sim, &mut motor, MotorIntent::Stop, &world)
            .is_err());
        assert_eq!(sim.tick, 0);
        assert_eq!(sim.trajectory_hash(), before);
        assert_eq!(motor, old_motor);
        assert_eq!(guard, MarginGuard::default());
    }

    #[test]
    fn eight_unit_margin_is_not_the_six_unit_physical_limit() {
        let (world, mut sim, _) = fixture();
        let mut frame = sim.initial_frame().unwrap();
        let (a, b) = &sim.neighbor_pairs[0];
        let x = frame.legs.iter_mut().find(|l| &l.name == a).unwrap();
        x.hip_world = Vec2::new(1000.0, 900.0);
        x.joint_world = Vec2::new(1010.0, 900.0);
        x.ik_foot_world = Vec2::new(1020.0, 900.0);
        let y = frame.legs.iter_mut().find(|l| &l.name == b).unwrap();
        y.hip_world = Vec2::new(1000.0, 907.7113939522684);
        y.joint_world = Vec2::new(1010.0, 907.7113939522684);
        y.ik_foot_world = Vec2::new(1020.0, 907.7113939522684);
        let error = checked_frame(&sim, &frame, &world).unwrap_err();
        assert!(error.contains("7.711393"), "{error}");
    }
}
