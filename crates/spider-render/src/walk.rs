//! Cenários de marcha e relatórios visuais do estágio 2.
use crate::svg::num;
use serde::Deserialize;
use spider_core::body::{Body, BodyLimits};
use spider_core::gait::{
    BodyContour, FrameReport, GaitConfig, GaitGroup, Simulation, SpeciesConfig,
};
use spider_core::geometry::segment_distance;
use spider_core::ik::two_bone::Bend;
use spider_core::leg::LegConfig;
use spider_core::Vec2;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

const BG: &str = "#fafafa";
const GRID: &str = "#e6e6e6";
const TEXT: &str = "#222222";
const BODY: &str = "#263b50";
const STANCE: &str = "#d9e2ec";
const SWING_A: &str = "#e6a23c";
const SWING_B: &str = "#31a6a0";
const FOOT: &str = "#284b63";
const VIOLATION: &str = "#e01e1e";
const SUPPORT: &str = "#8ab17d";
const FONT: &str = "DejaVu Sans, Verdana, sans-serif";

#[derive(Debug, Clone, Deserialize)]
pub struct WalkScenarioFile {
    pub name: String,
    pub dt: f64,
    pub ticks: usize,
    pub body: BodyFile,
    pub species_file: String,
    #[serde(default)]
    pub commands: Vec<CommandSpan>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct BodyFile {
    pub pos: (f64, f64),
    pub heading: f64,
    pub max_accel: f64,
    #[serde(default)]
    pub max_decel: Option<f64>,
    pub max_omega: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct CommandSpan {
    /// Tick inicial, inclusivo.
    pub from_tick: usize,
    /// Tick final, exclusivo.
    pub until_tick: usize,
    pub v: f64,
    pub omega: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpeciesFile {
    pub body_contour: BodyContourFile,
    pub legs: Vec<LegFile>,
    pub gait: GaitFile,
    #[serde(default)]
    pub neighbor_pairs: Vec<(String, String)>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LegFile {
    pub name: String,
    pub hip: (f64, f64),
    pub home: (f64, f64),
    pub l1: f64,
    pub l2: f64,
    pub bend: BendDef,
    pub group: String,
    pub step_threshold: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub enum BendDef {
    Left,
    Right,
}

impl From<BendDef> for Bend {
    fn from(value: BendDef) -> Self {
        match value {
            BendDef::Left => Self::Left,
            BendDef::Right => Self::Right,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct BodyContourFile {
    pub half_length: f64,
    pub half_width: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GaitFile {
    pub groups: Vec<GaitGroupFile>,
    pub foot_lookahead: f64,
    pub k: f64,
    pub swing_dur_min: f64,
    pub swing_dur_max: f64,
    pub h_max: f64,
    pub max_foot_speed: f64,
    pub emergency_margin: f64,
    pub settle_threshold: f64,
    pub cooldown_ticks: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GaitGroupFile {
    pub name: String,
    pub leg_names: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct WalkRun {
    pub name: String,
    pub frames: Vec<FrameReport>,
    pub trajectory_hash: u64,
    pub dt: f64,
    /// Pares vizinhos declarados pela espécie e usados também pelas invariantes.
    pub neighbor_pairs: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClearanceMeasurement {
    pub distance_px: f64,
    pub tick: u64,
    pub first_leg: String,
    pub second_leg: String,
    pub first_segment: &'static str,
    pub second_segment: &'static str,
}

impl WalkRun {
    #[must_use]
    pub fn violations(&self) -> Vec<(u64, String)> {
        self.frames
            .iter()
            .flat_map(|frame| {
                frame
                    .violations
                    .iter()
                    .map(move |v| (frame.tick, v.to_string()))
            })
            .collect()
    }

    /// Mede a menor distância entre os mesmos segmentos usados pela invariante
    /// `check_min_segment_clearance`, percorrendo todos os ticks e pares vizinhos.
    pub fn minimum_neighbor_clearance(&self) -> Option<ClearanceMeasurement> {
        let mut minimum: Option<ClearanceMeasurement> = None;
        for frame in &self.frames {
            for (first_name, second_name) in &self.neighbor_pairs {
                let Some(first) = frame.legs.iter().find(|leg| leg.name == *first_name) else {
                    continue;
                };
                let Some(second) = frame.legs.iter().find(|leg| leg.name == *second_name) else {
                    continue;
                };
                let first_segments = [
                    (first.hip_world, first.joint_world, "hip-knee"),
                    (first.joint_world, first.ik_foot_world, "knee-foot"),
                ];
                let second_segments = [
                    (second.hip_world, second.joint_world, "hip-knee"),
                    (second.joint_world, second.ik_foot_world, "knee-foot"),
                ];
                for (a, b, first_segment) in first_segments {
                    for (c, d, second_segment) in second_segments {
                        let distance_px = segment_distance(a, b, c, d);
                        if minimum
                            .as_ref()
                            .is_none_or(|current| distance_px < current.distance_px)
                        {
                            minimum = Some(ClearanceMeasurement {
                                distance_px,
                                tick: frame.tick,
                                first_leg: first_name.clone(),
                                second_leg: second_name.clone(),
                                first_segment,
                                second_segment,
                            });
                        }
                    }
                }
            }
        }
        minimum
    }

    #[must_use]
    pub fn summary(&self) -> String {
        let violations = self.violations();
        let phases = measured_group_phases(self);
        let phase_a = phases.get("A").copied();
        let phase_b = phases.get("B").copied();
        let phase_line = match (phase_a, phase_b) {
            (Some(a), Some(b)) => format!(
                "Fase medida A/B: A={a:.3}, B={b:.3}, defasagem B−A={:.3}\n",
                (b - a).rem_euclid(1.0)
            ),
            _ => "Fase medida A/B: indisponível (ciclo completo não observado)\n".into(),
        };
        let clearance_line = self
            .minimum_neighbor_clearance()
            .map_or_else(
                || "Folga mínima entre patas vizinhas: indisponível (sem pares/frames)\n".into(),
                |measurement| {
                    format!(
                        "Folga mínima entre patas vizinhas: {:.6} px; tick={}; par={}/{}; segmentos={}/{}\n",
                        measurement.distance_px,
                        measurement.tick,
                        measurement.first_leg,
                        measurement.second_leg,
                        measurement.first_segment,
                        measurement.second_segment,
                    )
                },
            );
        let mut starts: Vec<String> = Vec::new();
        for frame in &self.frames {
            if let Some(group) = &frame.active_group {
                if starts.last() != Some(group) {
                    starts.push(group.clone());
                }
            }
        }
        let stance_min = self
            .frames
            .iter()
            .map(|f| f.legs.iter().filter(|leg| leg.stance).count())
            .min()
            .unwrap_or(0);
        let swing_count = self
            .frames
            .iter()
            .flat_map(|f| f.legs.iter())
            .filter(|leg| !leg.stance)
            .count();
        let mut report = format!(
            "Estágio 2 — {}\nTicks: {} (dt={:.6}s; duração={:.3}s)\nHash da trajetória: {:016x}\nMínimo de patas em stance: {}\nAmostras pata-em-swing: {}\nSequência de grupos: {}\n",
            self.name,
            self.frames.len().saturating_sub(1),
            self.dt,
            self.frames.len().saturating_sub(1) as f64 * self.dt,
            self.trajectory_hash,
            stance_min,
            swing_count,
            if starts.is_empty() { "nenhum".into() } else { starts.join(" → ") },
        );
        report.push_str(&phase_line);
        report.push_str(&clearance_line);
        let _ = writeln!(report, "Violações: {}", violations.len());
        for (tick, detail) in violations.iter().take(50) {
            let _ = writeln!(report, "  tick {tick}: {detail}");
        }
        report
    }
}

/// Carrega o cenário RON, resolve `species_file` relativamente ao cenário e executa a marcha.
pub fn load_walk_run(path: &Path) -> Result<WalkRun, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let scenario: WalkScenarioFile =
        ron::from_str(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
    if scenario.ticks == 0 || !(scenario.dt.is_finite() && scenario.dt > 0.0) {
        return Err(format!("{}: ticks/dt inválidos", path.display()));
    }

    let species_path = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(&scenario.species_file);
    let species_raw = std::fs::read_to_string(&species_path)
        .map_err(|e| format!("{}: {e}", species_path.display()))?;
    let species_file: SpeciesFile =
        ron::from_str(&species_raw).map_err(|e| format!("{}: {e}", species_path.display()))?;

    run_walk_commands(&scenario, species_file)
}

/// Executa os dados já resolvidos; permite escolher explicitamente o grupo inicial no ensaio.
pub fn run_walk_commands(
    scenario: &WalkScenarioFile,
    species_file: SpeciesFile,
) -> Result<WalkRun, String> {
    if scenario.ticks == 0 || !(scenario.dt.is_finite() && scenario.dt > 0.0) {
        return Err("ticks/dt inválidos".into());
    }
    validate_commands(scenario)?;
    let neighbor_pairs = species_file.neighbor_pairs.clone();
    let species = convert_species(species_file);
    let body = Body::new(
        Vec2::new(scenario.body.pos.0, scenario.body.pos.1),
        scenario.body.heading,
    );
    let limits = BodyLimits {
        max_accel: scenario.body.max_accel,
        max_decel: scenario.body.max_decel,
        max_omega: scenario.body.max_omega,
    };
    let mut sim = Simulation::new(body, limits, species, scenario.dt)?;
    let mut frames = vec![sim.initial_frame()?];
    for tick in 0..scenario.ticks {
        let command = scenario
            .commands
            .iter()
            .find(|span| span.from_tick <= tick && tick < span.until_tick);
        let (v, omega) = command.map_or((0.0, 0.0), |span| (span.v, span.omega));
        frames.push(sim.step(v, omega)?);
    }

    Ok(WalkRun {
        name: scenario.name.clone(),
        frames,
        trajectory_hash: sim.trajectory_hash(),
        dt: scenario.dt,
        neighbor_pairs,
    })
}

fn validate_commands(scenario: &WalkScenarioFile) -> Result<(), String> {
    let mut previous_end = 0;
    for (i, span) in scenario.commands.iter().enumerate() {
        if span.from_tick >= span.until_tick
            || span.until_tick > scenario.ticks
            || !span.v.is_finite()
            || !span.omega.is_finite()
        {
            return Err(format!("comando {i} tem intervalo ou valor inválido"));
        }
        if i > 0 && span.from_tick < previous_end {
            return Err(format!(
                "comandos sobrepostos ou fora de ordem no índice {i}"
            ));
        }
        previous_end = span.until_tick;
    }
    Ok(())
}

fn convert_species(file: SpeciesFile) -> SpeciesConfig {
    let legs = file
        .legs
        .into_iter()
        .map(|leg| LegConfig {
            name: leg.name,
            hip_local: Vec2::new(leg.hip.0, leg.hip.1),
            home_local: Vec2::new(leg.home.0, leg.home.1),
            l1: leg.l1,
            l2: leg.l2,
            bend: leg.bend.into(),
            group: leg.group,
            step_threshold: leg.step_threshold,
        })
        .collect();
    SpeciesConfig {
        legs,
        body_contour: BodyContour {
            half_length: file.body_contour.half_length,
            half_width: file.body_contour.half_width,
        },
        gait: GaitConfig {
            groups: file
                .gait
                .groups
                .into_iter()
                .map(|group| GaitGroup {
                    name: group.name,
                    leg_names: group.leg_names,
                })
                .collect(),
            foot_lookahead: file.gait.foot_lookahead,
            k: file.gait.k,
            swing_dur_min: file.gait.swing_dur_min,
            swing_dur_max: file.gait.swing_dur_max,
            h_max: file.gait.h_max,
            max_foot_speed: file.gait.max_foot_speed,
            emergency_margin: file.gait.emergency_margin,
            settle_threshold: file.gait.settle_threshold,
            cooldown_ticks: file.gait.cooldown_ticks,
        },
        neighbor_pairs: file.neighbor_pairs,
    }
}

/// Mede a fase relativa dos grupos a partir dos ticks reais em que entram em swing.
/// Nenhuma fase é aplicada ao agendamento; este mapa é apenas diagnóstico.
#[must_use]
pub fn measured_group_phases(run: &WalkRun) -> BTreeMap<String, f64> {
    let mut events: Vec<(String, u64)> = Vec::new();
    let mut previous: Option<String> = None;
    for frame in &run.frames {
        let current = frame.active_group.clone();
        if let Some(group) = current.as_ref() {
            if previous.as_ref() != Some(group) {
                events.push((group.clone(), frame.tick));
            }
        }
        previous = current;
    }
    if events.len() < 2 {
        return BTreeMap::new();
    }

    // Use the first complete cycle of the first group. Averaging every cycle
    // would distort the displayed phase in acceleration/stop scenarios.
    let Some((reference_group, reference_tick)) = events.first().cloned() else {
        return BTreeMap::new();
    };
    let Some(cycle_end) = events
        .iter()
        .skip(1)
        .find(|(group, tick)| group == &reference_group && *tick > reference_tick)
        .map(|(_, tick)| *tick)
    else {
        return BTreeMap::new();
    };
    let period = (cycle_end - reference_tick) as f64;
    if !period.is_finite() || period <= 0.0 {
        return BTreeMap::new();
    }

    let mut first_by_group: BTreeMap<String, u64> = BTreeMap::new();
    for (group, tick) in events {
        first_by_group
            .entry(group)
            .and_modify(|first| *first = (*first).min(tick))
            .or_insert(tick);
    }
    first_by_group
        .into_iter()
        .map(|(group, first_tick)| {
            let phase =
                ((first_tick.saturating_sub(reference_tick) as f64) / period).rem_euclid(1.0);
            (group, phase)
        })
        .collect()
}

/// Diagrama de marcha: stance/swing e fase medida no próprio histórico da simulação.
#[must_use]
pub fn render_gait_timeline(run: &WalkRun) -> String {
    let width = 1480.0;
    let left = 178.0;
    let top = 78.0;
    let row_h = 29.0;
    let chart_w = 1232.0;
    let n = run.frames.len().saturating_sub(1).max(1);
    let legs = run.frames.first().map_or(&[][..], |f| f.legs.as_slice());
    let chart_h = row_h * legs.len() as f64;
    let height = top + chart_h + 70.0;
    let phases = measured_group_phases(run);
    let mut out = svg_header(width, height, "Diagrama de marcha");
    let _ = writeln!(
        out,
        "<text x=\"24\" y=\"34\" font-size=\"22\" font-weight=\"bold\" fill=\"{TEXT}\" font-family=\"{FONT}\">{} — diagrama de marcha</text>",
        escape(&run.name)
    );
    let _ = writeln!(
        out,
        "<text x=\"24\" y=\"56\" font-size=\"12\" fill=\"{TEXT}\" font-family=\"{FONT}\">cinza/azul = stance · cor = swing · φ_medida = início observado do grupo · duração {:.2}s · {} ticks</text>",
        n as f64 * run.dt,
        n
    );

    for (row, leg) in legs.iter().enumerate() {
        let y = top + row as f64 * row_h;
        let phase_label = phases
            .get(&leg.group)
            .map_or_else(|| "--".to_string(), |phase| format!("{phase:.2}"));
        let _ = writeln!(
            out,
            "<text x=\"18\" y=\"{}\" font-size=\"12\" fill=\"{TEXT}\" font-family=\"{FONT}\">{} <tspan fill=\"#777777\">[{}] φ_med={}</tspan></text>",
            num(y + 18.0),
            escape(&leg.name),
            escape(&leg.group),
            phase_label
        );
        let _ = writeln!(
            out,
            "<rect x=\"{left}\" y=\"{}\" width=\"{chart_w}\" height=\"22\" fill=\"{STANCE}\" rx=\"3\"/>",
            num(y + 2.0)
        );
        for (i, frame) in run.frames.iter().enumerate().skip(1) {
            let Some(pose) = frame.legs.iter().find(|p| p.name == leg.name) else {
                continue;
            };
            if pose.stance {
                continue;
            }
            let x = left + (i - 1) as f64 * chart_w / n as f64;
            let w = (chart_w / n as f64 + 0.8).max(1.0);
            let fill = if pose.group == "A" { SWING_A } else { SWING_B };
            let _ = writeln!(
                out,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"22\" fill=\"{fill}\"/>",
                num(x),
                num(y + 2.0),
                num(w)
            );
        }
    }
    for mark in 0..=5 {
        let x = left + chart_w * mark as f64 / 5.0;
        let tick = n * mark / 5;
        let _ = writeln!(
            out,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{GRID}\"/><text x=\"{}\" y=\"{}\" font-size=\"11\" fill=\"{TEXT}\" text-anchor=\"middle\" font-family=\"{FONT}\">{:.1}s</text>",
            num(x),
            num(top - 4.0),
            num(x),
            num(top + chart_h),
            num(x),
            num(top + chart_h + 22.0),
            tick as f64 * run.dt
        );
    }
    let violations = run.violations();
    if let Some((tick, detail)) = violations.first() {
        let label: String = detail.chars().take(84).collect();
        let suffix = if detail.chars().count() > 84 {
            "…"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "<text x=\"{}\" y=\"{}\" fill=\"{VIOLATION}\" font-size=\"13\" font-family=\"{FONT}\">{} violações · primeira no tick {}: {}{}</text>",
            num(left),
            num(height - 12.0),
            violations.len(),
            tick,
            escape(&label),
            suffix
        );
    }
    out.push_str("</svg>\n");
    out
}

/// Retorna os quatro cantos do contorno do corpo no referencial mundial.
fn body_contour_world(frame: &FrameReport) -> Vec<Vec2> {
    let contour = frame.body_contour;
    [
        Vec2::new(-contour.half_length, -contour.half_width),
        Vec2::new(contour.half_length, -contour.half_width),
        Vec2::new(contour.half_length, contour.half_width),
        Vec2::new(-contour.half_length, contour.half_width),
    ]
    .into_iter()
    .map(|point| frame.body.pos.add(point.rotate(frame.body.heading)))
    .collect()
}

/// Rastro superior: trilha, posições iniciais, touchdowns e régua coordenada.
#[must_use]
pub fn render_trail(run: &WalkRun) -> String {
    let mut points = Vec::new();
    for frame in &run.frames {
        points.push(frame.body.pos);
        points.extend(frame.legs.iter().flat_map(|leg| {
            [
                leg.hip_world,
                leg.joint_world,
                leg.ik_foot_world,
                leg.foot_world,
            ]
        }));
    }
    if let Some(last) = run.frames.last() {
        points.extend(body_contour_world(last));
    }
    let (min_x, min_y, max_x, max_y) = bounds(&points, 90.0);
    let width = 1200.0;
    let height = 1000.0;
    let mut out = svg_header(width, height, "Rastro da marcha");
    let _ = writeln!(
        out,
        "<text x=\"22\" y=\"32\" font-family=\"{FONT}\" font-size=\"22\" font-weight=\"bold\" fill=\"{TEXT}\">{} — rastro e pegadas</text>",
        escape(&run.name)
    );
    let _ = writeln!(
        out,
        "<circle cx=\"26\" cy=\"54\" r=\"5\" fill=\"#ffffff\" stroke=\"{FOOT}\" stroke-width=\"2\"/><text x=\"38\" y=\"58\" font-size=\"11\" fill=\"{TEXT}\" font-family=\"{FONT}\">posição inicial</text><circle cx=\"160\" cy=\"54\" r=\"5\" fill=\"{SWING_A}\" stroke=\"#ffffff\" stroke-width=\"1\"/><text x=\"172\" y=\"58\" font-size=\"11\" fill=\"{TEXT}\" font-family=\"{FONT}\">touchdown</text><line x1=\"282\" y1=\"54\" x2=\"314\" y2=\"54\" stroke=\"{BODY}\" stroke-width=\"3\"/><text x=\"322\" y=\"58\" font-size=\"11\" fill=\"{TEXT}\" font-family=\"{FONT}\">trajetória do corpo</text>"
    );
    let _ = writeln!(
        out,
        "<svg x=\"44\" y=\"72\" width=\"1112\" height=\"900\" viewBox=\"{} {} {} {}\">",
        num(min_x),
        num(min_y),
        num(max_x - min_x),
        num(max_y - min_y)
    );
    out.push_str(&format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{BG}\"/>\n",
        num(min_x),
        num(min_y),
        num(max_x - min_x),
        num(max_y - min_y)
    ));
    for x in grid_values(min_x, max_x, 50.0) {
        let _ = writeln!(out, "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{GRID}\" stroke-width=\"1\"/><text x=\"{}\" y=\"{}\" font-size=\"9\" fill=\"#626b73\" font-family=\"{FONT}\">{:.0}</text>", num(x), num(min_y), num(x), num(max_y), num(x+2.0), num(max_y-5.0), x);
    }
    for y in grid_values(min_y, max_y, 50.0) {
        let _ = writeln!(out, "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{GRID}\" stroke-width=\"1\"/><text x=\"{}\" y=\"{}\" font-size=\"9\" fill=\"#626b73\" font-family=\"{FONT}\">{:.0}</text>", num(min_x), num(y), num(max_x), num(y), num(min_x+4.0), num(y-3.0), y);
    }
    let _ = writeln!(out, "<text x=\"{}\" y=\"{}\" font-size=\"12\" fill=\"{TEXT}\" font-family=\"{FONT}\">X (px)</text><text x=\"{}\" y=\"{}\" font-size=\"12\" fill=\"{TEXT}\" font-family=\"{FONT}\" transform=\"rotate(-90 {} {})\">Y (px)</text>", num((min_x+max_x)*0.5), num(max_y-18.0), num(min_x+18.0), num((min_y+max_y)*0.5), num(min_x+18.0), num((min_y+max_y)*0.5));

    let body_points: Vec<Vec2> = run.frames.iter().map(|f| f.body.pos).collect();
    let _ = writeln!(
        out,
        "<polyline points=\"{}\" fill=\"none\" stroke=\"{BODY}\" stroke-width=\"4\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>",
        polyline(&body_points)
    );

    // Posição inicial: símbolo distinto, sem ser chamada de touchdown.
    if let Some(first) = run.frames.first() {
        for pose in &first.legs {
            let _ = writeln!(
                out,
                "<circle cx=\"{}\" cy=\"{}\" r=\"4\" fill=\"#ffffff\" stroke=\"{FOOT}\" stroke-width=\"2\"><title>posição inicial {}</title></circle>",
                num(pose.foot_world.x), num(pose.foot_world.y), escape(&pose.name)
            );
        }
    }

    // Touchdown só quando uma pata realmente termina o swing e volta a stance.
    for (i, frame) in run.frames.iter().enumerate().skip(1) {
        for pose in &frame.legs {
            let previous_stance = run.frames[i - 1]
                .legs
                .iter()
                .find(|p| p.name == pose.name)
                .is_some_and(|p| p.stance);
            if pose.stance && !previous_stance {
                let fill = if pose.group == "A" { SWING_A } else { SWING_B };
                let _ = writeln!(
                    out,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"5\" fill=\"{fill}\" stroke=\"#ffffff\" stroke-width=\"1.5\"><title>touchdown {}</title></circle>",
                    num(pose.foot_world.x), num(pose.foot_world.y), escape(&pose.name)
                );
            }
        }
    }

    if let Some(last) = run.frames.last() {
        let hull = body_contour_world(last);
        let _ = writeln!(
            out,
            "<polygon points=\"{}\" fill=\"{BODY}\" fill-opacity=\"0.10\" stroke=\"{BODY}\" stroke-width=\"2\"/>",
            polyline(&hull)
        );
        if last.support_hull.len() >= 3 {
            let _ = writeln!(
                out,
                "<polygon points=\"{}\" fill=\"{SUPPORT}\" fill-opacity=\"0.18\" stroke=\"{SUPPORT}\" stroke-width=\"2\" stroke-dasharray=\"8 5\"/>",
                polyline(&last.support_hull)
            );
        }
        let body = last.body;
        let _ = writeln!(
            out,
            "<circle cx=\"{}\" cy=\"{}\" r=\"7\" fill=\"{BODY}\"/><line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{BODY}\" stroke-width=\"4\"/>",
            num(body.pos.x), num(body.pos.y), num(body.pos.x), num(body.pos.y),
            num(body.pos.x + 40.0 * body.heading.cos()), num(body.pos.y + 40.0 * body.heading.sin())
        );
    }
    out.push_str("</svg>\n</svg>\n");
    out
}

/// Junta todos os pontos desenhados (inclusive juntas e contorno) para enquadrar uma postura.
fn frame_geometry_points(frame: &FrameReport) -> Vec<Vec2> {
    let mut points = Vec::with_capacity(frame.legs.len() * 4 + 8);
    points.push(frame.body.pos);
    for leg in &frame.legs {
        points.extend([
            leg.hip_world,
            leg.joint_world,
            leg.ik_foot_world,
            leg.foot_world,
        ]);
    }
    points.extend(frame.support_hull.iter().copied());
    points.extend(body_contour_world(frame));
    points
}

/// ViewBox quadrado adaptativo por quadro; inclui todos os pontos e margem para traços.
fn frame_strip_view_box(frame: &FrameReport) -> (f64, f64, f64) {
    let points = frame_geometry_points(frame);
    let (min_x, min_y, max_x, max_y) = bounds(&points, 14.0);
    let center_x = (min_x + max_x) * 0.5;
    let center_y = (min_y + max_y) * 0.5;
    let size = (max_x - min_x).max(max_y - min_y).max(1.0);
    (center_x - size * 0.5, center_y - size * 0.5, size)
}

/// Tira de seis posturas, com enquadramento completo, hull de apoio, juntas e pés.
#[must_use]
pub fn render_frame_strip(run: &WalkRun) -> String {
    let count = 6usize;
    let cell = 280.0;
    let gap = 12.0;
    let width = count as f64 * cell + (count as f64 + 1.0) * gap;
    let height = 390.0;
    let mut out = svg_header(width, height, "Tira de quadros da marcha");
    let _ = writeln!(
        out,
        "<text x=\"16\" y=\"26\" font-size=\"19\" font-weight=\"bold\" fill=\"{TEXT}\" font-family=\"{FONT}\">{} — tira de posturas</text>",
        escape(&run.name)
    );
    if run.frames.is_empty() {
        out.push_str("</svg>\n");
        return out;
    }
    for i in 0..count {
        let index = if count <= 1 {
            0
        } else {
            i * (run.frames.len() - 1) / (count - 1)
        };
        let frame = &run.frames[index];
        let x = gap + i as f64 * (cell + gap);
        let y = 42.0;
        let _ = writeln!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{cell}\" height=\"{cell}\" rx=\"8\" fill=\"{BG}\" stroke=\"#c8cdd2\"/>",
            num(x), num(y)
        );
        let (view_x, view_y, view_size) = frame_strip_view_box(frame);
        let _ =
            writeln!(
            out,
            "<svg x=\"{}\" y=\"{}\" width=\"{cell}\" height=\"{cell}\" viewBox=\"{} {} {} {}\">",
            num(x), num(y), num(view_x), num(view_y), num(view_size), num(view_size)
        );
        if frame.support_hull.len() >= 3 {
            let _ = writeln!(
                out,
                "<polygon points=\"{}\" fill=\"{SUPPORT}\" fill-opacity=\"0.16\" stroke=\"{SUPPORT}\" stroke-width=\"2\" stroke-dasharray=\"5 4\"/>",
                polyline(&frame.support_hull)
            );
        }
        let contour = body_contour_world(frame);
        let _ = writeln!(
            out,
            "<polygon points=\"{}\" fill=\"{BODY}\" stroke=\"#ffffff\" stroke-width=\"3\"/>",
            polyline(&contour)
        );
        for leg in &frame.legs {
            let color = if leg.stance {
                FOOT
            } else if leg.group == "A" {
                SWING_A
            } else {
                SWING_B
            };
            let _ = writeln!(
                out,
                "<polyline points=\"{},{} {},{} {},{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                num(leg.hip_world.x), num(leg.hip_world.y),
                num(leg.joint_world.x), num(leg.joint_world.y),
                num(leg.ik_foot_world.x), num(leg.ik_foot_world.y)
            );
            let _ = writeln!(
                out,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{color}\" stroke=\"#ffffff\" stroke-width=\"1.2\"/>",
                num(leg.foot_world.x), num(leg.foot_world.y), num(4.0 + leg.swing_height * 0.12)
            );
        }
        for leg in &frame.legs {
            let color = if leg.stance {
                FOOT
            } else if leg.group == "A" {
                SWING_A
            } else {
                SWING_B
            };
            let _ = writeln!(
                out,
                "<circle cx=\"{}\" cy=\"{}\" r=\"4\" fill=\"#ffffff\" stroke=\"{BODY}\" stroke-width=\"1.6\"><title>quadril {}</title></circle><circle cx=\"{}\" cy=\"{}\" r=\"3.5\" fill=\"#ffffff\" stroke=\"{color}\" stroke-width=\"1.6\"><title>joelho {}</title></circle>",
                num(leg.hip_world.x), num(leg.hip_world.y), escape(&leg.name),
                num(leg.joint_world.x), num(leg.joint_world.y), escape(&leg.name)
            );
        }
        let _ = writeln!(
            out,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#ffffff\" stroke-width=\"5\" stroke-linecap=\"round\"/>",
            num(frame.body.pos.x), num(frame.body.pos.y),
            num(frame.body.pos.x + 42.0 * frame.body.heading.cos()),
            num(frame.body.pos.y + 42.0 * frame.body.heading.sin())
        );
        if !frame.violations.is_empty() {
            let _ = writeln!(
                out,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"{VIOLATION}\" stroke-width=\"5\"/>",
                num(frame.body.pos.x), num(frame.body.pos.y), num(view_size * 0.42)
            );
        }
        out.push_str("</svg>\n");
        let label = frame
            .active_group
            .as_deref()
            .map_or("apoio total".to_string(), |g| format!("swing {g}"));
        let _ = writeln!(
            out,
            "<text x=\"{}\" y=\"{}\" font-size=\"12\" fill=\"{TEXT}\" font-family=\"{FONT}\">tick {} · {:.2}s · {}</text>",
            num(x + 4.0), num(y + cell + 18.0), frame.tick, frame.tick as f64 * run.dt, label
        );
        if let Some(violation) = frame.violations.first() {
            let full = format!("tick {}: {}", frame.tick, violation);
            let shown: String = full.chars().take(34).collect();
            let suffix = if full.chars().count() > 34 { "…" } else { "" };
            let _ = writeln!(
                out,
                "<text x=\"{}\" y=\"{}\" font-size=\"10\" fill=\"{VIOLATION}\" font-family=\"{FONT}\"><title>{}</title>{}{}</text>",
                num(x + 4.0), num(y + cell + 34.0), escape(&full), escape(&shown), suffix
            );
        }
    }
    out.push_str("</svg>\n");
    out
}

/// Contact sheet com seis posturas para cada cenário de marcha.
#[must_use]
pub fn render_walk_contact_sheet(runs: &[WalkRun]) -> String {
    let width = 1800.0;
    let row_height = 408.0;
    let height = 58.0 + runs.len() as f64 * row_height;
    let mut out = svg_header(width, height, "Contact sheet — cenários de marcha");
    let _ = writeln!(out, "<text x=\"20\" y=\"26\" font-size=\"20\" font-weight=\"bold\" fill=\"{TEXT}\" font-family=\"{FONT}\">Estágio 2 — contact sheet de cenários</text>");
    out.push_str(r##"<text x="20" y="48" font-size="14">Apoio · verde | Swing A · âmbar | Swing B · turquesa | Violação · vermelho</text>"##);
    for (index, run) in runs.iter().enumerate() {
        let strip = render_frame_strip(run);
        let Some(open_end) = strip.find(">\n") else {
            continue;
        };
        let Some(close_start) = strip.rfind("</svg>") else {
            continue;
        };
        let content = &strip[open_end + 2..close_start];
        let y = 58.0 + index as f64 * row_height;
        let _ = writeln!(out, "<svg x=\"16\" y=\"{}\" width=\"1768\" height=\"390\" viewBox=\"0 0 1764 390\">{}\n</svg>", num(y), content);
    }
    out.push_str("</svg>\n");
    out
}

fn svg_header(width: f64, height: f64, title: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"{}\">\n<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n",
        num(width),
        num(height),
        num(width),
        num(height),
        escape(title)
    )
}

fn polyline(points: &[Vec2]) -> String {
    points
        .iter()
        .map(|p| format!("{},{}", num(p.x), num(p.y)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn bounds(points: &[Vec2], padding: f64) -> (f64, f64, f64, f64) {
    let mut min_x = points.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let mut min_y = points.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let mut max_x = points.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    let mut max_y = points.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return (-100.0, -100.0, 100.0, 100.0);
    }
    if max_x - min_x < 1.0 {
        min_x -= 0.5;
        max_x += 0.5;
    }
    if max_y - min_y < 1.0 {
        min_y -= 0.5;
        max_y += 0.5;
    }
    (
        min_x - padding,
        min_y - padding,
        max_x + padding,
        max_y + padding,
    )
}

fn grid_values(minimum: f64, maximum: f64, step: f64) -> Vec<f64> {
    let mut values = Vec::new();
    let mut value = (minimum / step).ceil() * step;
    while value <= maximum {
        values.push(value);
        value += step;
    }
    values
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Caminho de saída para relatórios de uma simulação.
#[must_use]
pub fn output_paths(directory: &Path, name: &str) -> [PathBuf; 4] {
    [
        directory.join(format!("{name}_gait_timeline.svg")),
        directory.join(format!("{name}_trail.svg")),
        directory.join(format!("{name}_frame_strip.svg")),
        directory.join(format!("{name}_report.txt")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scenario(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenarios/walk")
            .join(path)
    }

    #[test]
    fn required_walk_scenarios_run_without_invariant_violations() {
        for file in [
            "straight.ron",
            "accelerate_stop.ron",
            "circle.ron",
            "spin.ron",
            "zigzag.ron",
        ] {
            let run = load_walk_run(&scenario(file)).expect("cenário de marcha válido");
            assert!(
                run.violations().is_empty(),
                "{file}: {:?}",
                run.violations()
            );
            assert!(run
                .frames
                .iter()
                .all(|f| f.legs.iter().filter(|p| p.stance).count() >= 4));
        }
    }

    #[test]
    fn rust_reports_include_measured_phase_and_neighbor_clearance() {
        for file in [
            "straight.ron",
            "accelerate_stop.ron",
            "circle.ron",
            "spin.ron",
            "zigzag.ron",
        ] {
            let run = load_walk_run(&scenario(file)).expect("run válido");
            let report = run.summary();
            assert!(
                report.contains("Fase medida A/B:"),
                "{file}: fase ausente\n{report}"
            );
            assert!(
                report.contains("Folga mínima entre patas vizinhas:"),
                "{file}: folga ausente\n{report}"
            );
            assert!(
                report.contains("segmentos="),
                "{file}: identificação dos segmentos ausente\n{report}"
            );
        }

        let spin = load_walk_run(&scenario("spin.ron")).expect("spin válido");
        let minimum = spin.minimum_neighbor_clearance().expect("medida de folga");
        assert_eq!(minimum.first_leg, "L3");
        assert_eq!(minimum.second_leg, "L4");
        assert_eq!(minimum.tick, 165);
        assert!((9.6..=9.8).contains(&minimum.distance_px));
        assert_eq!(minimum.first_segment, "hip-knee");
        assert_eq!(minimum.second_segment, "hip-knee");
    }

    #[test]
    fn generic_ron_uses_option_b_link_lengths_and_preserves_total_reach() {
        let species_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../species/generic.ron");
        let raw = std::fs::read_to_string(species_path).expect("generic.ron");
        let species: SpeciesFile = ron::from_str(&raw).expect("RON válido");
        assert_eq!(species.legs.len(), 8);
        for leg in species.legs {
            assert!((leg.l1 - 90.0).abs() < 1e-12, "{} l1={}", leg.name, leg.l1);
            assert!((leg.l2 - 80.0).abs() < 1e-12, "{} l2={}", leg.name, leg.l2);
            assert!(((leg.l1 + leg.l2) - 170.0).abs() < 1e-12);
            assert!(((leg.l1 - leg.l2).abs() - 10.0).abs() < 1e-12);
        }
    }

    #[test]
    fn option_b_ik_reach_limits_hold_in_every_walk_frame() {
        for file in [
            "straight.ron",
            "accelerate_stop.ron",
            "circle.ron",
            "spin.ron",
            "zigzag.ron",
        ] {
            let run = load_walk_run(&scenario(file)).expect("run válido");
            for frame in &run.frames {
                for leg in &frame.legs {
                    let ik_distance = leg.hip_world.dist(leg.ik_foot_world);
                    let anchor_distance = leg.hip_world.dist(leg.foot_world);
                    for (kind, distance) in [("IK", ik_distance), ("âncora", anchor_distance)] {
                        assert!(
                            distance >= 10.0 - 1e-8,
                            "{file} tick {} {} ({kind}) abaixo do alcance mínimo: {distance:.9}px",
                            frame.tick,
                            leg.name
                        );
                        assert!(
                            distance <= 170.0 + 1e-8,
                            "{file} tick {} {} ({kind}) acima do alcance máximo: {distance:.9}px",
                            frame.tick,
                            leg.name
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn reports_are_deterministic_and_have_all_visual_layers() {
        let path = scenario("straight.ron");
        let a = load_walk_run(&path).expect("run a");
        let b = load_walk_run(&path).expect("run b");
        assert_eq!(a.trajectory_hash, b.trajectory_hash);
        assert_eq!(render_gait_timeline(&a), render_gait_timeline(&b));
        assert!(render_gait_timeline(&a).contains("φ_med="));
        assert!(render_trail(&a).contains("Rastro"));
        assert!(render_frame_strip(&a).contains("tira de posturas"));
    }

    #[test]
    fn visual_reports_mark_a_violation_in_red_with_its_tick_and_text() {
        let mut run = load_walk_run(&scenario("straight.ron")).expect("run");
        run.frames[120]
            .violations
            .push(spider_core::invariants::Violation {
                name: "leg_crossing",
                detail: "segmentos de L3 e L4 se interceptam".into(),
                locus: spider_core::invariants::Locus::Whole,
            });

        let timeline = render_gait_timeline(&run);
        let strip = render_frame_strip(&run);
        assert!(timeline.contains("primeira no tick 120"));
        assert!(timeline.contains("leg_crossing"));
        assert!(strip.contains("tick 120: leg_crossing"));
        assert!(strip.contains(VIOLATION));
    }

    #[test]
    fn measured_group_phase_lag_is_between_point_35_and_point_65_in_all_scenarios() {
        for file in [
            "straight.ron",
            "accelerate_stop.ron",
            "circle.ron",
            "spin.ron",
            "zigzag.ron",
        ] {
            let run = load_walk_run(&scenario(file)).expect("run");
            let phases = measured_group_phases(&run);
            let a = *phases.get("A").expect("fase medida A");
            let b = *phases.get("B").expect("fase medida B");
            let lag = (b - a).rem_euclid(1.0);
            assert!(
                (0.35..=0.65).contains(&lag),
                "{file}: fase medida A/B={a:.3}/{b:.3} (lag={lag:.3})"
            );
        }
    }

    #[test]
    fn every_joint_and_foot_is_inside_each_frame_strip_viewbox() {
        for file in [
            "straight.ron",
            "accelerate_stop.ron",
            "circle.ron",
            "spin.ron",
            "zigzag.ron",
        ] {
            let run = load_walk_run(&scenario(file)).expect("run");
            for frame in &run.frames {
                let (x, y, size) = frame_strip_view_box(frame);
                for point in frame_geometry_points(frame) {
                    assert!(
                        point.x >= x && point.x <= x + size,
                        "{file} tick {} x={} fora [{},{}]",
                        frame.tick,
                        point.x,
                        x,
                        x + size
                    );
                    assert!(
                        point.y >= y && point.y <= y + size,
                        "{file} tick {} y={} fora [{},{}]",
                        frame.tick,
                        point.y,
                        y,
                        y + size
                    );
                }
            }
        }
    }

    #[test]
    fn generic_ron_keeps_bend_uniform_by_body_side() {
        let run = load_walk_run(&scenario("straight.ron")).expect("run");
        let frame = run.frames.first().expect("frame inicial");
        for name in ["L1", "L2", "L3", "L4"] {
            let leg = frame
                .legs
                .iter()
                .find(|leg| leg.name == name)
                .expect("pata esquerda");
            assert_eq!(leg.bend, spider_core::ik::two_bone::Bend::Left, "{name}");
        }
        for name in ["R1", "R2", "R3", "R4"] {
            let leg = frame
                .legs
                .iter()
                .find(|leg| leg.name == name)
                .expect("pata direita");
            assert_eq!(leg.bend, spider_core::ik::two_bone::Bend::Right, "{name}");
        }
    }

    #[test]
    fn generic_ron_uses_symmetric_outer_hips_at_plus_minus_ninety() {
        let run = load_walk_run(&scenario("straight.ron")).expect("run");
        let frame = run.frames.first().expect("frame inicial");
        let hip_x = |name: &str| {
            frame
                .legs
                .iter()
                .find(|leg| leg.name == name)
                .expect("pata")
                .hip_world
                .x
        };
        assert!((hip_x("L1") - 90.0).abs() < 1e-9);
        assert!((hip_x("R1") - 90.0).abs() < 1e-9);
        assert!((hip_x("L4") + 90.0).abs() < 1e-9);
        assert!((hip_x("R4") + 90.0).abs() < 1e-9);
    }

    #[test]
    fn trail_labels_initial_position_and_touchdown_separately() {
        let run = load_walk_run(&scenario("straight.ron")).expect("run");
        let trail = render_trail(&run);
        assert!(trail.contains("height=\"1000\""));
        assert!(trail.contains("posição inicial"));
        assert!(trail.contains("touchdown"));
        let strip = render_frame_strip(&run);
        assert!(strip.contains("apoio total"));
        assert!(!strip.contains("repouso"));
    }

    #[test]
    fn contact_sheet_contains_all_five_walk_scenarios() {
        let runs: Vec<WalkRun> = [
            "straight.ron",
            "accelerate_stop.ron",
            "circle.ron",
            "spin.ron",
            "zigzag.ron",
        ]
        .iter()
        .map(|file| load_walk_run(&scenario(file)).expect("run válido"))
        .collect();
        let sheet = render_walk_contact_sheet(&runs);
        for name in ["straight", "accelerate_stop", "circle", "spin", "zigzag"] {
            assert!(sheet.contains(name));
        }
    }

    #[test]
    fn timeline_contains_eight_leg_rows() {
        let run = load_walk_run(&scenario("straight.ron")).expect("run");
        let svg = render_gait_timeline(&run);
        for name in ["L1", "L2", "L3", "L4", "R1", "R2", "R3", "R4"] {
            assert!(svg.contains(name), "linha ausente: {name}");
        }
    }
}
