//! Limites discretos medidos com o núcleo de marcha.
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct YawCell {
    pub speed: f64,
    pub cw: f64,
    pub ccw: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct YawTable {
    pub yaw_rate_stationary_cw: f64,
    pub yaw_rate_stationary_ccw: f64,
    pub yaw_rate_moving_max: f64,
    pub moving: Vec<YawCell>,
}

impl YawTable {
    pub fn validate(&self, max_omega: f64, cruise: f64) -> Result<(), String> {
        let valid = |w: f64| w.is_finite() && w > 0.0 && w <= max_omega;
        if ![
            self.yaw_rate_stationary_cw,
            self.yaw_rate_stationary_ccw,
            self.yaw_rate_moving_max,
        ]
        .into_iter()
        .all(valid)
            || self.moving.is_empty()
            || self.moving.iter().any(|cell| {
                !valid(cell.cw) || !valid(cell.ccw) || !cell.speed.is_finite() || cell.speed <= 0.0
            })
            || self
                .moving
                .windows(2)
                .any(|pair| pair[0].speed >= pair[1].speed)
            || self.moving.last().is_none_or(|cell| cell.speed < cruise)
        {
            return Err("tabela de guinada inválida ou sem cobertura de v_cruise".into());
        }
        Ok(())
    }

    pub fn stationary(&self, direction: f64) -> f64 {
        if direction < 0.0 {
            self.yaw_rate_stationary_ccw
        } else {
            self.yaw_rate_stationary_cw
        }
    }

    pub fn moving_limit(&self, speed: f64, direction: f64) -> f64 {
        let mut previous = self.stationary(direction);
        for cell in &self.moving {
            let value = if direction < 0.0 { cell.ccw } else { cell.cw };
            if speed == cell.speed {
                return value.min(self.yaw_rate_moving_max);
            }
            if speed < cell.speed {
                return previous.min(value).min(self.yaw_rate_moving_max);
            }
            previous = value;
        }
        previous.min(self.yaw_rate_moving_max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_cells_choose_lower_value_in_each_direction() {
        let table = YawTable {
            yaw_rate_stationary_cw: 0.04,
            yaw_rate_stationary_ccw: 0.02,
            yaw_rate_moving_max: 0.3,
            moving: vec![
                YawCell {
                    speed: 15.0,
                    cw: 0.12,
                    ccw: 0.06,
                },
                YawCell {
                    speed: 25.0,
                    cw: 0.08,
                    ccw: 0.2,
                },
            ],
        };
        assert_eq!(table.moving_limit(1.0, -1.0), 0.02);
        assert_eq!(table.moving_limit(15.0, 1.0), 0.12);
        assert_eq!(table.moving_limit(20.0, 1.0), 0.08);
        assert_eq!(table.moving_limit(20.0, -1.0), 0.06);
        assert!(table.validate(1.2, 25.0).is_ok());
        assert!(table.validate(1.2, 35.0).is_err());
    }
}
