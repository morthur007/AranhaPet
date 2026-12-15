//! Purely visual animation. No mutation of the simulation or its contacts.
use spider_core::{biomechanics::BodyPose3D, vec3::Vec3};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    Idle,
    Explore,
    Stalk,
    Chase,
    Prepare,
    Airborne,
    Lunge,
    Land,
    Recover,
    Feed,
    Drink,
    Threat,
    Dead,
}

/// Presentation inputs from the simulation, in seconds and body lengths/s.
#[derive(Clone, Copy, Debug)]
pub struct AnimationInput {
    pub seconds: f64,
    pub body_px: f64,
    pub speed_bl_s: f64,
    pub action: Action,
    pub display: f64,
    pub signal: f64,
}

/// Keep one instance per individual; sample once per presentation frame.
#[derive(Default)]
pub struct AnimationState {
    last: Option<f64>,
    channels: [f64; 8],
    phase: f64,
    palp_phase: f64,
    palp_rate: f64,
}

/// Render-only offsets. Default is the original, unanimated pose.
#[derive(Clone, Copy, Debug)]
pub struct VisualMotion {
    pub(super) active: bool,
    pub(super) pitch: f64,
    pub(super) roll: f64,
    pub(super) bob: f64,
    pub(super) shift: f64,
    pub(super) squash: f64,
    pub(super) abdomen_yaw: f64,
    pub(super) abdomen_pitch: f64,
    pub(super) breath: f64,
    pub(super) swing: f64,
    pub(super) palp: [f64; 2],
    pub(super) palp_angle: [f64; 2],
    pub(super) display: f64,
    pub(super) fan_pulse: f64,
}

impl Default for VisualMotion {
    fn default() -> Self {
        Self {
            active: false,
            pitch: 0.0,
            roll: 0.0,
            bob: 0.0,
            shift: 0.0,
            squash: 0.0,
            abdomen_yaw: 0.0,
            abdomen_pitch: 0.0,
            breath: 0.0,
            swing: 0.0,
            palp: [0.0; 2],
            palp_angle: [0.0; 2],
            display: 0.0,
            fan_pulse: 0.0,
        }
    }
}

// [activity, crouch, stretch, palp extension, palp activity, swing, fan, signal]
fn targets(action: Action, speed: f64) -> [f64; 6] {
    let s = (speed / 2.5).clamp(0.0, 1.0);
    match action {
        Action::Idle => [0.0, 0.0, 0.0, 0.15, 0.24, 0.0],
        Action::Explore => [s.max(0.12), 0.0, 0.0, 0.55, 0.8, 0.65],
        Action::Stalk => [s * 0.55, 0.65, 0.0, 0.13, 0.20, 0.35],
        Action::Chase => [s.max(0.5), 0.12, 0.52, 0.12, 0.25, 0.95],
        Action::Prepare => [0.04, 1.0, 0.0, 0.05, 0.10, 0.0],
        Action::Airborne => [0.18, 0.0, 1.0, 0.20, 0.15, 0.70],
        Action::Lunge => [0.5, 0.0, 1.0, 0.85, 0.28, 0.8],
        Action::Land => [0.06, 0.90, 0.0, 0.15, 0.12, 0.0],
        Action::Recover => [0.08, 0.28, 0.0, 0.30, 0.32, 0.15],
        Action::Feed => [0.0, 0.25, 0.0, 0.72, 1.0, 0.0],
        Action::Drink => [0.0, 0.38, 0.0, 0.40, 0.50, 0.0],
        Action::Threat => [0.22, 0.0, 0.45, 0.90, 0.55, 0.30],
        Action::Dead => [0.0; 6],
    }
}

fn gain(body_px: f64) -> f64 {
    (36.0 / body_px.max(1.0)).clamp(1.0, 2.8)
}

