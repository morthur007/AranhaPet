//! A renewable water source with a finite dose and a refill delay.
use spider_core::Vec2;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Water {
    pub point: Vec2,
    ready_at: f64,
    known: bool,
}

impl Water {
    pub fn new(point: Vec2) -> Self {
        Self {
            point,
            ready_at: 0.0,
            known: false,
        }
    }

    pub fn available(&self, clock: f64) -> bool {
        self.known && clock >= self.ready_at
    }

    pub fn observe(&mut self) {
        self.known = true;
    }

    pub fn snapshot(&self, clock: f64) -> WaterMemory {
        WaterMemory {
            known: self.known,
            refill_in: (self.ready_at - clock).max(0.0),
        }
    }

    pub fn restore(&mut self, memory: WaterMemory) -> Result<(), String> {
        if !(0.0..=38.0).contains(&memory.refill_in) {
            return Err("invalid water cooldown".into());
        }
        self.known = memory.known;
        self.ready_at = memory.refill_in;
        Ok(())
    }

    pub(crate) fn synchronize(&mut self, ready_at: f64) {
        self.ready_at = ready_at;
    }

    pub(crate) fn ready_at(&self) -> f64 {
        self.ready_at
    }

    pub fn take(&mut self, clock: f64) -> f64 {
        if !self.available(clock) {
            return 0.0;
        }
        self.ready_at = clock + 38.0;
        0.75
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct WaterMemory {
    known: bool,
    refill_in: f64,
}
