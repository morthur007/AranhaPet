//! Reflexão horizontal no centro da tela e inversão do sentido de percurso.
use crate::scenario::{RectFile, ScenarioFile};
use crate::{World, WorldConfig};
use spider_core::Vec2;

pub fn mirror_scenario(source: &ScenarioFile, r_max: f64) -> Result<ScenarioFile, String> {
    let mut result = source.clone();
    let axis_sum = source.world.screen.min.x + source.world.screen.max.x;
    let reflect_rect = |rect: &mut RectFile| {
        (rect.min.x, rect.max.x) = (axis_sum - rect.max.x, axis_sum - rect.min.x);
    };
    result.name = format!("{}_mirror", source.name);
    result.start.x = axis_sum - source.start.x;
    result.heading = crate::geometry::wrap_pi(std::f64::consts::PI - source.heading);
    result.command.dir = -source.command.dir;
    for window in &mut result.world.windows {
        reflect_rect(&mut window.rect);
    }
    for action in &mut result.actions {
        action.dx = -action.dx;
        if let Some(rect) = &mut action.rect {
            reflect_rect(rect);
        }
    }
    if source.command.kind == "Goal" {
        let build = |s: &ScenarioFile| -> Result<World, String> {
            World::build(WorldConfig::try_from(s.world.clone())?, r_max).map_err(|e| e.to_string())
        };
        let original = build(source)?;
        let mirror = build(&result)?;
        let rail = original
            .rail(&source.command.rail)
            .ok_or("trilho de Goal ausente")?;
        let goal = rail.point_at(source.command.s);
        result.command.s = mirror
            .project_full(&source.command.rail, Vec2::new(axis_sum - goal.x, goal.y))
            .ok_or("Goal espelhado sem projeção")?
            .s;
    }
    Ok(result)
}
