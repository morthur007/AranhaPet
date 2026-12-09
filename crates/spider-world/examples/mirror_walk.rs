//! Pares refletidos com o mesmo grupo inicial e com o grupo físico refletido.
use spider_render::walk::{load_walk_run, run_walk_commands, SpeciesFile, WalkScenarioFile};
use std::{fs, path::Path};

fn main() -> Result<(), String> {
    let dir = std::env::args()
        .nth(1)
        .ok_or("uso: mirror_walk DIRETORIO")?;
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut csv=String::from("scenario,variant,initial_group,original_min_px,mirror_min_px,mirror_clearance_delta,violations\n");
    for name in ["spin", "circle", "zigzag"] {
        let path = Path::new("scenarios/walk").join(format!("{name}.ron"));
        let original = load_walk_run(&path)?;
        let original_min = original
            .minimum_neighbor_clearance()
            .ok_or("sem pernas")?
            .distance_px;
        let mut mirror: WalkScenarioFile =
            ron::from_str(&fs::read_to_string(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        mirror.body.pos.0 = -mirror.body.pos.0;
        mirror.body.heading = std::f64::consts::PI - mirror.body.heading;
        for cmd in &mut mirror.commands {
            cmd.omega = -cmd.omega;
        }
        for (variant, file) in [
            ("same_group", "generic"),
            ("reflected_group", "generic_swapped"),
        ] {
            let species: SpeciesFile = ron::from_str(
                &fs::read_to_string(format!("species/{file}.ron")).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            let run = run_walk_commands(&mirror, species)?;
            let m = run.minimum_neighbor_clearance().ok_or("sem pernas")?;
            let first = run
                .frames
                .iter()
                .find_map(|f| f.active_group.as_deref())
                .unwrap_or("none");
            let n = run.violations().len();
            csv.push_str(&format!(
                "{name},{variant},{first},{original_min:.9},{:.9},{:.9},{n}\n",
                m.distance_px,
                m.distance_px - original_min
            ));
            fs::write(dir.join(format!("{name}_{variant}.txt")), run.summary())
                .map_err(|e| e.to_string())?;
            if variant == "reflected_group" && (original_min < 6.0 || m.distance_px < 6.0 || n > 0)
            {
                return Err(format!("falha no espelho físico de {name}"));
            }
        }
    }
    fs::write(dir.join("walk-mirrors.csv"), csv).map_err(|e| e.to_string())
}
