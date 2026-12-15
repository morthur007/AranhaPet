//! Flat-world motor. Commands are world-space canonical u/s and clockwise rad/s.
use crate::{
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::AuditLimits,
};
use spider_core::{
    biomechanics::{capsule_ellipsoid_gap, segment_distance, solve_leg, Frame3D, LegGeometry},
    geometry::{convex_hull, point_in_convex_polygon},
    vec3::Vec3,
    Vec2,
};
use std::{f64::consts::TAU, path::Path};

pub const DT: f64 = 1.0 / 60.0;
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
            Self::Phidippus => 3.4,
            Self::Trochosa => 13.8,
            Self::Latrodectus => 5.22,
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
        // Functional lab settings at L=164 u. They do not encode A5 certificates
        // or claim measured speeds, duty factors or stride lengths.
        match self {
            Self::Phidippus => GaitProfile::new(
                72.0,
                0.55,
                Vec2::new(42.0, 10.0),
                0.62,
                9.0,
                Vec2::new(35.0, 7.5),
                12.0,
            ),
            Self::Trochosa => GaitProfile::new(
                280.0,
                1.05,
                Vec2::new(57.5, 37.0),
                0.54,
                7.5,
                Vec2::new(43.0, 26.0),
                9.5,
            ),
            Self::Latrodectus => GaitProfile::new(
                85.0,
                0.37,
                Vec2::new(76.8, 23.0),
                0.61,
                12.0,
                Vec2::new(64.0, 17.0),
                8.2,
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
        turn_step_deg: f64,
    ) -> Self {
        Self {
            max_speed,
            max_yaw,
            wavelength,
            duty_factor,
            lift,
            excursion,
            turn_step_deg,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GroundCommand {
    pub velocity: Vec2,
    pub yaw_rate: f64,
}

#[derive(Clone, Copy)]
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
        let t = self.progress.min(1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        let arch = 4.0 * t * (1.0 - t);
        Vec3::from_xy(
            self.start[leg].xy().lerp(self.end[leg], ease),
            self.start[leg].z * (1.0 - ease) + self.recovery_lift.unwrap_or(lift) * arch * arch,
        )
    }
}

pub struct ProceduralGait {
    rig: ResearchRig,
    clock_scale: f64,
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

impl ProceduralGait {
    pub fn load(root: &Path, species: Species) -> Result<Self, String> {
        let root = root.join("species");
        let file = format!("{}.ron", species.id());
        let morphology = Morphology::load(&root.join("morphology").join(&file))?;
        let model = RigModel::load(&root.join("rigs").join(&file))?;
        let limits = AuditLimits::load(&root.join("biomechanics/generic.ron"))?;
        let rig = ResearchRig::build(&morphology, &model, REFERENCE_L, limits)?;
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
        let profile = species.profile();
        let clock_scale = species.top_speed_bl_s() * rig.body_length_u / profile.max_speed;
        Ok(Self {
            clock_scale,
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
        DT / self.clock_scale
    }

    /// One tick of the laboratory. The motor retains its original geometric
    /// time step while the laboratory runs that clock at the species' rate.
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
        self.advance(command, acceleration_s * self.clock_scale, clear)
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

    pub fn step(&mut self, command: GroundCommand) -> Result<&Frame3D, String> {
        self.advance(command, 0.25, |_, _| true)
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
        let target =
            command.velocity.normalized_or_zero() * command.velocity.len().min(p.max_speed);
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
        let cadence = (travel_cadence + (turn_cadence - travel_cadence) * pivot).min(10.0);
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
            let yaw = body.yaw.rem_euclid(TAU);
            let feet = std::array::from_fn(|i| match swing {
                Some(s) if self.group[i] == s.group => s.foot(i, p.lift),
                _ => self.frame.legs[i].target,
            });
            let stance: [bool; 8] = std::array::from_fn(|i| {
                swing.is_none_or(|s| self.group[i] != s.group || s.progress >= 1.0)
            });
            let Some((geometry, clearance)) = self.solve_pose(body.origin, yaw, feet, swing) else {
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
                        self.solve_pose(body.origin, body.yaw.rem_euclid(TAU), feet, Some(swing))
                            .is_some()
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
            .solve_pose(body.origin, body.yaw.rem_euclid(TAU), feet, Some(swing))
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
        origin: Vec3,
        yaw: f64,
        feet: [Vec3; 8],
        swing: Option<Swing>,
    ) -> Option<([LegGeometry; 8], f64)> {
        let com = origin.xy() + self.rig.com.rotate(yaw);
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
                origin + leg.root.rotate(0.0, 0.0, yaw),
                feet[i],
                Vec3::from_xy((leg.home - leg.root.xy()).rotate(yaw), 0.0),
                Vec3::UP,
                leg.anatomy,
            )
            .ok()?;
            if geometry.reach_margin < 2.0 || geometry.joints.iter().any(|joint| joint.z < -EPS) {
                return None;
            }
            poses.push(geometry);
        }
        let clearance = self.clearance(&poses, |joint| (joint - origin).rotate(0.0, 0.0, -yaw))?;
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
                        let gap = segment_distance(segment[0], segment[1], pair[0], pair[1])
                            - radius
                            - self.rig.legs[j].anatomy.radii[l];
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
