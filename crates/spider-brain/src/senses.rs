//! Deterministic, species-specific perception in canonical coordinates.
//! This layer samples cues and maintains estimates. It has no world or motor authority.
use spider_core::{vec3::Vec3, Vec2};
use std::{collections::BTreeMap, f64::consts::PI};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SenseSpecies {
    Phidippus,
    Trochosa,
    Latrodectus,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum PreyClass {
    Ant,
    Fly,
    Cricket,
    Caterpillar,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Channel {
    Peripheral,
    Inspection,
    Ground,
}

impl Channel {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Peripheral => "peripheral",
            Self::Inspection => "inspection",
            Self::Ground => "ground",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Observer {
    pub center: Vec2,
    pub heading: f64,
}

#[derive(Clone, Copy)]
pub struct Visual {
    pub id: u64,
    pub position: Vec3,
    pub velocity: Vec2,
    pub class: PreyClass,
}

#[derive(Clone, Copy)]
pub struct GroundPulse {
    pub id: u64,
    pub position: Vec2,
    pub amplitude: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Evidence {
    pub channel: Channel,
    pub position: Vec2,
    pub height: Option<f64>,
    pub velocity: Option<Vec2>,
    pub class: Option<PreyClass>,
    /// Radius of the approximate location, in canonical units.
    pub uncertainty: f64,
    pub confidence: f64,
    pub sampled_at: f64,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum LandmarkKind {
    Interest,
    SilkAnchor,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Landmark {
    pub kind: LandmarkKind,
    pub position: Vec2,
    pub uncertainty: f64,
    pub seen_at: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WebCue {
    pub edge: usize,
    pub position: Vec2,
    pub uncertainty: f64,
    pub confidence: f64,
    pub heard_at: f64,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Vision {
    range: f64,
    half_angle: f64,
    resolution: f64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Profile {
    peripheral: Vision,
    inspection: Vision,
    period: f64,
    ground_range: f64,
    ground_gain: f64,
    memory: f64,
}

impl SenseSpecies {
    fn profile(self) -> Profile {
        let vision = |range, half_angle: f64, resolution| Vision {
            range,
            half_angle: half_angle.to_radians(),
            resolution,
        };
        // Functional tuning in body lengths and seconds.
        match self {
            Self::Phidippus => Profile {
                peripheral: vision(5.5, 150.0, 0.16),
                inspection: vision(3.4, 29.0, 0.027),
                period: 0.022,
                ground_range: 1.9,
                ground_gain: 0.46,
                memory: 1.7,
            },
            Self::Trochosa => Profile {
                peripheral: vision(4.8, 112.0, 0.24),
                inspection: vision(2.6, 43.0, 0.042),
                period: 0.029,
                ground_range: 4.0,
                ground_gain: 0.95,
                memory: 1.45,
            },
            Self::Latrodectus => Profile {
                peripheral: vision(1.4, 91.0, 0.30),
                inspection: vision(0.75, 30.0, 0.15),
                period: 0.09,
                ground_range: 1.6,
                ground_gain: 0.36,
                memory: 1.1,
            },
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Reading {
    evidence: Evidence,
    visual_epoch: u64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Perception {
    species: SenseSpecies,
    profile: Profile,
    length: f64,
    now: f64,
    next_scan: f64,
    epoch: u64,
    readings: BTreeMap<(u64, Channel), Reading>,
    places: BTreeMap<(LandmarkKind, usize), Landmark>,
    web: BTreeMap<usize, WebCue>,
}

fn quantize(value: f64, unit: f64) -> f64 {
    (value / unit).round() * unit
}

fn grid(point: Vec2, unit: f64) -> Vec2 {
    Vec2::new(quantize(point.x, unit), quantize(point.y, unit))
}

impl Perception {
    pub fn new(species: SenseSpecies, body_length: f64) -> Result<Self, String> {
        if !body_length.is_finite() || body_length <= 0.0 {
            return Err("invalid body length for perception".into());
        }
        Ok(Self {
            species,
            profile: species.profile(),
            length: body_length,
            now: 0.0,
            next_scan: 0.0,
            epoch: 0,
            readings: BTreeMap::new(),
            places: BTreeMap::new(),
            web: BTreeMap::new(),
        })
    }

    pub fn sample(
        &mut self,
        now: f64,
        observer: Observer,
        visual: &[Visual],
        pulses: &[GroundPulse],
        visible: impl Fn(Vec2, Vec2) -> bool,
    ) -> Result<(), String> {
        if !now.is_finite()
            || now < self.now
            || !observer.center.is_finite()
            || !observer.heading.is_finite()
        {
            return Err("invalid perception clock or observer".into());
        }
        self.now = now;
        self.readings
            .retain(|_, r| now - r.evidence.sampled_at < self.profile.memory);
        self.web.retain(|_, cue| now - cue.heard_at < 3.0);
        let heading = Vec2::from_angle(observer.heading);
        if now >= self.next_scan {
            self.epoch += 1;
            self.next_scan = now + self.profile.period;
            for sight in visual {
                if !sight.position.is_finite() || !sight.velocity.is_finite() {
                    continue;
                }
                let delta = sight.position.xy() - observer.center;
                let distance = delta.len().hypot(sight.position.z.abs());
                let bearing = heading.cross(delta).atan2(heading.dot(delta)).abs();
                let inspection = self.profile.inspection;
                let peripheral = self.profile.peripheral;
                let (channel, lens) = if distance <= inspection.range * self.length
                    && bearing <= inspection.half_angle
                {
                    (Channel::Inspection, inspection)
                } else if distance <= peripheral.range * self.length
                    && bearing <= peripheral.half_angle
                {
                    (Channel::Peripheral, peripheral)
                } else {
                    continue;
                };
                if !visible(observer.center, sight.position.xy()) {
                    continue;
                }
                let detail = channel == Channel::Inspection;
                let cell = self.length * lens.resolution;
                self.readings.insert(
                    (sight.id, channel),
                    Reading {
                        visual_epoch: self.epoch,
                        evidence: Evidence {
                            channel,
                            position: grid(sight.position.xy(), cell),
                            height: detail.then(|| quantize(sight.position.z, cell)),
                            velocity: detail.then(|| grid(sight.velocity, self.length * 0.035)),
                            class: detail.then_some(sight.class),
                            uncertainty: cell,
                            confidence: if detail { 0.95 } else { 0.62 },
                            sampled_at: now,
                        },
                    },
                );
            }
        }
        for pulse in pulses {
            let delta = pulse.position - observer.center;
            let distance = delta.len() / self.length;
            let signal = pulse.amplitude * self.profile.ground_gain / (1.0 + distance);
            if !signal.is_finite() || signal < 0.17 || distance > self.profile.ground_range {
                continue;
            }
            let step = self.length * 0.4;
            let range = quantize(delta.len(), step);
            let bearing = quantize(delta.rotate(-observer.heading).angle(), PI / 8.0);
            self.readings.insert(
                (pulse.id, Channel::Ground),
                Reading {
                    visual_epoch: self.epoch,
                    evidence: Evidence {
                        channel: Channel::Ground,
                        position: observer.center
                            + Vec2::from_angle(observer.heading + bearing) * range,
                        height: None,
                        velocity: None,
                        class: None,
                        uncertainty: step + 0.2 * range,
                        confidence: signal.min(0.7),
                        sampled_at: now,
                    },
                },
            );
        }
        Ok(())
    }

    /// Reduced functional tuning for independently scaled phenotypes.
    pub fn specialize_ranges(
        &mut self,
        peripheral: f64,
        inspection: f64,
        half_angle: f64,
        ground: f64,
        ground_gain: f64,
        period: f64,
    ) {
        self.profile.peripheral.range = peripheral;
        self.profile.peripheral.half_angle = half_angle.to_radians();
        self.profile.inspection.range = inspection;
        self.profile.ground_range = ground;
        self.profile.ground_gain = ground_gain;
        self.profile.period = period;
    }
    pub fn elapsed(&self) -> f64 {
        self.now
    }

    fn current(&self, reading: &Reading) -> bool {
        match reading.evidence.channel {
            Channel::Ground => self.now - reading.evidence.sampled_at <= 0.20,
            _ => reading.visual_epoch == self.epoch,
        }
    }

    pub fn live(&self, id: u64) -> Option<Evidence> {
        self.readings
            .range((id, Channel::Peripheral)..=(id, Channel::Ground))
            .map(|(_, r)| r)
            .filter(|r| self.current(r))
            .min_by(|a, b| a.evidence.uncertainty.total_cmp(&b.evidence.uncertainty))
            .map(|reading| reading.evidence)
    }

    /// Lost targets retain only an estimate. Its confidence decays and its
    /// uncertainty grows; no unseen pose or velocity is extrapolated here.
    pub fn track(&self, id: u64) -> Option<Evidence> {
        self.live(id).or_else(|| {
            self.readings
                .range((id, Channel::Peripheral)..=(id, Channel::Ground))
                .map(|(_, r)| {
                    let mut evidence = r.evidence;
                    let age = self.now - evidence.sampled_at;
                    evidence.confidence *= 1.0 - age / self.profile.memory;
                    evidence.uncertainty += self.length * 0.6 * age;
                    evidence
                })
                .max_by(|a, b| a.confidence.total_cmp(&b.confidence))
        })
    }

    /// Clear old evidence before an ecology slot is reused.
    pub fn forget_target(&mut self, id: u64) {
        self.readings.retain(|(target, _), _| *target != id);
    }

    /// Identity survives a coarse reacquisition until the last inspection
    /// expires. It is never attached to new peripheral or vibration evidence.
    pub fn remembered_class(&self, id: u64) -> Option<PreyClass> {
        self.readings
            .get(&(id, Channel::Inspection))?
            .evidence
            .class
    }

    /// Store landmarks actually visited or touched. The caller is responsible
    /// for the physical observation; no map is read automatically.
    pub fn remember_place(&mut self, kind: LandmarkKind, id: usize, position: Vec2) {
        if position.is_finite() {
            let uncertainty = 0.055 * self.length;
            self.places.insert(
                (kind, id),
                Landmark {
                    kind,
                    position: grid(position, uncertainty),
                    uncertainty,
                    seen_at: self.now,
                },
            );
        }
    }

    pub fn places(&self) -> impl Iterator<Item = &Landmark> {
        self.places.values()
    }

    pub fn forget_web(&mut self) {
        self.places
            .retain(|(kind, _), _| *kind != LandmarkKind::SilkAnchor);
        self.web.clear();
    }

    pub fn interests(&self) -> impl Iterator<Item = (usize, [f64; 2])> + '_ {
        self.places.iter().filter_map(|(&(kind, id), place)| {
            (kind == LandmarkKind::Interest).then_some((id, [place.position.x, place.position.y]))
        })
    }

    /// Receive a pulse that has already propagated through real strands.
    /// Localize it along a known strand in coarse bins, rather than returning
    /// the insect's position from the collision solver.
    pub fn hear_web(
        &mut self,
        edge: usize,
        ends: [Vec2; 2],
        impact: Vec2,
        strength: f64,
    ) -> Option<WebCue> {
        if self.species != SenseSpecies::Latrodectus
            || !strength.is_finite()
            || strength < 0.09
            || !impact.is_finite()
            || !ends.iter().all(|p| p.is_finite())
        {
            return None;
        }
        let axis = ends[1] - ends[0];
        let length = axis.len();
        if !length.is_finite() || length <= 1e-8 {
            return None;
        }
        let cells = (length / (0.13 * self.length)).ceil().max(1.0);
        let fraction = (impact - ends[0]).dot(axis) / axis.dot(axis);
        let fraction = quantize(fraction.clamp(0.0, 1.0), cells.recip());
        let cue = WebCue {
            edge,
            position: ends[0].lerp(ends[1], fraction),
            uncertainty: length / cells,
            confidence: strength.min(1.0),
            heard_at: self.now,
        };
        self.web.insert(edge, cue);
        Some(cue)
    }

    pub fn web_cue(&self, edge: usize) -> Option<WebCue> {
        self.web.get(&edge).copied()
    }
}
