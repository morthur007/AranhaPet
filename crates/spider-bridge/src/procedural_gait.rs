//! Flat-world motor. Commands are world-space canonical u/s and clockwise rad/s.
use crate::{
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
};
use spider_core::{
    biomechanics::{
        capsule_ellipsoid_gap, segment_distance, solve_leg, BodyPose3D, Frame3D, LegGeometry,
    },
    geometry::{convex_hull, point_in_convex_polygon},
    vec3::Vec3,
    Vec2,
};
use std::{f64::consts::TAU, path::Path};

pub const DT: f64 = 1.0 / 240.0;
pub const LAB_ACCELERATION_S: f64 = 0.2;
const CREEP_FRACTION: f64 = 0.20;
const EPS: f64 = 1e-8;
const TURN_EXCURSION: f64 = 0.23;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Species {
    Phidippus,
    Trochosa,
    Latrodectus,
}

impl Species {
    pub const ALL: [Self; 3] = [Self::Phidippus, Self::Trochosa, Self::Latrodectus];

    pub const fn top_speed_bl_s(self) -> f64 {
        match self {
            Self::Phidippus => 2.4,
            Self::Trochosa => 5.8,
            Self::Latrodectus => 1.8,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Phidippus => "phidippus_regius",
            Self::Trochosa => "trochosa_ruricola",
            Self::Latrodectus => "latrodectus_occidentalis",
        }
    }

