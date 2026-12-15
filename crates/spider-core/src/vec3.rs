//! Coordinates: x/y match the desktop; positive z is away from its plane.
use crate::Vec2;
use core::ops::{Add, Mul, Sub};

#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const UP: Self = Self::new(0.0, 0.0, 1.0);
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    pub const fn from_xy(p: Vec2, z: f64) -> Self {
        Self::new(p.x, p.y, z)
    }
    pub const fn xy(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
    pub fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }
    pub fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y).hypot(self.z)
    }
    pub fn dist(self, rhs: Self) -> f64 {
        (self - rhs).len()
    }
    pub fn unit(self) -> Option<Self> {
        let n = self.len();
        (n.is_finite() && n > 1e-12).then(|| self * (1.0 / n))
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    /// Extrinsic roll (X), pitch (Y), then yaw (Z), in the numeric XYZ frame.
    pub fn rotate(self, roll: f64, pitch: f64, yaw: f64) -> Self {
        let (sr, cr) = roll.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let (sy, cy) = yaw.sin_cos();
        let a = Self::new(self.x, cr * self.y - sr * self.z, sr * self.y + cr * self.z);
        let b = Self::new(cp * a.x + sp * a.z, a.y, -sp * a.x + cp * a.z);
        Self::new(cy * b.x - sy * b.y, sy * b.x + cy * b.y, b.z)
    }
}
impl Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}
impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}
