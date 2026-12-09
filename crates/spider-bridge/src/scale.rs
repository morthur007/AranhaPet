//! Affine conversion: points include translation, vectors do not.
use crate::species::{canonical_reach, Size};
use spider_core::{Simulation, Vec2};
use spider_world::motor::{MotorController, MotorPhase};
use spider_world::{Rect, Window, World, WorldConfig};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenVec2(Vec2);
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanonVec2(Vec2);

impl ScreenVec2 {
    pub fn new(x: f64, y: f64) -> Self {
        Self(Vec2::new(x, y))
    }
    pub fn xy(self) -> (f64, f64) {
        (self.0.x, self.0.y)
    }
}
impl CanonVec2 {
    pub fn new(x: f64, y: f64) -> Self {
        Self(Vec2::new(x, y))
    }
    /// Explicit adapter to the pre-existing canonical core type.
    pub fn from_core(value: Vec2) -> Self {
        Self(value)
    }
    pub fn into_core(self) -> Vec2 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub min: ScreenVec2,
    pub max: ScreenVec2,
}
#[derive(Debug, Clone)]
pub struct ScreenWindow {
    pub id: String,
    pub rect: ScreenRect,
    pub z: i32,
}
#[derive(Debug, Clone)]
pub struct ScreenWorld {
    pub screen: ScreenRect,
    pub windows: Vec<ScreenWindow>,
    pub rail_offset_px: f64,
    pub margin_extra_px: f64,
}

/// Desktop events retain screen units until they enter the canonical runtime.
#[derive(Debug, Clone, PartialEq)]
pub enum ScreenWorldInput {
    Move { id: String, delta: ScreenVec2 },
    Resize { id: String, rect: ScreenRect },
    Close { id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleError {
    InvalidScale,
    NonFinite,
    InvalidRectangle,
    ScreenTooSmall,
    PrecisionLoss,
    Busy,
    UnsafeRescale,
}
impl fmt::Display for ScaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ScaleError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    px_per_u: f64,
    translation: ScreenVec2,
}

impl Scale {
    /// The safe-zone fit is checked in canonical coordinates, using the actual
    /// world margin and the larger of locomotor reach and body extent.
    pub fn new(
        px_per_u: f64,
        translation: ScreenVec2,
        time_scale: f64,
        screen: ScreenRect,
        margin_extra_u: f64,
        body_extent_u: f64,
    ) -> Result<Self, ScaleError> {
        if !px_per_u.is_finite()
            || px_per_u <= 0.0
            || time_scale.to_bits() != 1.0_f64.to_bits()
            || !translation.0.is_finite()
            || !margin_extra_u.is_finite()
            || margin_extra_u < 0.0
            || !body_extent_u.is_finite()
            || body_extent_u < 0.0
        {
            return Err(ScaleError::InvalidScale);
        }
        let result = Self {
            px_per_u,
            translation,
        };
        let (x0, y0) = screen.min.xy();
        let (x1, y1) = screen.max.xy();
        if !(x0.is_finite()
            && y0.is_finite()
            && x1.is_finite()
            && y1.is_finite()
            && x1 > x0
            && y1 > y0)
        {
            return Err(ScaleError::InvalidRectangle);
        }
        let rect = result.to_canon_rect(screen).map_err(|e| {
            if e == ScaleError::InvalidRectangle {
                ScaleError::ScreenTooSmall
            } else {
                e
            }
        })?;
        if !rect.width().is_finite() || !rect.height().is_finite() {
            return Err(ScaleError::PrecisionLoss);
        }
        let radius = canonical_reach().max(body_extent_u);
        let margin = radius.ceil() + margin_extra_u;
        let safe = rect.inset(margin).map_err(|_| ScaleError::ScreenTooSmall)?;
        if safe.width() < 2.0 * canonical_reach() || safe.height() < 2.0 * canonical_reach() {
            return Err(ScaleError::ScreenTooSmall);
        }
        Ok(result)
    }

    pub fn from_size(
        size: Size,
        screen: ScreenRect,
        margin_extra_u: f64,
        body_extent_u: f64,
    ) -> Result<Self, ScaleError> {
        Self::new(
            size.reach_px / canonical_reach(),
            ScreenVec2::new(0.0, 0.0),
            size.time_scale,
            screen,
            margin_extra_u,
            body_extent_u,
        )
    }
    pub fn px_per_u(self) -> f64 {
        self.px_per_u
    }
    pub fn translation(self) -> ScreenVec2 {
        self.translation
    }

