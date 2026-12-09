//! Geometria básica do mundo 2D, com coordenadas de tela (y para baixo).
use spider_core::Vec2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    pub fn new(min: Vec2, max: Vec2) -> Result<Self, String> {
        if !min.is_finite() || !max.is_finite() || max.x <= min.x || max.y <= min.y {
            return Err("retângulo precisa ser finito e ter largura/altura positivas".into());
        }
        Ok(Self { min, max })
    }

    #[must_use]
    pub fn width(self) -> f64 {
        self.max.x - self.min.x
    }
    #[must_use]
    pub fn height(self) -> f64 {
        self.max.y - self.min.y
    }
    #[must_use]
    pub fn center(self) -> Vec2 {
        (self.min + self.max) * 0.5
    }
    #[must_use]
    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
    #[must_use]
    pub fn contains_strict(self, p: Vec2) -> bool {
        p.x > self.min.x && p.x < self.max.x && p.y > self.min.y && p.y < self.max.y
    }
    pub fn inset(self, amount: f64) -> Result<Self, String> {
        Self::new(
            Vec2::new(self.min.x + amount, self.min.y + amount),
            Vec2::new(self.max.x - amount, self.max.y - amount),
        )
    }
    pub fn expanded(self, amount: f64) -> Result<Self, String> {
        Self::new(
            Vec2::new(self.min.x - amount, self.min.y - amount),
            Vec2::new(self.max.x + amount, self.max.y + amount),
        )
    }
    #[must_use]
    pub fn corners(self) -> [Vec2; 4] {
        [
            self.min,
            Vec2::new(self.max.x, self.min.y),
            self.max,
            Vec2::new(self.min.x, self.max.y),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    pub start: f64,
    pub end: f64,
}

impl Interval {
    pub fn new(start: f64, end: f64) -> Result<Self, String> {
        if !start.is_finite() || !end.is_finite() || end < start {
            return Err("intervalo inválido".into());
        }
        Ok(Self { start, end })
    }
    #[must_use]
    pub fn length(self) -> f64 {
        (self.end - self.start).max(0.0)
    }
    #[must_use]
    pub fn contains(self, s: f64, eps: f64) -> bool {
        s >= self.start - eps && s <= self.end + eps
    }
}

/// Interseção exata do parâmetro t∈[0,1] de um segmento com um retângulo.
#[must_use]
pub fn clip_segment_rect(a: Vec2, b: Vec2, rect: Rect) -> Option<Interval> {
    let d = b - a;
    let mut lo: f64 = 0.0;
    let mut hi: f64 = 1.0;
    for (origin, delta, min, max) in [
        (a.x, d.x, rect.min.x, rect.max.x),
        (a.y, d.y, rect.min.y, rect.max.y),
    ] {
        if delta.abs() <= 1e-12 {
            if origin < min || origin > max {
                return None;
            }
        } else {
            let t0 = (min - origin) / delta;
            let t1 = (max - origin) / delta;
            lo = lo.max(t0.min(t1));
            hi = hi.min(t0.max(t1));
            if hi < lo {
                return None;
            }
        }
    }
    Some(Interval {
        start: lo.clamp(0.0, 1.0),
        end: hi.clamp(0.0, 1.0),
    })
}

/// Intervalos de t em que um segmento axial está no interior estrito do retângulo.
#[must_use]
pub fn segment_rect_interior(a: Vec2, b: Vec2, rect: Rect) -> Option<Interval> {
    let d = b - a;
    if d.x.abs() > 1e-12 && d.y.abs() > 1e-12 {
        // Trilhos de tela/janelas são axis-aligned. Rejeitar diagonais evita uma
        // subtração aproximada que poderia ocultar/mostrar trechos incorretos.
        return None;
    }
    // Um segmento paralelo a uma borda e exatamente sobre ela não está no
    // interior aberto do retângulo. No eixo variável, os extremos exatos do
    // recorte são os limites do retângulo; subtrair esse intervalo fechado é
    // conservador e evita deixar uma faixa numericamente dentro da janela.
    if d.x.abs() <= 1e-12 && !(a.x > rect.min.x && a.x < rect.max.x) {
        return None;
    }
    if d.y.abs() <= 1e-12 && !(a.y > rect.min.y && a.y < rect.max.y) {
        return None;
    }
    let mut cut = clip_segment_rect(a, b, rect)?;
    // `point_at(s)` converte s→t→coordenada. Com coordenadas grandes e
    // decimais quase coincidentes, a soma/subtração do comprimento de arco
    // pode deslocar um endpoint por alguns ULPs para dentro do retângulo.
    // Guardamos o maior valor entre 1e-9 px e 128 ULPs da escala das
    // coordenadas, convertendo a margem espacial para o parâmetro t.
    // O corte é sempre expandido (nunca a faixa visível): pode remover um
    // fragmento numericamente indistinguível da borda, mas não reabre área
    // coberta por uma janela de z superior.
    let segment_length = d.len();
    let coordinate_scale =
        a.x.abs()
            .max(a.y.abs())
            .max(b.x.abs())
            .max(b.y.abs())
            .max(rect.min.x.abs())
            .max(rect.min.y.abs())
            .max(rect.max.x.abs())
            .max(rect.max.y.abs())
            .max(1.0);
    let spatial_guard = (128.0 * f64::EPSILON * coordinate_scale).max(1e-9);
    let parameter_guard = (spatial_guard / segment_length).max(32.0 * f64::EPSILON);
    cut.start = (cut.start - parameter_guard).max(0.0);
    cut.end = (cut.end + parameter_guard).min(1.0);
    Some(cut)
}

/// Subtrai um intervalo de uma lista, preservando a ordem crescente.
pub fn subtract_interval(source: &[Interval], cut: Interval, eps: f64) -> Vec<Interval> {
    let mut out = Vec::new();
    for interval in source {
        // Não use eps para decidir que dois intervalos não se sobrepõem:
        // um corte positivo, mesmo menor que eps, ainda é uma região
        // ocluída e nunca pode permanecer caminhável. `eps` serve apenas
        // para descartar os pequenos fragmentos residuais nas bordas.
        if cut.end <= interval.start || cut.start >= interval.end {
            out.push(*interval);
            continue;
        }
        if cut.start > interval.start + eps {
            out.push(Interval {
                start: interval.start,
                end: cut.start.min(interval.end),
            });
        }
        if cut.end < interval.end - eps {
            out.push(Interval {
                start: cut.end.max(interval.start),
                end: interval.end,
            });
        }
    }
    out
}

#[must_use]
pub fn wrap_pi(angle: f64) -> f64 {
    if !angle.is_finite() {
        return 0.0;
    }
    let mut value =
        (angle + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    if value <= -std::f64::consts::PI {
        value = std::f64::consts::PI;
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn clips_segment_to_rect_by_exact_parameter_interval() {
        let r = Rect::new(Vec2::new(10.0, 10.0), Vec2::new(30.0, 30.0)).expect("rect");
        let t = clip_segment_rect(Vec2::new(0.0, 20.0), Vec2::new(40.0, 20.0), r).expect("clip");
        assert!((t.start - 0.25).abs() < 1e-12);
        assert!((t.end - 0.75).abs() < 1e-12);
    }

    #[test]
    fn interval_subtraction_keeps_both_sides() {
        let src = [Interval {
            start: 0.0,
            end: 10.0,
        }];
        let out = subtract_interval(
            &src,
            Interval {
                start: 3.0,
                end: 7.0,
            },
            1e-12,
        );
        assert_eq!(
            out,
            vec![
                Interval {
                    start: 0.0,
                    end: 3.0
                },
                Interval {
                    start: 7.0,
                    end: 10.0
                }
            ]
        );
    }

    #[test]
    fn subtract_interval_never_keeps_a_positive_occlusion_overlap_smaller_than_eps() {
        let source = [Interval {
            start: 0.0,
            end: 1.0,
        }];
        let cut = Interval {
            start: 1.0 - 5e-10,
            end: 1.0 + 1e-8,
        };
        let visible = subtract_interval(&source, cut, 1e-9);
        assert_eq!(
            visible,
            vec![Interval {
                start: 0.0,
                end: 1.0 - 5e-10
            }]
        );
    }

    #[test]
    fn wrap_pi_uses_canonical_positive_pi_boundary() {
        assert!((wrap_pi(-std::f64::consts::PI) - std::f64::consts::PI).abs() < 1e-12);
    }

    proptest! {
        #[test]
        fn clipping_interval_stays_in_unit_range(x in -1e4f64..1e4, y in -1e4f64..1e4, w in 1.0f64..500.0) {
            let r = Rect::new(Vec2::new(0.0, 0.0), Vec2::new(w, w)).expect("rect");
            let a = Vec2::new(x, y);
            let b = Vec2::new(w - x, w - y);
            if let Some(t) = clip_segment_rect(a, b, r) {
                prop_assert!(t.start >= 0.0 && t.end <= 1.0 && t.end >= t.start);
                let p = a.lerp(b, t.start);
                let q = a.lerp(b, t.end);
                let inside_with_roundoff = |point: Vec2| {
                    point.x >= r.min.x - 1e-8
                        && point.x <= r.max.x + 1e-8
                        && point.y >= r.min.y - 1e-8
                        && point.y <= r.max.y + 1e-8
                };
                prop_assert!(inside_with_roundoff(p), "p={p:?}, t={:?}", t.start);
                prop_assert!(inside_with_roundoff(q), "q={q:?}, t={:?}", t.end);
            }
        }
    }
}
