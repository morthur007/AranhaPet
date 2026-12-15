//! Stateful, read-only observer of canonical frames. Transport is explicit.
use super::{
    prosoma_radius, segment_distance, solve_leg, solve_leg_bounded, Anatomy, LegAttachment,
    LegConstraints, LegGeometry, LegRequest, SolveError,
};
use crate::{vec3::Vec3, FrameReport, Vec2};

#[derive(Debug, Clone, PartialEq)]
pub struct LegProfile {
    pub name: String,
    pub hip_z: f64,
    pub anatomy: Anatomy,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseConfig {
    pub height: f64,
    pub bob: f64,
    pub pitch_gain: f64,
    pub roll_gain: f64,
    pub abdomen_gain: f64,
    pub frequency: f64,
    pub damping: f64,
    pub max_tilt: f64,
    pub max_foot_speed: f64,
    pub min_capsule_clearance: f64,
}
impl PoseConfig {
    fn valid(self) -> bool {
        [
            self.height,
            self.frequency,
            self.damping,
            self.max_tilt,
            self.max_foot_speed,
        ]
        .iter()
        .all(|x| x.is_finite() && *x > 0.0)
            && [
                self.bob,
                self.pitch_gain,
                self.roll_gain,
                self.abdomen_gain,
                self.min_capsule_clearance,
            ]
            .iter()
            .all(|x| x.is_finite() && *x >= 0.0)
            && self.bob < self.height
            && self.max_tilt < 0.5
            && self.frequency <= 20.0
            && self.damping <= 4.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Spring {
    x: f64,
    v: f64,
}
impl Spring {
    fn advance(&mut self, target: f64, cfg: PoseConfig, dt: f64) {
        // Bounded deterministic substeps for the damped oscillator.
        let w = cfg.frequency * std::f64::consts::TAU;
        let n = (dt * w * cfg.damping.max(1.0) * 10.0).ceil().max(1.0) as usize;
        let h = dt / n as f64;
        for _ in 0..n {
            self.v += (w * w * (target - self.x) - 2.0 * cfg.damping * w * self.v) * h;
            self.x += self.v * h;
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BodyPose3D {
    pub origin: Vec3,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub abdomen_pitch: f64,
    pub abdomen_yaw: f64,
}
impl BodyPose3D {
    pub fn transform(self, p: Vec3) -> Vec3 {
        self.origin + p.rotate(self.roll, self.pitch, self.yaw)
    }
}
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Leg3D {
    pub name: String,
    pub target: Vec3,
    pub stance: bool,
    pub anatomy: Anatomy,
    pub geometry: Result<LegGeometry, SolveError>,
}
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SpatialIssue {
    PlanarViolations(usize),
    Ik(String, SolveError),
    Floor(String, usize),
    AnchorMoved(String, f64),
    FootSpeed(String, f64),
    Clearance(String, usize, String, usize, f64),
}
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Frame3D {
    pub tick: u64,
    pub body: BodyPose3D,
    pub legs: Vec<Leg3D>,
    pub issues: Vec<SpatialIssue>,
    pub min_reach_margin: Option<f64>,
    pub min_capsule_clearance: Option<f64>,
    pub max_foot_speed: f64,
    pub max_segment_delta_rad: f64,
}
#[derive(Debug, Clone)]
pub struct Shadow3D {
    config: PoseConfig,
    profiles: Vec<LegProfile>,
    height: Spring,
    pitch: Spring,
    roll: Spring,
    abd_pitch: Spring,
    abd_yaw: Spring,
    previous: Option<Frame3D>,
    previous_v: f64,
    constraints: Option<LegConstraints>,
    attachments: Option<Vec<LegAttachment>>,
}
impl Shadow3D {
    pub fn new(config: PoseConfig, profiles: Vec<LegProfile>) -> Result<Self, String> {
        if !config.valid()
            || profiles.len() != 8
            || profiles.iter().enumerate().any(|(i, p)| {
                p.name.is_empty()
                    || !p.hip_z.is_finite()
                    || !p.anatomy.validate()
                    || profiles[..i].iter().any(|q| q.name == p.name)
            })
        {
            return Err("invalid 3D profile".into());
        }
        Ok(Self {
            config,
            profiles,
            height: Spring {
                x: config.height,
                v: 0.0,
            },
            pitch: Spring::default(),
            roll: Spring::default(),
            abd_pitch: Spring::default(),
            abd_yaw: Spring::default(),
            previous: None,
            previous_v: 0.0,
            constraints: None,
            attachments: None,
        })
    }
    /// Opt in before the first observation. The default path is unchanged.
    pub fn with_constraints(mut self, limits: LegConstraints) -> Result<Self, String> {
        if !limits.valid() || self.previous.is_some() {
            return Err("invalid constraints or observer already started".into());
        }
        self.constraints = Some(limits);
        Ok(self)
    }

    /// Opt-in anatomical roots and rigid lengths, before any observation.
    /// Does not mutate FrameReport, Simulation or canonical reach.
    pub fn with_attachments(mut self, roots: Vec<LegAttachment>) -> Result<Self, String> {
        if self.previous.is_some()
            || self.attachments.is_some()
            || roots.len() != self.profiles.len()
        {
            return Err("invalid attachment count or observer already configured".into());
        }
        for (i, root) in roots.iter().enumerate() {
            if !root.local.is_finite()
                || !(0.9..=1.0).contains(&prosoma_radius(root.local))
                || !root.length_factor.is_finite()
                || root.length_factor <= 0.0
                || roots[..i].iter().any(|r| r.name == root.name)
            {
                return Err(format!("invalid anatomical attachment {}", root.name));
            }
            let profile = self
                .profiles
                .iter_mut()
                .find(|p| p.name == root.name)
                .ok_or_else(|| format!("unknown anatomical attachment {}", root.name))?;
            profile.anatomy.lengths = profile.anatomy.lengths.map(|l| l * root.length_factor);
            if !profile.anatomy.validate() {
                return Err(format!("invalid attached anatomy {}", root.name));
            }
        }
        // Root packing must leave room for both proximal capsules. The
        // ordinary whole-frame clearance audit still checks all segments.
        for (i, a) in roots.iter().enumerate() {
            for b in &roots[i + 1..] {
                let radius = |name: &str| {
                    self.profiles
                        .iter()
                        .find(|p| p.name == name)
                        .map_or(f64::INFINITY, |p| p.anatomy.radii[0])
                };
                if a.local.dist(b.local)
                    < radius(&a.name) + radius(&b.name) + self.config.min_capsule_clearance
                {
                    return Err(format!("overlapping attachments {} and {}", a.name, b.name));
                }
            }
        }
        self.attachments = Some(roots);
        Ok(self)
    }

    /// Create a neutral observer with the same anatomical configuration.
    /// Only for an externally validated, fully settled discontinuity such
    /// as a completed jump. The caller must compare the regenerated pose
    /// against the actual last physical sample before accepting handoff.
    pub fn neutral_after_jump(&self) -> Self {
        let mut next = self.clone();
        next.previous = None;
        next.previous_v = 0.0;
        next.height = Spring {
            x: self.config.height,
            v: 0.0,
        };
        next.pitch = Spring::default();
        next.roll = Spring::default();
        next.abd_pitch = Spring::default();
        next.abd_yaw = Spring::default();
        next
    }

    /// Exactly one observation per consecutive frame, or start with any tick.
    /// `transport` is the external support translation since the previous
    /// frame (zero for pure locomotion); it is removed from foot velocity.
    /// Structural errors do not commit observer state. Geometric failures are
    /// returned as diagnostics, never fed back into planar gait.
    pub fn observe(
        &mut self,
        frame: &FrameReport,
        dt: f64,
        transport: Vec2,
    ) -> Result<Frame3D, String> {
        if !(dt.is_finite()
            && dt > 0.0
            && dt <= 0.1
            && transport.is_finite()
            && frame.body.pos.is_finite()
            && frame.body.heading.is_finite()
            && frame.body.vel.is_finite()
            && frame.body.omega.is_finite())
            || frame.legs.len() != 8
            || self
                .previous
                .as_ref()
                .is_some_and(|p| p.tick.checked_add(1) != Some(frame.tick))
        {
            return Err("invalid 3D observation or nonconsecutive tick".into());
        }
        for p in &self.profiles {
            if frame.legs.iter().filter(|l| l.name == p.name).count() != 1 {
                return Err(format!("missing/duplicate leg {}", p.name));
            }
        }
        if frame.legs.iter().any(|l| {
            !l.hip_world.is_finite()
                || !l.foot_world.is_finite()
                || !l.swing_height.is_finite()
                || l.swing_height < 0.0
        }) {
            return Err("nonfinite leg observation".into());
        }
        let mut next = self.clone();
        let cfg = next.config;
        let accel = if next.previous.is_some() {
            (frame.body.vel - next.previous_v) / dt
        } else {
            0.0
        };
        let lateral = frame.body.vel * frame.body.omega;
        let lift = frame.legs.iter().map(|l| l.swing_height).sum::<f64>() / 8.0;
        next.height.advance(
            cfg.height + cfg.bob * (lift / cfg.height).clamp(0.0, 1.0),
            cfg,
            dt,
        );
        next.pitch.advance(
            (-accel * cfg.pitch_gain).clamp(-cfg.max_tilt, cfg.max_tilt),
            cfg,
            dt,
        );
        next.roll.advance(
            (-lateral * cfg.roll_gain).clamp(-cfg.max_tilt, cfg.max_tilt),
            cfg,
            dt,
        );
        next.abd_pitch.advance(
            (accel * cfg.abdomen_gain).clamp(-cfg.max_tilt, cfg.max_tilt),
            cfg,
            dt,
        );
        next.abd_yaw.advance(
            (-frame.body.omega * cfg.abdomen_gain * 100.0).clamp(-cfg.max_tilt, cfg.max_tilt),
            cfg,
            dt,
        );
        let body = BodyPose3D {
            origin: Vec3::from_xy(frame.body.pos, next.height.x),
            yaw: frame.body.heading,
            pitch: next.pitch.x,
            roll: next.roll.x,
            abdomen_pitch: next.abd_pitch.x,
            abdomen_yaw: next.abd_yaw.x,
        };
        if !body.origin.is_finite()
            || ![body.pitch, body.roll, body.abdomen_pitch, body.abdomen_yaw]
                .iter()
                .all(|x| x.is_finite())
        {
            return Err("nonfinite suspension".into());
        }
        let mut out = Frame3D {
            tick: frame.tick,
            body,
            legs: Vec::new(),
            issues: Vec::new(),
            min_reach_margin: None,
            min_capsule_clearance: None,
            max_foot_speed: 0.0,
            max_segment_delta_rad: 0.0,
        };
        if !frame.violations.is_empty() {
            out.issues
                .push(SpatialIssue::PlanarViolations(frame.violations.len()));
        }
        for p in &next.profiles {
            let l = frame
                .legs
                .iter()
                .find(|l| l.name == p.name)
                .ok_or("leg absent")?;
            let local = (l.hip_world - frame.body.pos).rotate(-frame.body.heading);
            let root = next
                .attachments
                .as_ref()
                .and_then(|roots| roots.iter().find(|r| r.name == p.name));
            let hip = body.transform(root.map_or(Vec3::from_xy(local, p.hip_z), |r| r.local));
            let target = Vec3::from_xy(l.foot_world, if l.stance { 0.0 } else { l.swing_height });
            let outward = Vec3::from_xy(
                l.foot_world
                    - if root.is_some() {
                        hip.xy()
                    } else {
                        l.hip_world
                    },
                0.0,
            );
            let geometry = if let Some(limits) = next.constraints {
                let previous = next
                    .previous
                    .as_ref()
                    .and_then(|f| f.legs.iter().find(|l| l.name == p.name))
                    .and_then(|l| l.geometry.ok());
                solve_leg_bounded(
                    LegRequest {
                        hip,
                        foot: target,
                        outward,
                        anatomy: p.anatomy,
                        previous,
                        dt,
                    },
                    limits,
                )
            } else {
                solve_leg(hip, target, outward, Vec3::UP, p.anatomy)
            };
            if let Ok(g) = geometry {
                update_min(&mut out.min_reach_margin, g.reach_margin);
                for (i, j) in g.joints.iter().enumerate() {
                    if j.z < -1e-8 {
                        out.issues.push(SpatialIssue::Floor(p.name.clone(), i));
                    }
                }
            } else if let Err(e) = geometry {
                out.issues.push(SpatialIssue::Ik(p.name.clone(), e));
            }
            if let Some(prev) = next
                .previous
                .as_ref()
                .and_then(|f| f.legs.iter().find(|l| l.name == p.name))
            {
                let distance = target.dist(prev.target + Vec3::from_xy(transport, 0.0));
                let speed = distance / dt;
                out.max_foot_speed = out.max_foot_speed.max(speed);
                if speed > cfg.max_foot_speed + 1e-8 {
                    out.issues
                        .push(SpatialIssue::FootSpeed(p.name.clone(), speed));
                }
                if prev.stance && l.stance && distance > 1e-7 {
                    out.issues
                        .push(SpatialIssue::AnchorMoved(p.name.clone(), distance));
                }
                if let (Ok(a), Ok(b)) = (prev.geometry, geometry) {
                    for (aa, bb) in a.joints.windows(2).zip(b.joints.windows(2)) {
                        if let (Some(u), Some(v)) = ((aa[1] - aa[0]).unit(), (bb[1] - bb[0]).unit())
                        {
                            out.max_segment_delta_rad = out
                                .max_segment_delta_rad
                                .max(u.dot(v).clamp(-1.0, 1.0).acos());
                        }
                    }
                }
            }
            out.legs.push(Leg3D {
                name: p.name.clone(),
                target,
                stance: l.stance,
                anatomy: p.anatomy,
                geometry,
            });
        }
        for (i, a) in out.legs.iter().enumerate() {
            let Ok(ga) = a.geometry else { continue };
            for b in &out.legs[i + 1..] {
                let Ok(gb) = b.geometry else { continue };
                for (j, aa) in ga.joints.windows(2).enumerate() {
                    for (k, bb) in gb.joints.windows(2).enumerate() {
                        let gap = segment_distance(aa[0], aa[1], bb[0], bb[1])
                            - a.anatomy.radii[j]
                            - b.anatomy.radii[k];
                        update_min(&mut out.min_capsule_clearance, gap);
                        if gap < cfg.min_capsule_clearance {
                            out.issues.push(SpatialIssue::Clearance(
                                a.name.clone(),
                                j,
                                b.name.clone(),
                                k,
                                gap,
                            ));
                        }
                    }
                }
            }
        }
        next.previous_v = frame.body.vel;
        next.previous = Some(out.clone());
        *self = next;
        Ok(out)
    }
}
fn update_min(value: &mut Option<f64>, sample: f64) {
    *value = Some(value.map_or(sample, |v| v.min(sample)));
}