    fn finite(v: Vec2) -> Result<Vec2, ScaleError> {
        if v.is_finite() {
            Ok(v)
        } else {
            Err(ScaleError::NonFinite)
        }
    }
    pub fn to_canon(self, point: ScreenVec2) -> Result<CanonVec2, ScaleError> {
        let q = point.0 - self.translation.0;
        let v = self.vector_to_canon(ScreenVec2(q))?;
        // Below this representation budget the canonical 1e-9 spatial guard
        // remains meaningful. Very small physical scales on enormous worlds
        // fail explicitly rather than entering geometry with lost precision.
        if v.0.x.abs().max(v.0.y.abs()) * f64::EPSILON > 1e-9 {
            return Err(ScaleError::PrecisionLoss);
        }
        Ok(v)
    }
    pub fn to_screen(self, point: CanonVec2) -> Result<ScreenVec2, ScaleError> {
        Self::finite(self.vector_to_screen(point)?.0 + self.translation.0).map(ScreenVec2)
    }
    pub fn vector_to_canon(self, vector: ScreenVec2) -> Result<CanonVec2, ScaleError> {
        Ok(CanonVec2(Vec2::new(
            self.linear_to_canon(vector.0.x)?,
            self.linear_to_canon(vector.0.y)?,
        )))
    }
    pub fn vector_to_screen(self, vector: CanonVec2) -> Result<ScreenVec2, ScaleError> {
        Ok(ScreenVec2(Vec2::new(
            self.linear_to_screen(vector.0.x)?,
            self.linear_to_screen(vector.0.y)?,
        )))
    }
    /// Applies to lengths, arc coordinates, linear speed and acceleration.
    pub fn linear_to_canon(self, value: f64) -> Result<f64, ScaleError> {
        Self::checked_linear(value, value / self.px_per_u)
    }
    pub fn linear_to_screen(self, value: f64) -> Result<f64, ScaleError> {
        Self::checked_linear(value, value * self.px_per_u)
    }
    fn checked_linear(input: f64, output: f64) -> Result<f64, ScaleError> {
        if input.is_finite() && output.is_finite() && (input == 0.0 || output != 0.0) {
            Ok(output)
        } else {
            Err(ScaleError::NonFinite)
        }
    }
    pub fn to_canon_rect(self, rect: ScreenRect) -> Result<Rect, ScaleError> {
        Rect::new(
            self.to_canon(rect.min)?.into_core(),
            self.to_canon(rect.max)?.into_core(),
        )
        .map_err(|_| ScaleError::InvalidRectangle)
    }
    pub fn to_screen_rect(self, rect: Rect) -> Result<ScreenRect, ScaleError> {
        Ok(ScreenRect {
            min: self.to_screen(CanonVec2::from_core(rect.min))?,
            max: self.to_screen(CanonVec2::from_core(rect.max))?,
        })
    }
    pub fn world_input_to_canon(
        self,
        input: ScreenWorldInput,
    ) -> Result<spider_runtime::WorldInput, ScaleError> {
        use spider_runtime::WorldInput;
        Ok(match input {
            ScreenWorldInput::Move { id, delta } => WorldInput::Move {
                id,
                delta: self.vector_to_canon(delta)?.into_core(),
            },
            ScreenWorldInput::Resize { id, rect } => WorldInput::Resize {
                id,
                rect: self.to_canon_rect(rect)?,
            },
            ScreenWorldInput::Close { id } => WorldInput::Close { id },
        })
    }

    pub fn world_to_canon(self, world: &ScreenWorld) -> Result<WorldConfig, ScaleError> {
        Ok(WorldConfig {
            screen: self.to_canon_rect(world.screen)?,
            windows: world
                .windows
                .iter()
                .map(|w| {
                    Ok(Window {
                        id: w.id.clone(),
                        rect: self.to_canon_rect(w.rect)?,
                        z: w.z,
                    })
                })
                .collect::<Result<Vec<_>, ScaleError>>()?,
            rail_offset: self.linear_to_canon(world.rail_offset_px)?,
            margin_extra: self.linear_to_canon(world.margin_extra_px)?,
        })
    }
    pub fn world_to_screen(self, world: &WorldConfig) -> Result<ScreenWorld, ScaleError> {
        Ok(ScreenWorld {
            screen: self.to_screen_rect(world.screen)?,
            windows: world
                .windows
                .iter()
                .map(|w| {
                    Ok(ScreenWindow {
                        id: w.id.clone(),
                        rect: self.to_screen_rect(w.rect)?,
                        z: w.z,
                    })
                })
                .collect::<Result<Vec<_>, ScaleError>>()?,
            rail_offset_px: self.linear_to_screen(world.rail_offset)?,
            margin_extra_px: self.linear_to_screen(world.margin_extra)?,
        })
    }
    /// Growth hook: prepare a new transform, never mutate simulation or motor.
    /// Caller must rebuild the canonical world and replan before publishing it.
    /// Unsafe current placement is rejected, not teleported into the safe zone.
    pub fn rescale(
        self,
        new_px_per_u: f64,
        simulation: &Simulation,
        motor: &MotorController,
        screen: ScreenRect,
        margin_extra_u: f64,
        body_extent_u: f64,
    ) -> Result<Self, ScaleError> {
        let entry = simulation.turn_entry();
        if motor.phase() != MotorPhase::Walking
            || simulation.body.vel != 0.0
            || simulation.body.omega != 0.0
            || entry.active_group.is_some()
            || entry.stance_count != simulation.legs.len()
        {
            return Err(ScaleError::Busy);
        }
        if !new_px_per_u.is_finite() || new_px_per_u <= 0.0 {
            return Err(ScaleError::InvalidScale);
        }
        let body = simulation.body.pos;
        let anchor = self.to_screen(CanonVec2::from_core(body))?;
        let translation = ScreenVec2(Self::finite(anchor.0 - body * new_px_per_u)?);
        let next = Self::new(
            new_px_per_u,
            translation,
            1.0,
            screen,
            margin_extra_u,
            body_extent_u,
        )?;
        let rect = next.to_canon_rect(screen)?;
        let world = World::build(
            WorldConfig {
                screen: rect,
                windows: Vec::new(),
                rail_offset: 0.0,
                margin_extra: margin_extra_u,
            },
            canonical_reach().max(body_extent_u),
        )
        .map_err(|_| ScaleError::UnsafeRescale)?;
        if !world.safe_zone.contains(body)
            || simulation
                .legs
                .iter()
                .any(|leg| !rect.contains(leg.foot_world()))
        {
            return Err(ScaleError::UnsafeRescale);
        }
        let recovered = next.to_screen(CanonVec2::from_core(body))?;
        if recovered.0.dist(anchor.0) > 1e-12 * anchor.0.len().max(1.0) {
            return Err(ScaleError::PrecisionLoss);
        }
        Ok(next)
    }
}
