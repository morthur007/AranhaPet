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
const EPS: f64 = 1e-8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    Phidippus,
    Trochosa,
    Latrodectus,
}

impl Species {
    pub const ALL: [Self; 3] = [Self::Phidippus, Self::Trochosa, Self::Latrodectus];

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
            Self::Phidippus => GaitProfile::new(72.0, 0.55, 10.0, 0.59, 5.0, 7.5),
            Self::Trochosa => GaitProfile::new(280.0, 1.05, 37.0, 0.54, 7.5, 28.0),
            Self::Latrodectus => GaitProfile::new(85.0, 0.37, 23.0, 0.64, 4.0, 17.0),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GaitProfile {
    pub max_speed: f64,
    pub max_yaw: f64,
    pub wavelength: f64,
    pub duty_factor: f64,
    pub lift: f64,
    pub excursion: f64,
}

impl GaitProfile {
    const fn new(
        max_speed: f64,
        max_yaw: f64,
        wavelength: f64,
        duty_factor: f64,
        lift: f64,
        excursion: f64,
    ) -> Self {
        Self {
            max_speed,
            max_yaw,
            wavelength,
            duty_factor,
            lift,
            excursion,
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
    elapsed: f64,
    duration: f64,
    start: [Vec2; 8],
    end: [Vec2; 8],
}

impl Swing {
    fn foot(self, leg: usize, lift: f64) -> Vec3 {
        let t = (self.elapsed / self.duration).clamp(0.0, 1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        let arch = 4.0 * t * (1.0 - t);
        Vec3::from_xy(
            self.start[leg].lerp(self.end[leg], ease),
            lift * arch * arch,
        )
    }
}

pub struct ProceduralGait {
    rig: ResearchRig,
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
        Ok(Self {
            frame: rig.frame.clone(),
            rig,
            group,
            profile: species.profile(),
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

    pub fn step(&mut self, command: GroundCommand) -> Result<&Frame3D, String> {
        let p = self.profile;
        if !command.velocity.is_finite()
            || !command.velocity.len().is_finite()
            || !command.yaw_rate.is_finite()
        {
            return Err("nonfinite ground command".into());
        }
        let target =
            command.velocity.normalized_or_zero() * command.velocity.len().min(p.max_speed);
        let velocity_delta = target - self.filtered.velocity;
        let yaw_delta = command.yaw_rate.clamp(-p.max_yaw, p.max_yaw) - self.filtered.yaw_rate;
        // Reach the maximum from rest in roughly a quarter second. The same
        // vector limit applies when changing direction or braking.
        let filtered = GroundCommand {
            velocity: self.filtered.velocity
                + velocity_delta.normalized_or_zero()
                    * velocity_delta.len().min(4.0 * p.max_speed * DT),
            yaw_rate: self.filtered.yaw_rate
                + yaw_delta.clamp(-4.0 * p.max_yaw * DT, 4.0 * p.max_yaw * DT),
        };
        let equivalent_speed = filtered.velocity.len() + filtered.yaw_rate.abs() * self.turn_radius;
        // Shorten the stride at very low speed and cap the cadence at the
        // fixed-step resolution. Zero command never starts a new swing.
        let cadence = (equivalent_speed / p.wavelength).clamp(1.5, 10.0);
        let mut until_step = (self.until_step - cadence * DT).max(0.0);
        let mut swing = self.swing.map(|mut s| {
            s.elapsed += DT;
            s
        });
        let mut next_group = self.next_group;
        let old = self.frame.body;
        if swing.is_none() && equivalent_speed > EPS && until_step == 0.0 {
            let duration = (1.0 - p.duty_factor) / cadence;
            let ahead = duration + p.duty_factor / (2.0 * cadence);
            let start = std::array::from_fn(|i| self.frame.legs[i].target.xy());
            let end = std::array::from_fn(|i| {
                let home = self.rig.legs[i].home;
                let current = old.origin.xy() + home.rotate(old.yaw);
                let predicted = old.origin.xy()
                    + filtered.velocity * ahead
                    + home.rotate(old.yaw + filtered.yaw_rate * ahead);
                let offset = predicted - current;
                current + offset.normalized_or_zero() * offset.len().min(p.excursion * 0.75)
            });
            swing = Some(Swing {
                group: next_group,
                elapsed: 0.0,
                duration,
                start,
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
            body.yaw = old.yaw + filtered.yaw_rate * DT * scale;
            // Keep heading continuous for downstream odometry and turn tests.
            let yaw = body.yaw.rem_euclid(TAU);
            let feet = std::array::from_fn(|i| match swing {
                Some(s) if self.group[i] == s.group => s.foot(i, p.lift),
                _ => self.frame.legs[i].target,
            });
            let stance = std::array::from_fn(|i| {
                swing.is_none_or(|s| self.group[i] != s.group || s.elapsed >= s.duration)
            });
            let Some((geometry, clearance)) =
                self.solve_pose(body.origin, yaw, feet, stance, swing)
            else {
                continue;
            };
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
            self.filtered = filtered;
            self.actual = GroundCommand {
                velocity: filtered.velocity * scale,
                yaw_rate: filtered.yaw_rate * scale,
            };
            self.limited = scale < 1.0;
            self.swing = swing.filter(|s| s.elapsed < s.duration);
            self.until_step = until_step;
            self.next_group = next_group;
            return Ok(&self.frame);
        }
        Err(format!(
            "{}: no admissible ground pose at tick {}",
            self.rig.scientific_name,
            self.frame.tick + 1
        ))
    }

    fn solve_pose(
        &self,
        origin: Vec3,
        yaw: f64,
        feet: [Vec3; 8],
        stance: [bool; 8],
        swing: Option<Swing>,
    ) -> Option<([LegGeometry; 8], f64)> {
        let support = feet
            .iter()
            .zip(stance)
            .filter_map(|(foot, planted)| planted.then_some(foot.xy()))
            .collect::<Vec<_>>();
        let hull = convex_hull(&support);
        let com = origin.xy() + self.rig.com.rotate(yaw);
        if !point_in_convex_polygon(com, &hull, EPS) {
            return None;
        }
        let mut poses = Vec::with_capacity(8);
        for (i, leg) in self.rig.legs.iter().enumerate() {
            let home = origin.xy() + leg.home.rotate(yaw);
            if home.dist(feet[i].xy()) > self.profile.excursion + EPS
                || swing.is_some_and(|s| {
                    self.group[i] == s.group && home.dist(s.end[i]) > self.profile.excursion + EPS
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
        let clearance = self.clearance(&poses, origin, yaw)?;
        Some((poses.try_into().ok()?, clearance))
    }

    fn clearance(&self, poses: &[LegGeometry], origin: Vec3, yaw: f64) -> Option<f64> {
        let mut minimum = f64::INFINITY;
        for (i, pose) in poses.iter().enumerate() {
            let local = pose
                .joints
                .map(|joint| (joint - origin).rotate(0.0, 0.0, -yaw));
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
