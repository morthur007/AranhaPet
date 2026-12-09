//! Cena (o que desenhar) e cenários RON (o que simular).
use serde::Deserialize;
use spider_core::ik::fabrik::fabrik;
use spider_core::ik::two_bone::{two_bone_ik, Bend};
use spider_core::invariants::{check_chain, check_two_bone, Violation};
use spider_core::Vec2;
use std::path::Path;

/// Tolerância das checagens de invariante no renderizador (a mesma dos testes do core).
pub const CHECK_TOL: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub center: Vec2,
    pub r_min: f64,
    pub r_max: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    pub points: Vec<Vec2>,
    pub violations: Vec<Violation>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub name: String,
    /// Linhas de legenda (contact sheet e rodapé do SVG individual).
    pub caption: Vec<String>,
    pub surfaces: Vec<Vec<Vec2>>,
    pub rings: Vec<Ring>,
    /// Cadeia inicial (FABRIK), desenhada em cinza.
    pub ghost: Option<Vec<Vec2>>,
    pub chains: Vec<Chain>,
    pub targets: Vec<Vec2>,
}

// ---------------- cenários ----------------

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
pub enum BendDef {
    Left,
    Right,
}

impl From<BendDef> for Bend {
    fn from(b: BendDef) -> Bend {
        match b {
            BendDef::Left => Bend::Left,
            BendDef::Right => Bend::Right,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub enum Kind {
    TwoBone {
        l1: f64,
        l2: f64,
        bend: BendDef,
    },
    Fabrik {
        lengths: Vec<f64>,
        /// Ângulo absoluto de cada segmento na cadeia inicial, em graus (horário na tela).
        angles_deg: Vec<f64>,
        tolerance: f64,
        max_iters: usize,
    },
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Scenario {
    pub name: String,
    #[serde(default)]
    pub root: (f64, f64),
    pub target: (f64, f64),
    /// `Some(n)`: expande em `n` casos com o alvo girando em torno da raiz.
    #[serde(default)]
    pub orbit: Option<u32>,
    #[serde(default)]
    pub surfaces: Vec<Vec<(f64, f64)>>,
    pub kind: Kind,
}

impl Scenario {
    /// Expande `orbit` em `n` cenários (alvo girado `k·2π/n`, horário na tela).
    #[must_use]
    pub fn expand(&self) -> Vec<Scenario> {
        let Some(n) = self.orbit.filter(|n| *n > 0) else {
            return vec![self.clone()];
        };
        let root = Vec2::new(self.root.0, self.root.1);
        let rel = Vec2::new(self.target.0, self.target.1).sub(root);
        (0..n)
            .map(|k| {
                let a = f64::from(k) * core::f64::consts::TAU / f64::from(n);
                let t = root.add(rel.rotate(a));
                Scenario {
                    name: format!("{}_{k:02}", self.name),
                    target: (t.x, t.y),
                    orbit: None,
                    ..self.clone()
                }
            })
            .collect()
    }
}

/// Lê um arquivo RON e devolve os cenários já expandidos.
///
/// # Errors
/// Texto com o motivo se o arquivo não puder ser lido ou interpretado.
pub fn load_scenarios(path: &Path) -> Result<Vec<Scenario>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let sc: Scenario = ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(sc.expand())
}

fn v(p: (f64, f64)) -> Vec2 {
    Vec2::new(p.0, p.1)
}

/// Roda o algoritmo, checa os invariantes e monta a cena.
///
/// # Errors
/// Texto com o motivo se o cenário for inválido.
pub fn build_scene(sc: &Scenario) -> Result<Scene, String> {
    let root = v(sc.root);
    let target = v(sc.target);
    let surfaces: Vec<Vec<Vec2>> = sc
        .surfaces
        .iter()
        .map(|l| l.iter().map(|p| v(*p)).collect())
        .collect();

    match &sc.kind {
        Kind::TwoBone { l1, l2, bend } => {
            let b: Bend = (*bend).into();
            let sol =
                two_bone_ik(root, *l1, *l2, target, b).map_err(|e| format!("{}: {e}", sc.name))?;
            let violations = check_two_bone(root, *l1, *l2, target, b, &sol, CHECK_TOL)
                .err()
                .into_iter()
                .collect();
            Ok(Scene {
                name: sc.name.clone(),
                caption: vec![
                    sc.name.clone(),
                    format!("l1={} l2={}", crate::svg::num(*l1), crate::svg::num(*l2)),
                    format!("bend={bend:?} reached={}", sol_reached(&sol)),
                ],
                surfaces,
                rings: vec![Ring {
                    center: root,
                    r_min: (l1 - l2).abs(),
                    r_max: l1 + l2,
                }],
                ghost: None,
                chains: vec![Chain {
                    points: vec![root, sol.joint, sol.foot],
                    violations,
                }],
                targets: vec![target],
            })
        }
        Kind::Fabrik {
            lengths,
            angles_deg,
            tolerance,
            max_iters,
        } => {
            if lengths.len() != angles_deg.len() || lengths.is_empty() {
                return Err(format!(
                    "{}: lengths e angles_deg precisam ter o mesmo tamanho (>0)",
                    sc.name
                ));
            }
            let mut initial = vec![root];
            for (l, a) in lengths.iter().zip(angles_deg) {
                let last = initial[initial.len() - 1];
                initial.push(last.add(Vec2::from_angle(a.to_radians()).scale(*l)));
            }
            let res = fabrik(&initial, target, *tolerance, *max_iters)
                .map_err(|e| format!("{}: {e}", sc.name))?;
            let violations = check_chain(root, &res.points, lengths, CHECK_TOL)
                .err()
                .into_iter()
                .collect();
            let total: f64 = lengths.iter().sum();
            let maxl = lengths.iter().copied().fold(0.0, f64::max);
            Ok(Scene {
                name: sc.name.clone(),
                caption: vec![
                    sc.name.clone(),
                    format!(
                        "{} ossos, alcance {}",
                        lengths.len(),
                        crate::svg::num(total)
                    ),
                    format!("iters={} converged={}", res.iterations, res.converged),
                ],
                surfaces,
                rings: vec![Ring {
                    center: root,
                    r_min: (2.0 * maxl - total).max(0.0),
                    r_max: total,
                }],
                ghost: Some(initial),
                chains: vec![Chain {
                    points: res.points,
                    violations,
                }],
                targets: vec![target],
            })
        }
    }
}

fn sol_reached(s: &spider_core::ik::two_bone::TwoBoneSolution) -> bool {
    s.reached
}
