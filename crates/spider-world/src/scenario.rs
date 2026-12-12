//! Tipos RON e carregadores compartilhados por navegação e runtime.
use crate::navigation::NavConfig;
use crate::world::{Rect, Window, WorldConfig};
use serde::Deserialize;
use spider_core::gait::{BodyContour, GaitConfig, GaitGroup, SpeciesConfig};
use spider_core::ik::two_bone::Bend;
use spider_core::{LegConfig, Vec2};
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct PointFile {
    pub x: f64,
    pub y: f64,
}
impl From<PointFile> for Vec2 {
    fn from(value: PointFile) -> Self {
        Vec2::new(value.x, value.y)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RectFile {
    pub min: PointFile,
    pub max: PointFile,
}
impl TryFrom<RectFile> for Rect {
    type Error = String;
    fn try_from(value: RectFile) -> Result<Self, Self::Error> {
        Rect::new(value.min.into(), value.max.into())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct WindowFile {
    pub id: String,
    pub rect: RectFile,
    pub z: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WorldFile {
    pub screen: RectFile,
    #[serde(default)]
    pub windows: Vec<WindowFile>,
    #[serde(default)]
    pub rail_offset: f64,
    #[serde(default = "default_margin_extra")]
    pub margin_extra: f64,
}

fn default_margin_extra() -> f64 {
    10.0
}

impl TryFrom<WorldFile> for WorldConfig {
    type Error = String;
    fn try_from(value: WorldFile) -> Result<Self, Self::Error> {
        Ok(Self {
            screen: value.screen.try_into()?,
            windows: value
                .windows
                .into_iter()
                .map(|window| {
                    Ok(Window {
                        id: window.id,
                        rect: window.rect.try_into()?,
                        z: window.z,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?,
            rail_offset: value.rail_offset,
            margin_extra: value.margin_extra,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NavConfigFile {
    pub v_cruise: f64,
    pub nav_ld_min: f64,
    pub nav_ld_max: f64,
    pub nav_k_ld: f64,
    pub vertex_turn_angle: f64,
    pub vertex_tol: f64,
    pub turn_stop_angle: f64,
    pub turn_resume_angle: f64,
    pub goal_tolerance: f64,
    pub attach_dist: f64,
    #[serde(default)]
    pub support_switch: crate::navigation::SupportSwitchConfig,
    pub max_frame_speed: f64,
    pub max_accel: f64,
    #[serde(default)]
    pub max_decel: Option<f64>,
    pub max_omega: f64,
    /// Taxa de guinada da marcha em rad/s. Unidade igual à de `max_omega`, sem conversão para graus.
    pub gait_yaw_rate: f64,
    #[serde(default = "default_v_giro_max")]
    pub v_giro_max: f64,
}
fn default_v_giro_max() -> f64 {
    1.0
}
impl From<NavConfigFile> for NavConfig {
    fn from(value: NavConfigFile) -> Self {
        Self {
            v_cruise: value.v_cruise,
            nav_ld_min: value.nav_ld_min,
            nav_ld_max: value.nav_ld_max,
            nav_k_ld: value.nav_k_ld,
            vertex_turn_angle: value.vertex_turn_angle.to_radians(),
            vertex_tol: value.vertex_tol,
            turn_stop_angle: value.turn_stop_angle.to_radians(),
            turn_resume_angle: value.turn_resume_angle.to_radians(),
            goal_tolerance: value.goal_tolerance,
            attach_dist: value.attach_dist,
            support_switch: value.support_switch,
            max_frame_speed: value.max_frame_speed,
            max_accel: value.max_accel,
            max_decel: value.max_decel,
            max_omega: value.max_omega,
            gait_yaw_rate: value.gait_yaw_rate,
            yaw_table: None,
            motor: None,
            v_giro_max: value.v_giro_max,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpeciesFile {
    pub nav: NavConfigFile,
    pub body_contour: BodyContourFile,
    pub legs: Vec<LegFile>,
    pub gait: GaitFile,
    pub neighbor_pairs: Vec<(String, String)>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct BodyContourFile {
    pub half_length: f64,
    pub half_width: f64,
}
#[derive(Debug, Clone, Deserialize)]
pub struct LegFile {
    pub name: String,
    pub hip: (f64, f64),
    pub home: (f64, f64),
    pub l1: f64,
    pub l2: f64,
    pub bend: BendFile,
    pub group: String,
    pub step_threshold: f64,
}
#[derive(Debug, Clone, Deserialize)]
pub enum BendFile {
    Left,
    Right,
}
#[derive(Debug, Clone, Deserialize)]
pub struct GroupFile {
    pub name: String,
    pub leg_names: Vec<String>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct GaitFile {
    pub groups: Vec<GroupFile>,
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

impl From<SpeciesFile> for SpeciesConfig {
    fn from(value: SpeciesFile) -> Self {
        let legs = value
            .legs
            .into_iter()
            .map(|leg| LegConfig {
                name: leg.name,
                hip_local: Vec2::new(leg.hip.0, leg.hip.1),
                home_local: Vec2::new(leg.home.0, leg.home.1),
                l1: leg.l1,
                l2: leg.l2,
                bend: match leg.bend {
                    BendFile::Left => Bend::Left,
                    BendFile::Right => Bend::Right,
                },
                group: leg.group,
                step_threshold: leg.step_threshold,
            })
            .collect();
        let groups = value
            .gait
            .groups
            .into_iter()
            .map(|group| GaitGroup {
                name: group.name,
                leg_names: group.leg_names,
            })
            .collect();
        SpeciesConfig {
            legs,
            body_contour: BodyContour {
                half_length: value.body_contour.half_length,
                half_width: value.body_contour.half_width,
            },
            gait: GaitConfig {
                groups,
                foot_lookahead: value.gait.foot_lookahead,
                k: value.gait.k,
                swing_dur_min: value.gait.swing_dur_min,
                swing_dur_max: value.gait.swing_dur_max,
                h_max: value.gait.h_max,
                max_foot_speed: value.gait.max_foot_speed,
                emergency_margin: value.gait.emergency_margin,
                settle_threshold: value.gait.settle_threshold,
                cooldown_ticks: value.gait.cooldown_ticks,
            },
            neighbor_pairs: value.neighbor_pairs,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CommandFile {
    pub kind: String,
    #[serde(default)]
    pub rail: String,
    #[serde(default)]
    pub s: f64,
    #[serde(default = "default_dir")]
    pub dir: i8,
}
fn default_dir() -> i8 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct ActionFile {
    pub tick: u64,
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub dx: f64,
    #[serde(default)]
    pub dy: f64,
    #[serde(default)]
    pub rect: Option<RectFile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScenarioFile {
    pub name: String,
    pub world: WorldFile,
    pub start: PointFile,
    pub heading: f64,
    pub command: CommandFile,
    pub ticks: u64,
    #[serde(default)]
    pub actions: Vec<ActionFile>,
    #[serde(default = "default_cross_track_limit")]
    pub cross_track_limit: f64,
    /// Alguns cenários (ex.: trecho ocluído sem rota alternativa) podem terminar Blocked.
    #[serde(default)]
    pub allow_blocked: bool,
    #[serde(default)]
    pub expected_frame_delta_min: f64,
    #[serde(default)]
    pub expect_surface_switch: bool,
    #[serde(default)]
    pub expects_translation: bool,
    #[serde(default)]
    pub attainable_efficiency: bool,
    #[serde(default)]
    pub run_mirror: bool,
    #[serde(default)]
    pub expect_release: bool,
}
fn default_cross_track_limit() -> f64 {
    10.0
}

#[derive(Debug, Clone)]
pub struct LoadedSpecies {
    pub gait: SpeciesConfig,
    pub nav: NavConfig,
}

pub fn load_species(path: &Path) -> Result<LoadedSpecies, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let parsed: SpeciesFile =
        ron::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut nav = NavConfig::from(parsed.nav.clone());
    if let (Some(parent), Some(file)) = (path.parent(), path.file_name()) {
        let table = parent.join("yaw").join(file);
        match std::fs::read_to_string(&table) {
            Ok(text) => {
                nav.yaw_table =
                    Some(ron::from_str(&text).map_err(|e| format!("{}: {e}", table.display()))?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", table.display())),
        }
        // Presence of this separate candidate file is the integration opt-in.
        // The moving yaw table stays byte-for-byte unchanged.
        let motor = parent.join("motor").join(file);
        match std::fs::read_to_string(&motor) {
            Ok(text) => {
                nav.motor =
                    Some(ron::from_str(&text).map_err(|e| format!("{}: {e}", motor.display()))?);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", motor.display())),
        }
    }
    nav.validate()?;
    let gait = parsed.into();
    Ok(LoadedSpecies { gait, nav })
}

pub fn load_scenario(path: &Path) -> Result<ScenarioFile, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    ron::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}