    fn profile(self) -> GaitProfile {
        // Functional, provisional rates in canonical units per REAL second.
        // A5/A6 remain research references, not a mandatory speed target.
        match self {
            Self::Phidippus => GaitProfile::new(
                self.top_speed_bl_s() * REFERENCE_L,
                2.6,
                Vec2::new(38.0, 10.0),
                0.62,
                9.0,
                Vec2::new(35.0, 7.5),
                (12.0, 14.0, 0.50),
            ),
            Self::Trochosa => GaitProfile::new(
                self.top_speed_bl_s() * REFERENCE_L,
                3.8,
                Vec2::new(57.5, 37.0),
                0.54,
                7.5,
                Vec2::new(43.0, 26.0),
                (9.5, 18.0, 0.60),
            ),
            Self::Latrodectus => GaitProfile::new(
                self.top_speed_bl_s() * REFERENCE_L,
                1.6,
                Vec2::new(76.8, 23.0),
                0.61,
                12.0,
                Vec2::new(64.0, 17.0),
                (8.2, 8.0, 0.45),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GaitProfile {
    pub max_speed: f64,
    pub max_yaw: f64,
    pub wavelength: Vec2,
    pub duty_factor: f64,
    pub lift: f64,
    pub excursion: Vec2,
    turn_step_deg: f64,
    pub max_cadence_hz: f64,
    lateral_ratio: f64,
}

impl GaitProfile {
    // Express the displacement as a fraction of the directional workspace.
    fn excursion_fraction(self, delta: Vec2, yaw: f64) -> f64 {
        let local = delta.rotate(-yaw);
        (local.x / self.excursion.x).hypot(local.y / self.excursion.y)
    }

    const fn new(
        max_speed: f64,
        max_yaw: f64,
        wavelength: Vec2,
        duty_factor: f64,
        lift: f64,
        excursion: Vec2,
        turn: (f64, f64, f64),
    ) -> Self {
        let (turn_step_deg, max_cadence_hz, lateral_ratio) = turn;
        Self {
            max_speed,
            max_yaw,
            wavelength,
            duty_factor,
            lift,
            excursion,
            turn_step_deg,
            max_cadence_hz,
            lateral_ratio,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct GroundCommand {
    pub velocity: Vec2,
    pub yaw_rate: f64,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Swing {
    group: usize,
    progress: f64,
    cadence: f64,
    start: [Vec3; 8],
    recovery_lift: Option<f64>,
    end: [Vec2; 8],
}

impl Swing {
    fn foot(self, leg: usize, lift: f64) -> Vec3 {
        let phase = self.progress.min(1.0);
        // Slight pair-specific timing within swing, without changing contact
        // onset or touchdown. Recovery retains its original checked curve.
        let (stagger, amplitude) = if self.recovery_lift.is_some() {
            (0.0, 1.0)
        } else {
            (
                [-0.12, -0.04, 0.04, 0.12][leg % 4],
                [0.94, 1.04, 1.06, 0.96][leg % 4],
            )
        };
        let t = phase + stagger * phase * (1.0 - phase);
        let ease = t * t * (3.0 - 2.0 * t);
        let arch = 4.0 * t * (1.0 - t) * amplitude;
        Vec3::from_xy(
            self.start[leg].xy().lerp(self.end[leg], ease),
            self.start[leg].z * (1.0 - ease) + self.recovery_lift.unwrap_or(lift) * arch * arch,
        )
    }
}

pub struct ProceduralGait {
    rig: ResearchRig,
    diagonal_cadence_boost: f64,
    profile: GaitProfile,
    group: [usize; 8],
    turn_radius: f64,
    frame: Frame3D,
    filtered: GroundCommand,
    actual: GroundCommand,
    next_group: usize,
    until_step: f64,
    swing: Option<Swing>,
    limited: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct GaitSnapshot {
    frame: Frame3D,
    filtered: GroundCommand,
    actual: GroundCommand,
    next_group: usize,
    until_step: f64,
    swing: Option<Swing>,
    limited: bool,
}

impl ProceduralGait {
    pub(crate) fn snapshot(&self) -> GaitSnapshot {
        GaitSnapshot {
            frame: self.frame.clone(),
            filtered: self.filtered,
            actual: self.actual,
            next_group: self.next_group,
            until_step: self.until_step,
            swing: self.swing,
            limited: self.limited,
        }
    }

    pub(crate) fn snapshot_frame_valid(&self, frame: &Frame3D) -> bool {
        let body = frame.body;
        frame.legs.len() == self.rig.legs.len()
            && frame.issues.is_empty()
            && body.origin.is_finite()
            && [
                body.yaw,
                body.pitch,
                body.roll,
                body.abdomen_pitch,
                body.abdomen_yaw,
            ]
            .into_iter()
            .all(f64::is_finite)
            && frame.legs.iter().zip(&self.rig.legs).all(|(leg, model)| {
                leg.name == model.name
                    && leg.anatomy == model.anatomy
                    && leg.target.is_finite()
                    && leg.geometry.as_ref().is_ok_and(|g| {
                        g.reach_margin.is_finite() && g.joints.iter().all(|p| p.is_finite())
                    })
            })
    }

    pub(crate) fn restore_snapshot(&mut self, state: GaitSnapshot) -> Result<(), String> {
        if !self.snapshot_frame_valid(&state.frame)
            || state.next_group > 1
            || !state.until_step.is_finite()
            || !state.filtered.velocity.is_finite()
            || !state.actual.velocity.is_finite()
            || !state.filtered.yaw_rate.is_finite()
            || !state.actual.yaw_rate.is_finite()
            || state.swing.is_some_and(|s| {
                s.group > 1
                    || !(0.0..=1.0).contains(&s.progress)
                    || !s.cadence.is_finite()
                    || s.start.iter().any(|p| !p.is_finite())
                    || s.end.iter().any(|p| !p.is_finite())
                    || s.recovery_lift.is_some_and(|v| !v.is_finite())
            })
        {
            return Err("invalid saved gait state".into());
        }
        self.frame = state.frame;
        self.filtered = state.filtered;
        self.actual = state.actual;
        self.next_group = state.next_group;
        self.until_step = state.until_step;
        self.swing = state.swing;
        self.limited = state.limited;
        Ok(())
    }
}

impl ProceduralGait {
    pub fn load(root: &Path, species: Species) -> Result<Self, String> {
        Self::load_taxon(root, crate::biology::Taxon::legacy(species))
    }
    pub(crate) fn load_taxon(root: &Path, taxon: crate::biology::Taxon) -> Result<Self, String> {
        use crate::biology::Taxon;
        let species = taxon.controller();
        let root = root.join("species");
        let file = format!("{}.ron", taxon.rig_id());
        let morphology = Morphology::load(&root.join("morphology").join(&file))?;
        let model = RigModel::load(&root.join("rigs").join(&file))?;
        let limits = AuditLimits::load(&root.join("biomechanics/generic.ron"))?;
        let rig = if taxon.novel() {
            // Search only declared neutral-posture hypotheses. Anatomy and
            // existing static clearances remain fixed; no generic fallback.
            let mut accepted = None;
            let mut last = String::new();
            'poses: for angles in [
                model.pairs.map(|p| p.azimuth_deg),
                [43.0, 75.0, 105.0, 140.0],
                [35.0, 70.0, 110.0, 150.0],
                [40.0, 78.0, 112.0, 146.0],
                [48.0, 82.0, 116.0, 155.0],
            ] {
                for extension in [0.74, 0.70, 0.78, 0.81] {
                    for root_x in [
                        [0.75, 0.25, -0.25, -0.75],
                        [0.84, 0.28, -0.28, -0.84],
                        [0.90, 0.30, -0.30, -0.90],
                    ] {
                        let mut candidate = model.clone();
                        for ((pair, angle), root) in
                            candidate.pairs.iter_mut().zip(angles).zip(root_x)
                        {
                            pair.azimuth_deg = angle;
                            pair.extension = extension;
                            pair.root_x_fraction = root;
                        }
                        match ResearchRig::build(&morphology, &candidate, REFERENCE_L, limits) {
                            Ok(r) => {
                                accepted = Some(r);
                                break 'poses;
                            }
                            Err(e) => last = e,
                        }
                    }
                }
            }
            accepted.ok_or_else(|| {
                format!("{}: no admissible I6 neutral pose: {last}", taxon.rig_id())
            })?
        } else {
            ResearchRig::build(&morphology, &model, REFERENCE_L, limits)?
        };
        let group = rig
            .legs
            .iter()
            .map(|leg| match leg.planar.group.as_str() {
                "A" => Ok(0),
                "B" => Ok(1),
                _ => Err("unknown tetrad"),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let group: [usize; 8] = group.try_into().map_err(|_| "expected eight legs")?;
        if group.iter().filter(|&&g| g == 0).count() != 4 {
            return Err("expected two tetrads".into());
        }
        let turn_radius = rig
            .legs
            .iter()
            .map(|leg| leg.home.len())
            .fold(0.0, f64::max);
        let profile = match taxon {
            Taxon::MaratusMale | Taxon::MaratusFemale => GaitProfile::new(
                1.9 * REFERENCE_L,
                3.0,
                Vec2::new(30.0, 14.0),
                0.64,
                7.0,
                Vec2::new(24.0, 10.0),
                (9.0, 13.0, 0.58),
            ),
            Taxon::Misumena => GaitProfile::new(
                1.25 * REFERENCE_L,
                1.9,
                Vec2::new(27.0, 27.0),
                0.67,
                6.0,
                Vec2::new(22.0, 22.0),
                (7.0, 9.0, 1.0),
            ),
            _ => species.profile(),
        };
        Ok(Self {
            diagonal_cadence_boost: if species == Species::Phidippus {
                0.4
            } else {
                0.0
            },
            frame: rig.frame.clone(),
            rig,
            group,
            profile,
            turn_radius,
            filtered: GroundCommand::default(),
            actual: GroundCommand::default(),
            next_group: 0,
            until_step: 0.0,
            swing: None,
            limited: false,
        })
    }

    pub fn rig(&self) -> &ResearchRig {
        &self.rig
    }
    pub fn profile(&self) -> GaitProfile {
        self.profile
    }
    pub fn frame(&self) -> &Frame3D {
        &self.frame
    }
    pub fn actual(&self) -> GroundCommand {
        self.actual
    }
    pub fn limited(&self) -> bool {
        self.limited
    }

    pub fn reset(&mut self) {
        self.frame = self.rig.frame.clone();
        self.filtered = GroundCommand::default();
        self.actual = GroundCommand::default();
        self.next_group = 0;
        self.until_step = 0.0;
        self.swing = None;
        self.limited = false;
    }

    /// Duration of one laboratory tick in elapsed seconds.
    pub fn lab_tick_seconds(&self) -> f64 {
        DT
    }

    /// One physical tick, identical for all species and callers.
    pub fn step_lab(&mut self, command: GroundCommand) -> Result<&Frame3D, String> {
        self.step_lab_in(command, |_, _| true)
    }

    pub(crate) fn step_lab_in(
        &mut self,
        command: GroundCommand,
        clear: impl Fn(Vec2, Vec2) -> bool,
    ) -> Result<&Frame3D, String> {
        self.step_skill_in(command, LAB_ACCELERATION_S, clear)
    }

    pub(crate) fn step_skill_in(
        &mut self,
        command: GroundCommand,
        acceleration_s: f64,
        clear: impl Fn(Vec2, Vec2) -> bool,
    ) -> Result<&Frame3D, String> {
        self.advance(command, acceleration_s, clear)
    }

    /// Rebase a settled gait after the airborne controller lands.
    pub(crate) fn translate_ground(&mut self, offset: Vec2) {
        let translation = Vec3::from_xy(offset, 0.0);
        self.frame.body.origin = self.frame.body.origin + translation;
        for leg in &mut self.frame.legs {
            leg.target = leg.target + translation;
            if let Ok(geometry) = &mut leg.geometry {
                geometry.joints = geometry.joints.map(|joint| joint + translation);
            }
        }
    }

    /// Rigid transform for initialization of controlled encounter fixtures only.
    pub(crate) fn rotate_settled_ground(&mut self, yaw: f64) {
        let origin = self.frame.body.origin;
        let delta = yaw - self.frame.body.yaw;
        let rotate = |p: Vec3| origin + (p - origin).rotate(0.0, 0.0, delta);
        self.frame.body.yaw = yaw;
        for leg in &mut self.frame.legs {
            leg.target = rotate(leg.target);
            if let Ok(geometry) = &mut leg.geometry {
                geometry.joints = geometry.joints.map(rotate);
            }
        }
    }

    pub fn step(&mut self, command: GroundCommand) -> Result<&Frame3D, String> {
        self.advance(command, 0.25, |_, _| true)
    }

    /// Directional speed envelope; translation stays independent of yaw.
    pub fn velocity_limit(&self, direction: Vec2) -> f64 {
        let p = self.profile;
        let d = direction.normalized_or_zero().rotate(-self.frame.body.yaw);
        let longitudinal = if d.x < 0.0 { 0.75 } else { 1.0 };
        let fraction = (d.x / longitudinal).hypot(d.y / p.lateral_ratio);
        p.max_speed / fraction.max(1.0)
    }

    fn advance(
        &mut self,
        command: GroundCommand,
        acceleration_s: f64,
        clear: impl Fn(Vec2, Vec2) -> bool,
    ) -> Result<&Frame3D, String> {
        let p = self.profile;
        if !command.velocity.is_finite()
            || !command.velocity.len().is_finite()
            || !command.yaw_rate.is_finite()
        {
            return Err("nonfinite ground command".into());
        }
        if let Some(swing) = self.swing.filter(|swing| swing.recovery_lift.is_some()) {
            return self.recovery_tick(swing);
        }
        let target = command.velocity.normalized_or_zero()
            * command
                .velocity
                .len()
                .min(self.velocity_limit(command.velocity));
        let velocity_delta = target - self.filtered.velocity;
        let yaw_delta = command.yaw_rate.clamp(-p.max_yaw, p.max_yaw) - self.filtered.yaw_rate;
        // The same vector acceleration limit applies to changes in direction.
        // Keep the nominal braking and yaw response when retiming translation.
        let acceleration_step = p.max_speed * DT / acceleration_s;
        let velocity_step = if target.len() < self.filtered.velocity.len() {
            (4.0 * p.max_speed * DT).max(acceleration_step)
        } else {
            acceleration_step
        };
        let filtered = GroundCommand {
            velocity: self.filtered.velocity
                + velocity_delta.normalized_or_zero() * velocity_delta.len().min(velocity_step),
            yaw_rate: self.filtered.yaw_rate
                + yaw_delta.clamp(-4.0 * p.max_yaw * DT, 4.0 * p.max_yaw * DT),
        };
        let equivalent_speed = filtered.velocity.len() + filtered.yaw_rate.abs() * self.turn_radius;
        if self.swing.is_none()
            && equivalent_speed <= EPS
            && target.len() <= EPS
            && command.yaw_rate.abs() <= EPS
        {
            return Ok(self.idle_tick());
        }
        let old = self.frame.body;
        let local_velocity = filtered.velocity.rotate(-old.yaw);
        let direction = local_velocity.normalized_or_zero();
        let diagonal = 2.0 * (direction.x * direction.y).abs();
        let speed_fraction = filtered.velocity.len() / p.max_speed;
        // Above creep, cadence is proportional to speed. The resulting
        // v / cadence is the full-speed stride for the selected direction.
        let pace = speed_fraction.max(CREEP_FRACTION);
        let forward_at_max = p.max_speed / p.wavelength.x;
        let forward_cadence = (1.5 + direction.x.abs() * (forward_at_max - 1.5)) * pace;
        let lateral = direction.y.abs();
        let lateral_cadence =
            p.max_speed * lateral * pace / (p.wavelength.y * (0.5 + 0.5 * lateral));
        let diagonal_cadence = forward_at_max * (1.0 + self.diagonal_cadence_boost) * pace;
        let yaw_speed = filtered.yaw_rate.abs();
        let tangential_speed = yaw_speed * self.turn_radius;
        let turn_fraction = yaw_speed / p.max_yaw;
        let turn_cadence = turn_fraction.max(CREEP_FRACTION) * p.max_yaw * p.duty_factor
            / p.turn_step_deg.to_radians();
        // Use the longer angular step near a pivot. As translation dominates,
        // return to the placement and cadence used for a travelling curve.
        let pivot = if tangential_speed > EPS {
            (1.0 - filtered.velocity.len() / (0.35 * tangential_speed)).max(0.0)
        } else {
            0.0
        };
        let travel_cadence =
            forward_cadence.hypot(lateral_cadence + tangential_speed / p.wavelength.y);
        let diagonal_weight = diagonal * (1.0 - 2.5 * yaw_speed / p.max_yaw).max(0.0);
        let travel_cadence = travel_cadence + (diagonal_cadence - travel_cadence) * diagonal_weight;
        let cadence =
            (travel_cadence + (turn_cadence - travel_cadence) * pivot).min(p.max_cadence_hz);
        let mut until_step = (self.until_step - cadence * DT).max(0.0);
        let mut swing = self.swing.map(|mut s| {
            s.progress += cadence.max(s.cadence * 0.5) * DT / (1.0 - p.duty_factor);
            s
        });
        let mut next_group = self.next_group;
        // On reversal, let the old support absorb the remaining momentum
        // before committing a new landing point in the requested direction.
        let aligned = filtered.velocity.dot(target) > EPS * EPS
            || filtered.yaw_rate * command.yaw_rate > EPS * EPS;
        if swing.is_none() && aligned && equivalent_speed > EPS && until_step == 0.0 {
            let duration = (1.0 - p.duty_factor) / cadence;
            let ahead = duration + p.duty_factor / (2.0 * cadence);
            let start = std::array::from_fn(|i| self.frame.legs[i].target);
            let neutral: [Vec2; 8] =
                std::array::from_fn(|i| old.origin.xy() + self.rig.legs[i].home.rotate(old.yaw));
            let proposed = std::array::from_fn(|i| {
                let home = self.rig.legs[i].home;
                let current = neutral[i];
                let advance = filtered.velocity * ahead;
                let turn = filtered.yaw_rate * ahead;
                let offset = advance + home.rotate(old.yaw + turn) - home.rotate(old.yaw);
                let local = offset.rotate(-old.yaw);
                let lateral_room = p.excursion.y + 0.45 * p.excursion.x * diagonal_weight;
                let travel_fraction = (local.x / p.excursion.x).hypot(local.y / lateral_room);
                let travel_offset = offset * (0.9 / travel_fraction).min(1.0);
                let pivot_offset = advance
                    * (0.9 / p.excursion_fraction(advance, old.yaw)).min(1.0)
                    + home.rotate(old.yaw + turn.clamp(-TURN_EXCURSION, TURN_EXCURSION))
                    - home.rotate(old.yaw);
                current + travel_offset.lerp(pivot_offset, pivot)
            });
            let com = old.origin.xy() + self.rig.com.rotate(old.yaw);
            let targets = |scale| std::array::from_fn(|i| neutral[i].lerp(proposed[i], scale));
            let mut end = proposed;
            if !self.supports(next_group, &end, com) {
                let (mut safe, mut rejected) = (0.0, 1.0);
                for _ in 0..8 {
                    let middle = (safe + rejected) * 0.5;
                    if self.supports(next_group, &targets(middle), com) {
                        safe = middle;
                    } else {
                        rejected = middle;
                    }
                }
                end = targets(safe * 0.95);
            }
            swing = Some(Swing {
                group: next_group,
                progress: 0.0,
                cadence,
                start,
                recovery_lift: None,
                end,
            });
            until_step = 0.5;
            next_group ^= 1;
        }

        // A bounded check of the current pose only. If a stance foot runs
        // short of excursion, let the swing finish while slowing the body.
        for scale in [1.0, 0.5, 0.0] {
            let mut body = old;
            body.origin = old.origin + Vec3::from_xy(filtered.velocity * (DT * scale), 0.0);
            if !clear(old.origin.xy(), body.origin.xy()) {
                continue;
            }
            body.yaw = old.yaw + filtered.yaw_rate * DT * scale;
            // Keep heading continuous for downstream odometry and turn tests.
            let feet = std::array::from_fn(|i| match swing {
                Some(s) if self.group[i] == s.group => s.foot(i, p.lift),
                _ => self.frame.legs[i].target,
            });
            let stance: [bool; 8] = std::array::from_fn(|i| {
                swing.is_none_or(|s| self.group[i] != s.group || s.progress >= 1.0)
            });
            // Very small suspension motion, validated by the same IK and
            // contacts. Keep a neutral fallback at the same velocity.
            let activity = swing.map_or(0.0, |s| {
                let t = s.progress.clamp(0.0, 1.0);
                4.0 * t * (1.0 - t)
            });
            let side = if swing.is_some_and(|s| s.group == 1) {
                -1.0
            } else {
                1.0
            };
            let intensity = (filtered.velocity.len() / p.max_speed
                + filtered.yaw_rate.abs() / p.max_yaw)
                .clamp(0.0, 1.0)
                * scale;
            let blend = 1.0 - (-DT / 0.025).exp();
            let mut expressive = body;
            expressive.origin.z += blend
                * (self.rig.height + self.rig.body_length_u * 0.003 * activity * intensity
                    - body.origin.z);
            expressive.pitch += blend * (0.008 * activity * intensity - body.pitch);
            expressive.roll += blend * (0.012 * side * activity * intensity - body.roll);
            body.origin.z = self.rig.height;
            body.pitch = 0.0;
            body.roll = 0.0;
            let Some((body, geometry, clearance)) =
                [expressive, body].into_iter().find_map(|pose| {
                    self.solve_pose(pose, feet, swing)
                        .map(|(geometry, clearance)| (pose, geometry, clearance))
                })
            else {
                continue;
            };
            self.install_pose(body, feet, stance, geometry, clearance);
            self.filtered = filtered;
            self.actual = GroundCommand {
                velocity: filtered.velocity * scale,
                yaw_rate: filtered.yaw_rate * scale,
            };
            self.limited = scale < 1.0;
            self.swing = swing.filter(|s| s.progress < 1.0);
            self.until_step = until_step;
            self.next_group = next_group;
            return Ok(&self.frame);
        }
        // A turn or a braking transition can trap a planned swing at the
        // edge of the kinematic envelope. Recover with the body held in
        // place and the other tetrad planted throughout.
        if let Some(recovery) = self.plan_recovery() {
            return self.recovery_tick(recovery);
        }
        Err(format!(
            "{}: no admissible ground pose at tick {}",
            self.rig.scientific_name,
            self.frame.tick + 1
        ))
    }

    fn idle_tick(&mut self) -> &Frame3D {
        self.filtered = GroundCommand::default();
        self.actual = GroundCommand::default();
        self.until_step = 0.0;
        self.limited = false;
        // Slow postural movement, with all eight targets anchored. A failed
        // pose is skipped, never shown as a fictitious change of contact.
        if self.frame.tick.is_multiple_of(4) {
            let time = self.frame.tick as f64 * DT;
            let mut body = self.frame.body;
            body.origin.z =
                self.rig.height + self.rig.body_length_u * 0.0018 * (TAU * 0.7 * time).sin();
            body.pitch = 0.004 * (TAU * 0.7 * time).sin();
            body.roll = 0.0025 * (TAU * 0.47 * time).sin();
            let feet = std::array::from_fn(|i| self.frame.legs[i].target);
            if let Some((geometry, clearance)) = self.solve_pose(body, feet, None) {
                self.install_pose(body, feet, [true; 8], geometry, clearance);
                return &self.frame;
            }
        }
        self.frame.tick += 1;
        self.frame.max_foot_speed = 0.0;
        self.frame.max_segment_delta_rad = 0.0;
        &self.frame
    }

    fn plan_recovery(&self) -> Option<Swing> {
        let body = self.frame.body;
        let start = std::array::from_fn(|i| self.frame.legs[i].target);
        let end =
            std::array::from_fn(|i| body.origin.xy() + self.rig.legs[i].home.rotate(body.yaw));
        let first = self.swing.map_or(self.next_group, |swing| swing.group);
        for group in [first, first ^ 1] {
            if self.swing.is_some_and(|swing| swing.group != group) {
                continue;
            }
            let plant = start.map(Vec3::xy);
            let old = self.swing.map_or(plant, |swing| swing.end);
            for end in [end, std::array::from_fn(|i| old[i].lerp(end[i], 0.5)), old] {
                for lift in [0.55, 0.25, 0.08, 0.0] {
                    if lift == 0.0 && self.swing.is_none() {
                        continue;
                    }
                    let candidate = Swing {
                        group,
                        start,
                        end,
                        progress: 0.0,
                        cadence: 0.0,
                        recovery_lift: Some(self.profile.lift * lift),
                    };
                    if (1..=8).all(|step| {
                        let swing = Swing {
                            progress: f64::from(step) / 8.0,
                            ..candidate
                        };
                        let feet = self.recovery_feet(swing);
                        self.solve_pose(body, feet, Some(swing)).is_some()
                    }) {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }

    fn recovery_feet(&self, swing: Swing) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            if self.group[i] == swing.group {
                swing.foot(i, self.profile.lift)
            } else {
                self.frame.legs[i].target
            }
        })
    }

    fn recovery_tick(&mut self, mut swing: Swing) -> Result<&Frame3D, String> {
        swing.progress = (swing.progress + 0.125).min(1.0);
        let body = self.frame.body;
        let feet = self.recovery_feet(swing);
        let stance = std::array::from_fn(|i| self.group[i] != swing.group || swing.progress == 1.0);
        let (geometry, clearance) = self
            .solve_pose(body, feet, Some(swing))
            .ok_or("gait recovery lost its validated support")?;
        self.install_pose(body, feet, stance, geometry, clearance);
        self.filtered = GroundCommand::default();
        self.actual = GroundCommand::default();
        self.limited = true;
        self.swing = (swing.progress < 1.0).then_some(swing);
        self.until_step = 0.0;
        self.next_group = swing.group ^ 1;
        Ok(&self.frame)
    }

    fn install_pose(
        &mut self,
        body: spider_core::biomechanics::BodyPose3D,
        feet: [Vec3; 8],
        stance: [bool; 8],
        geometry: [LegGeometry; 8],
        clearance: f64,
    ) {
        self.frame.tick += 1;
        self.frame.body = body;
        self.frame.min_reach_margin = geometry.iter().map(|g| g.reach_margin).reduce(f64::min);
        self.frame.min_capsule_clearance = Some(clearance);
        self.frame.max_foot_speed = 0.0;
        self.frame.max_segment_delta_rad = 0.0;
        for (i, leg) in self.frame.legs.iter_mut().enumerate() {
            self.frame.max_foot_speed =
                self.frame.max_foot_speed.max(leg.target.dist(feet[i]) / DT);
            self.frame.max_segment_delta_rad = self.frame.max_segment_delta_rad.max(
                leg.geometry
                    .as_ref()
                    .map_or(0.0, |old| segment_delta(old, &geometry[i])),
            );
            leg.target = feet[i];
            leg.stance = stance[i];
            leg.geometry = Ok(geometry[i]);
        }
    }

    fn supports(&self, group: usize, feet: &[Vec2; 8], com: Vec2) -> bool {
        let mut footprint = [Vec2::ZERO; 4];
        for (point, i) in footprint
            .iter_mut()
            .zip((0..8).filter(|&i| self.group[i] == group))
        {
            *point = feet[i];
        }
        point_in_convex_polygon(com, &convex_hull(&footprint), EPS)
    }

    fn within_excursion(&self, offset: Vec2, home: Vec2, yaw: f64) -> bool {
        let p = self.profile;
        let local = offset.rotate(-yaw);
        if (local.x / p.excursion.x).hypot(local.y / (p.excursion.y + 0.45 * p.excursion.x))
            <= 1.0 + EPS
        {
            return true;
        }
        // Resolve a tangential displacement into a rotation of the neutral
        // foot first. The remaining displacement uses the translation envelope.
        let home = home.rotate(yaw);
        let foot = home + offset;
        let turn = home.cross(foot).atan2(home.dot(foot));
        let rotated_home = home.rotate(turn.clamp(-TURN_EXCURSION, TURN_EXCURSION));
        self.profile.excursion_fraction(foot - rotated_home, yaw) <= 1.0 + EPS
    }

    fn solve_pose(
        &self,
        mut body: BodyPose3D,
        feet: [Vec3; 8],
        swing: Option<Swing>,
    ) -> Option<([LegGeometry; 8], f64)> {
        body.yaw = body.yaw.rem_euclid(TAU);
        let origin = body.origin;
        let yaw = body.yaw;
        let com = body.transform(Vec3::from_xy(self.rig.com, 0.0)).xy();
        // Keep the next support tetrad viable as well. A stop or reversal can
        // otherwise strand the body on the wrong side of the planted feet.
        let landing = std::array::from_fn(|i| {
            swing
                .filter(|s| s.group == self.group[i])
                .map_or(feet[i].xy(), |s| s.end[i])
        });
        if !self.supports(0, &landing, com) || !self.supports(1, &landing, com) {
            return None;
        }
        let mut poses = Vec::with_capacity(8);
        for (i, leg) in self.rig.legs.iter().enumerate() {
            let home = origin.xy() + leg.home.rotate(yaw);
            if !self.within_excursion(feet[i].xy() - home, leg.home, yaw)
                || swing.is_some_and(|s| {
                    self.group[i] == s.group
                        && !self.within_excursion(s.end[i] - home, leg.home, yaw)
                })
            {
                return None;
            }
            let geometry = solve_leg(
                body.transform(leg.root),
                feet[i],
                Vec3::from_xy(leg.home - leg.root.xy(), 0.0).rotate(body.roll, body.pitch, yaw),
                Vec3::UP,
                leg.anatomy,
            )
            .ok()?;
            if geometry.reach_margin < 2.0 || geometry.joints.iter().any(|joint| joint.z < -EPS) {
                return None;
            }
            poses.push(geometry);
        }
        let clearance = self.clearance(&poses, |joint| {
            (joint - origin)
                .rotate(0.0, 0.0, -yaw)
                .rotate(0.0, -body.pitch, 0.0)
                .rotate(-body.roll, 0.0, 0.0)
        })?;
        Some((poses.try_into().ok()?, clearance))
    }

    pub(crate) fn clearance(
        &self,
        poses: &[LegGeometry],
        body_local: impl Fn(Vec3) -> Vec3 + Copy,
    ) -> Option<f64> {
        let mut minimum = f64::INFINITY;
        for (i, pose) in poses.iter().enumerate() {
            let local = pose.joints.map(body_local);
            for (k, segment) in pose.joints.windows(2).enumerate() {
                let radius = self.rig.legs[i].anatomy.radii[k];
                let a = local[k];
                let b = local[k + 1];
                // The coxa starts inside the prosoma at its anatomical socket.
                let prosoma = self.rig.prosoma;
                let coxa_start = if k == 0 { b } else { a };
                let gap = capsule_ellipsoid_gap(
                    coxa_start - prosoma.center,
                    b - prosoma.center,
                    radius,
                    prosoma.radii,
                )?;
                let abdomen = self.rig.abdomen;
                let abdomen_gap = capsule_ellipsoid_gap(
                    a - abdomen.center,
                    b - abdomen.center,
                    radius,
                    abdomen.radii,
                )?;
                if gap.min(abdomen_gap) <= 0.0 {
                    return None;
                }
                for (j, other) in poses.iter().enumerate().skip(i + 1) {
                    for (l, pair) in other.joints.windows(2).enumerate() {
                        let radii = radius + self.rig.legs[j].anatomy.radii[l];
                        if aabb_gap(segment[0], segment[1], pair[0], pair[1]) - radii >= minimum {
                            continue;
                        }
                        let gap =
                            segment_distance(segment[0], segment[1], pair[0], pair[1]) - radii;
                        if gap <= 0.0 {
                            return None;
                        }
                        minimum = minimum.min(gap);
                    }
                }
            }
        }
        Some(minimum)
    }
}

fn aabb_gap(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f64 {
    let axis =
        |a: f64, b: f64, c: f64, d: f64| (a.min(b) - c.max(d)).max(c.min(d) - a.max(b)).max(0.0);
    let x = axis(a.x, b.x, c.x, d.x);
    let y = axis(a.y, b.y, c.y, d.y);
    let z = axis(a.z, b.z, c.z, d.z);
    (x * x + y * y + z * z).sqrt()
}

fn segment_delta(old: &LegGeometry, new: &LegGeometry) -> f64 {
    old.joints
        .windows(2)
        .zip(new.joints.windows(2))
        .map(|(a, b)| {
            let u = a[1] - a[0];
            let v = b[1] - b[0];
            u.cross(v).len().atan2(u.dot(v))
        })
        .fold(0.0, f64::max)
}
