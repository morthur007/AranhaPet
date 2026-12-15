//! Renderizador headless ("os olhos"): cenas -> SVG determinístico -> PNG (feature `png`).
#![forbid(unsafe_code)]

pub mod scene;
pub mod sheet;
pub mod spatial;
pub mod svg;
pub mod walk;

#[cfg(feature = "png")]
pub mod png;

#[cfg(feature = "png")]
pub mod textured;

pub use scene::{load_scenarios, Scenario, Scene};
pub use sheet::render_sheet;
pub use svg::render_scene;
pub use walk::{
    load_walk_run, measured_group_phases, render_frame_strip, render_gait_timeline, render_trail,
    render_walk_contact_sheet, WalkRun,
};
