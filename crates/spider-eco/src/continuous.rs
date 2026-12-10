//! Continuous point-prey kinematics, in the same physical pixel units as Eco.
use super::{Eco, EcoEvent, Habitat, Mode, Prey, PreyKind, ScreenPoint, Spider, DT};
use spider_core::Vec2;

/// Fold an axis through an arbitrary number of reflections, including a
/// corner or a habitat thinner than one step. Only the final coordinate is
/// rounded into the closed interval; this is not a relocation of the prey.
fn reflect_axis(pos: f64, direction: f64, step: f64, min: f64, max: f64) -> (f64, f64) {
    let width = max - min;
    let folded = (pos - min + direction * step).rem_euclid(2.0 * width);
    let (offset, direction) = if folded <= width {
        (folded, direction)
    } else {
        (2.0 * width - folded, -direction)
    };
    let next = (min + offset).clamp(min, max);
    let direction = if next == min {
        direction.abs()
    } else if next == max {
        -direction.abs()
    } else {
        direction
    };
    (next, direction)
}

impl Eco {
    // Empty legacy habitat means lost rail support, not continuous ground.
    // Switching topology with live prey is rejected before mutating the clock.
    pub(super) fn check_habitat(&self, habitat: &Habitat) -> Result<(), String> {
        if self
            .prey
            .iter()
            .any(|p| p.mode.is_continuous() != habitat.continuous)
        {
            return Err("cannot switch ecology topology with live prey".into());
        }
        Ok(())
    }

    /// Controlled introduction on the physical ground, with no rail ID.
    /// Heading is clockwise in screen coordinates; a fly starts perched.
    pub fn introduce_on_ground(
        &mut self,
        habitat: &Habitat,
        kind: PreyKind,
        point: ScreenPoint,
        heading: f64,
    ) -> Result<u64, String> {
        self.check_habitat(habitat)?;
        if !habitat.continuous
            || !habitat.contains(point)
            || !heading.is_finite()
            || self.count(kind) >= self.capacity(kind)
        {
            return Err("invalid ground introduction or population cap".into());
        }
        let mode = match kind {
            PreyKind::Ant => Mode::GroundAnt {
                direction: Vec2::from_angle(heading),
            },
            PreyKind::Fly => Mode::GroundPerched {
                until: self.tick.saturating_add(self.dwell_ticks()),
            },
        };
        let id = self.id()?;
        self.prey.push(Prey {
            id,
            kind,
            pos: point,
            velocity: ScreenPoint(Vec2::ZERO),
            size_px: match kind {
                PreyKind::Ant => self.config.ant_size_px,
                PreyKind::Fly => self.config.fly_size_px,
            },
            born: self.tick,
            mode,
        });
        Ok(id)
    }

    pub(super) fn advance_ground(
        &mut self,
        prey: &mut Prey,
        habitat: &Habitat,
        spider: Spider,
        events: &mut Vec<EcoEvent>,
        mode: Mode,
    ) {
        match mode {
            Mode::GroundAnt { mut direction } => {
                let away = prey.pos.0 - spider.mouth.0;
                let alerted = away.len() <= self.config.ant_alert_px;
                let speed = if alerted {
                    if away.len() > 0.0 {
                        direction = away.normalized_or_zero();
                    }
                    self.config.ant_flee_speed_px_s
                } else {
                    self.config.ant_speed_px_s
                };
                let (x, dx) = reflect_axis(
                    prey.pos.0.x,
                    direction.x,
                    speed * DT,
                    habitat.min.0.x,
                    habitat.max.0.x,
                );
                let (y, dy) = reflect_axis(
                    prey.pos.0.y,
                    direction.y,
                    speed * DT,
                    habitat.min.0.y,
                    habitat.max.0.y,
                );
                prey.pos = ScreenPoint::new(x, y);
                prey.mode = Mode::GroundAnt {
                    direction: Vec2::new(dx, dy),
                };
            }
            Mode::GroundPerched { until } => {
                let offset = prey.pos.0 - spider.mouth.0;
                let closing = spider.velocity.0.dot(offset.normalized_or_zero());
                if self.tick >= until
                    || (offset.len() <= self.config.fly_alert_px
                        && closing >= self.config.fly_takeoff_speed_px_s)
                {
                    prey.mode = self.choose_flight(habitat);
                    events.push(EcoEvent::TookOff(prey.id));
                }
            }
            Mode::GroundFlying { target } => {
                if !habitat.contains(target) {
                    // A changed screen may invalidate a target, not the current pose.
                    prey.mode = self.choose_flight(habitat);
                    return;
                }
                let offset = target.0 - prey.pos.0;
                let limit = self.config.fly_speed_px_s * DT;
                if offset.len() <= limit {
                    prey.pos = target;
                    prey.mode = Mode::GroundPerched {
                        until: self.tick.saturating_add(self.dwell_ticks()),
                    };
                    events.push(EcoEvent::Landed(prey.id));
                } else {
                    // A convex rectangle contains the entire flight segment.
                    let next = prey.pos.0 + offset.normalized_or_zero() * limit;
                    prey.pos = ScreenPoint::new(
                        next.x.clamp(habitat.min.0.x, habitat.max.0.x),
                        next.y.clamp(habitat.min.0.y, habitat.max.0.y),
                    );
                }
            }
            _ => unreachable!("legacy mode dispatched to continuous ecology"),
        }
    }
}
