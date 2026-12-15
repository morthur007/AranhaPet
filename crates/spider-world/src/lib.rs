//! Estágio 3: mundo, superfícies, grafo, navegação e integração com o núcleo.
#![forbid(unsafe_code)]

pub mod arena;
pub mod continuous;
pub mod elastic_silk;
pub mod free_navigation;
pub mod geometry;
pub mod graph;
pub mod invariants;
pub mod mirror;
pub mod motor;
pub mod navigation;
pub mod render;
pub mod scenario;
pub mod silk;
pub mod world;
pub mod yaw;

pub use graph::{GraphPath, NavigationGraph, RailPosition};
pub use invariants::{
    first_invalid_path_edge, first_path_point_outside_safe_zone, stance_anchor_is_valid,
    SUPPORT_FRAME_TOLERANCE,
};
pub use navigation::{
    pure_pursuit_curvature, ControlOutput, NavCommand, NavConfig, NavSample, NavState, Navigator,
    SupportFrame,
};
pub use scenario::{load_scenario, load_species, LoadedSpecies, ScenarioFile};
pub use world::{
    calculate_r_max, Rail, RailProjection, Rect, SurfaceRef, Window, WindowChange, World,
    WorldConfig, WorldError,
};