impl AnimationState {
    /// Samples deterministic, time-based motion. Repeated timestamps do not
    /// advance the state; a backwards timestamp resets the filter for replay.
    pub fn sample(&mut self, taxon: &str, input: AnimationInput) -> VisualMotion {
        if ![
            input.seconds,
            input.body_px,
            input.speed_bl_s,
            input.display,
            input.signal,
        ]
        .iter()
        .all(|v| v.is_finite())
            || input.seconds < 0.0
            || input.body_px <= 0.0
            || input.speed_bl_s < 0.0
        {
            return VisualMotion::default();
        }
        if input.action == Action::Dead {
            *self = Self::default();
            return VisualMotion::default();
        }
        if self.last.is_some_and(|t| input.seconds < t) {
            *self = Self::default();
        }
        let dt = self
            .last
            .map_or(1.0 / 60.0, |t| (input.seconds - t).min(0.25));
        self.last = Some(input.seconds);
        let [activity, crouch, stretch, palp, wag, swing] = targets(input.action, input.speed_bl_s);
        let male = taxon == "maratus_volans_male";
        let display = if male {
            input.display.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let signal = if male && display > 0.0 {
            input.signal.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let target = [activity, crouch, stretch, palp, wag, swing, display, signal];
        for (i, (value, want)) in self.channels.iter_mut().zip(target).enumerate() {
            let tau = match i {
                1 | 2 => 0.045,
                6 if want > *value => 0.085,
                6 => 0.16,
                _ => 0.075,
            };
            *value += (want - *value) * (1.0 - (-dt / tau).exp());
            if (*value - want).abs() < 0.001 {
                *value = want;
            }
        }
        let [a, c, e, p, w, s, fan, vibration] = self.channels;
        // Species-specific silhouettes; no common high-frequency idle twitch.
        let (cadence, body, palp_gain, abdomen) = match taxon {
            "trochosa_ruricola" => (7.0, 1.0, 0.75, 1.10),
            "phidippus_regius" => (5.7, 1.15, 1.25, 0.85),
            "maratus_volans_male" => (5.2, 1.05, 1.0, 1.25),
            "maratus_volans_female" => (4.8, 0.90, 0.90, 0.95),
            "misumena_vatia" => (3.2, 0.65, 0.70, 0.75),
            _ => (5.0, 1.0, 1.0, 1.0),
        };
        self.phase = (self.phase + dt * TAU * (0.7 + cadence * a)).rem_euclid(TAU);
        let (sin, cos) = self.phase.sin_cos();
        let g = gain(input.body_px);
        let t = input.seconds;
        let pulse = (t * TAU * 1.15).sin();
        let fan_wave = (t * TAU * 4.8).sin();
        let palp_hz = if input.action == Action::Feed {
            5.0
        } else {
            2.3
        };
        if self.palp_rate == 0.0 {
            self.palp_rate = 2.3;
        }
        self.palp_rate += (palp_hz - self.palp_rate) * (1.0 - (-dt / 0.09).exp());
        self.palp_phase = (self.palp_phase + dt * TAU * self.palp_rate).rem_euclid(TAU);
        let palps = std::array::from_fn(|i| {
            let wave = (self.palp_phase + i as f64 * PI).sin();
            (p + 0.30 * w * wave * palp_gain * g.sqrt()).clamp(0.0, 1.0)
        });
        let angles = std::array::from_fn(|i| {
            let sign = if i == 0 { -1.0 } else { 1.0 };
            let wave = (self.palp_phase + i as f64 * PI).sin();
            sign * (0.12 + 0.35 * p + 0.27 * w * wave * g.sqrt() * palp_gain)
        });
        VisualMotion {
            active: true,
            pitch: (body * g * (0.10 * c - 0.12 * e + 0.04 * a * cos)).clamp(-0.36, 0.36),
            roll: (body * g * 0.065 * a * sin).clamp(-0.22, 0.22),
            bob: (body * g * (0.034 * a * cos - 0.10 * c + 0.07 * e)).clamp(-0.22, 0.19),
            shift: (g * (0.045 * e - 0.023 * c + 0.009 * a * sin)).clamp(-0.07, 0.13),
            squash: (body * g * (0.075 * c - 0.065 * e + 0.013 * a * cos)).clamp(-0.19, 0.22),
            abdomen_yaw: (abdomen * g * (0.045 * a * sin + 0.045 * fan * fan_wave))
                .clamp(-0.28, 0.28),
            abdomen_pitch: (g * (0.045 * c - 0.035 * e + 0.015 * a * cos)).clamp(-0.22, 0.22),
            breath: 0.018 * g * pulse * (1.0 - 0.65 * a),
            swing: (s * g * 0.55).min(1.5),
            palp: palps,
            palp_angle: angles,
            display: fan,
            fan_pulse: fan * vibration * fan_wave,
        }
    }
}

/// Inverse of the core's extrinsic X/Y/Z rotation.
fn local(body: BodyPose3D, point: Vec3) -> Vec3 {
    (point - body.origin)
        .rotate(0.0, 0.0, -body.yaw)
        .rotate(0.0, -body.pitch, 0.0)
        .rotate(-body.roll, 0.0, 0.0)
}

impl VisualMotion {
    pub(super) fn body(self, original: BodyPose3D, length: f64) -> BodyPose3D {
        let mut b = original;
        b.origin = b.origin
            + Vec3::new(self.shift * length, 0.0, self.bob * length).rotate(0.0, 0.0, b.yaw);
        b.pitch += self.pitch;
        b.roll += self.roll;
        b.abdomen_pitch += self.abdomen_pitch;
        b.abdomen_yaw += self.abdomen_yaw;
        b
    }

    /// A single chain for all seven sprites, never per-segment displacements.
    /// The distal endpoint stays identical to the physical IK (stance AND swing).
    pub(super) fn joints(
        self,
        original: BodyPose3D,
        visual: BodyPose3D,
        points: [Vec3; 8],
        stance: bool,
    ) -> [Vec3; 8] {
        if !self.active {
            return points;
        }
        let mut root = local(original, points[0]);
        root.x *= 1.0 - self.squash;
        root.y *= 1.0 + self.squash * 0.60;
        let delta = visual.transform(root) - points[0];
        let chain_length: f64 = points.windows(2).map(|p| p[0].dist(p[1])).sum();
        let lift = if stance {
            0.0
        } else {
            points[7].z.max(0.0).min(chain_length * 0.12) * self.swing
        };
        let side = if local(original, points[0]).y < 0.0 {
            -1.0
        } else {
            1.0
        };
        let accent = Vec3::new(0.0, side * lift * 0.28, lift).rotate(0.0, 0.0, original.yaw);
        std::array::from_fn(|i| {
            if i == 7 {
                return points[7];
            }
            let f = i as f64 / 7.0;
            points[i] + delta * (1.0 - f).powi(2) + accent * (PI * f).sin()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(t: f64, action: Action) -> AnimationInput {
        AnimationInput {
            seconds: t,
            body_px: 15.0,
            speed_bl_s: 0.0,
            action,
            display: 1.0,
            signal: 1.0,
        }
    }
    #[test]
    fn fan_is_sex_specific_and_closes() {
        let mut state = AnimationState::default();
        for i in 0..30 {
            state.sample(
                "maratus_volans_male",
                input(f64::from(i) / 60.0, Action::Idle),
            );
        }
        assert!(
            state
                .sample("maratus_volans_male", input(0.5, Action::Idle))
                .display
                > 0.95
        );
        let mut quiet = input(1.0, Action::Idle);
        quiet.display = 0.0;
        for i in 0..60 {
            quiet.seconds = 1.0 + f64::from(i) / 60.0;
            state.sample("maratus_volans_male", quiet);
        }
        assert!(state.sample("maratus_volans_male", quiet).display < 0.01);
        assert_eq!(
            AnimationState::default()
                .sample("maratus_volans_female", input(1.0, Action::Idle))
                .display,
            0.0
        );
        assert!(
            !state
                .sample("maratus_volans_male", input(3.0, Action::Dead))
                .active
        );
    }
    #[test]
    fn visual_chain_keeps_contact_and_root() {
        let b = BodyPose3D {
            origin: Vec3::new(2.0, 3.0, 8.0),
            yaw: 0.7,
            pitch: 0.14,
            roll: -0.12,
            abdomen_pitch: 0.0,
            abdomen_yaw: 0.0,
        };
        let points =
            std::array::from_fn(|i| b.transform(Vec3::new(0.0, i as f64 + 2.0, -0.5 * i as f64)));
        let m = VisualMotion {
            active: true,
            bob: 0.12,
            shift: 0.05,
            squash: 0.15,
            pitch: 0.18,
            ..VisualMotion::default()
        };
        let v = m.body(b, 20.0);
        for stance in [false, true] {
            let j = m.joints(b, v, points, stance);
            assert_eq!(j[7], points[7]);
            assert!(j[0].dist(v.transform(Vec3::new(0.0, 2.0 * 1.09, 0.0))) < 1e-8);
            assert!(j.iter().all(|p| p.is_finite()));
        }
        assert!(gain(10.0) > gain(60.0));
    }
}
