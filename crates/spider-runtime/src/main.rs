use spider_runtime::scenario::{
    fuzz_world, load_scenario, load_species, run_scenario, ScenarioArtifacts, WorldFile,
};
use spider_world::graph::NavigationGraph;
use spider_world::render::{render_contact_sheet, render_world_map, ScenarioRender};
use spider_world::world::calculate_r_max;
use spider_world::{World, WorldConfig};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> String {
    "uso:\n  spider-world map <layout.ron> --species species/generic.ron --out <mapa.svg>\n  spider-world maps <diretorio-de-layouts> --species species/generic.ron --out <diretorio>\n  spider-world run <cenario.ron> --species species/generic.ron --out <diretorio>\n  spider-world suite <diretorio-de-cenarios> --species species/generic.ron --out <diretorio> [--fuzz-ticks 10000] [--seeds 1,2,3]\n  spider-world fuzz [--ticks 10000] [--seeds 1,2,3] [--species species/generic.ron]\n".into()
}

fn write_svg(svg: &str, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, svg).map_err(|error| format!("{}: {error}", path.display()))?;
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        let png = path.with_extension("png");
        let bytes = spider_render::png::svg_to_png(svg, 1.0)?;
        std::fs::write(&png, bytes).map_err(|error| format!("{}: {error}", png.display()))?;
    }
    Ok(())
}

fn map_file(path: &Path, out: &Path, species_path: &Path) -> Result<(), String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let file: WorldFile = ron::from_str(&text).map_err(|error| error.to_string())?;
    let species = load_species(species_path)?;
    let r_max = calculate_r_max(&species.gait.legs);
    let config: WorldConfig = file.try_into()?;
    let world = World::build(config, r_max).map_err(|error| error.to_string())?;
    let graph = NavigationGraph::build(&world);
    write_svg(&render_world_map(&world, Some(&graph), None), out)?;
    println!(
        "map={} rails={} visible_nodes={} R_max={:.2} screen_margin={:.0}",
        out.display(),
        world.rails.len(),
        graph.nodes.len(),
        world.r_max,
        world.screen_margin
    );
    Ok(())
}

fn run_scenario_file(args: &[String]) -> Result<(), String> {
    let scenario_path = args.first().ok_or_else(usage)?;
    let mut species_path = PathBuf::from("species/generic.ron");
    let mut out_dir = PathBuf::from("out/stage3");
    let mut iter = args[1..].iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--species" => {
                species_path = PathBuf::from(iter.next().ok_or("--species precisa de caminho")?)
            }
            "--out" => out_dir = PathBuf::from(iter.next().ok_or("--out precisa de diretório")?),
            _ => return Err(format!("argumento desconhecido: {arg}\n{}", usage())),
        }
    }
    let scenario = load_scenario(Path::new(scenario_path))?;
    let species = load_species(&species_path)?;
    let artifacts = run_scenario(&scenario, species)?;
    std::fs::create_dir_all(&out_dir).map_err(|error| error.to_string())?;
    let safe = artifacts
        .name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    let outputs = [
        (format!("{safe}_world_map.svg"), artifacts.world_map_svg),
        (
            format!("{safe}_path_overlay.svg"),
            artifacts.path_overlay_svg,
        ),
        (format!("{safe}_nav_plots.svg"), artifacts.nav_plots_svg),
        (format!("{safe}_frame_strip.svg"), artifacts.frame_strip_svg),
    ];
    for (name, svg) in outputs {
        write_svg(&svg, &out_dir.join(name))?;
    }
    let report_path = out_dir.join(format!("{safe}_report.txt"));
    std::fs::write(&report_path, &artifacts.report).map_err(|error| error.to_string())?;
    println!("{}", artifacts.report);
    if !artifacts.metrics.violations.is_empty() {
        return Err(format!(
            "{} violações; consulte {}",
            artifacts.metrics.violations.len(),
            report_path.display()
        ));
    }
    Ok(())
}

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn run_suite(args: &[String]) -> Result<(), String> {
    let scenario_dir = args.first().ok_or_else(usage)?;
    let mut species_path = PathBuf::from("species/generic.ron");
    let mut out_dir = PathBuf::from("artifacts/stage3");
    let mut fuzz_ticks = 10_000usize;
    let mut seeds = vec![1_u64, 0x5eed_2026, 0x1bad_b002];
    let mut iter = args[1..].iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--species" => {
                species_path = PathBuf::from(iter.next().ok_or("--species precisa de caminho")?)
            }
            "--out" => out_dir = PathBuf::from(iter.next().ok_or("--out precisa de diretório")?),
            "--fuzz-ticks" => {
                fuzz_ticks = iter
                    .next()
                    .ok_or("--fuzz-ticks precisa de valor")?
                    .parse()
                    .map_err(|_| "fuzz-ticks inválido")?
            }
            "--seeds" => {
                seeds = iter
                    .next()
                    .ok_or("--seeds precisa de valores")?
                    .split(',')
                    .map(|value| value.parse().map_err(|_| "seed inválida".to_string()))
                    .collect::<Result<Vec<_>, _>>()?
            }
            _ => return Err(format!("argumento desconhecido: {arg}\n{}", usage())),
        }
    }
    std::fs::create_dir_all(&out_dir).map_err(|error| error.to_string())?;
    let species = load_species(&species_path)?;
    let scenario_root = Path::new(scenario_dir);
    let mut files = std::fs::read_dir(scenario_root)
        .map_err(|error| error.to_string())?
        .filter_map(|result| result.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
        .filter(|path| {
            path.file_stem()
                .is_some_and(|stem| stem != "z_tie_rejected")
        })
        .collect::<Vec<_>>();
    files.sort();
    if files.is_empty() {
        return Err(format!("nenhum cenário RON em {}", scenario_root.display()));
    }

    let mut artifacts: Vec<ScenarioArtifacts> = Vec::new();
    let mut csv = String::from("scenario,status,ticks,violations,median_cross_track_px,max_cross_track_px,efficiency,final_state,min_neighbor_clearance_px,clearance_tick,clearance_pair,max_foot_radius_px,R_max_px,frame_delta_distance_px,frame_delta_ticks,surface_switches,release_events,active_nav_ticks,phase_A,phase_B,phase_lag,hash,translation_efficiency,stationary_turn_seconds,world_efficiency,world_translation_efficiency,own_distance,efficiency_own,translation_efficiency_own,turn_events\n");
    let mut summary = String::from("ESTÁGIO 3 — SUÍTE DE CENÁRIOS\n\n");
    let mut failures = 0usize;

    let mut cases = Vec::new();
    for file in &files {
        let source = load_scenario(file)?;
        let mirror = source.run_mirror;
        cases.push((source.clone(), None));
        if mirror {
            let reflected = spider_world::mirror::mirror_scenario(
                &source,
                calculate_r_max(&species.gait.legs),
            )?;
            cases.push((reflected, Some(source.name)));
        }
    }
    let mut mirror_csv = String::from("scenario,mirror,initial_group,mirror_initial_group,clearance_px,mirror_clearance_px,mirror_clearance_delta\n");
    for (scenario, original_name) in cases {
        let artifact_dir = out_dir.join(&scenario.name);
        std::fs::create_dir_all(&artifact_dir).map_err(|error| error.to_string())?;
        match run_scenario(&scenario, species.clone()) {
            Ok(mut artifact) => {
                if let Some(name) = &original_name {
                    let reference = artifacts
                        .iter()
                        .find(|a| &a.name == name)
                        .ok_or("cenário original ausente")?;
                    let original = reference.metrics.min_neighbor_clearance;
                    let reflected = artifact.metrics.min_neighbor_clearance;
                    let delta = reflected - original;
                    mirror_csv.push_str(&format!(
                        "{name},{},{},{},{original:.9},{reflected:.9},{delta:.9}\n",
                        artifact.name,
                        reference
                            .metrics
                            .first_swing_group
                            .as_deref()
                            .unwrap_or("none"),
                        artifact
                            .metrics
                            .first_swing_group
                            .as_deref()
                            .unwrap_or("none")
                    ));
                    artifact
                        .report
                        .push_str(&format!("mirror_clearance_delta={delta:.9}\n"));
                }
                let safe = artifact
                    .name
                    .chars()
                    .map(|ch| {
                        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                            ch
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>();
                for (name, svg) in [
                    (
                        format!("{safe}_world_map.svg"),
                        artifact.world_map_svg.as_str(),
                    ),
                    (
                        format!("{safe}_path_overlay.svg"),
                        artifact.path_overlay_svg.as_str(),
                    ),
                    (
                        format!("{safe}_nav_plots.svg"),
                        artifact.nav_plots_svg.as_str(),
                    ),
                    (
                        format!("{safe}_frame_strip.svg"),
                        artifact.frame_strip_svg.as_str(),
                    ),
                ] {
                    write_svg(svg, &artifact_dir.join(name))?;
                }
                std::fs::write(
                    artifact_dir.join(format!("{safe}_report.txt")),
                    &artifact.report,
                )
                .map_err(|error| error.to_string())?;
                let m = &artifact.metrics;
                let status = if m.violations.is_empty() {
                    "PASS"
                } else {
                    "FAIL"
                };
                if status == "FAIL" {
                    failures += 1;
                }
                let phase_a = m
                    .phase_a
                    .map_or_else(|| "NA".to_string(), |value| format!("{value:.6}"));
                let phase_b = m
                    .phase_b
                    .map_or_else(|| "NA".to_string(), |value| format!("{value:.6}"));
                let phase_lag = m
                    .phase_lag_b_minus_a
                    .map_or_else(|| "NA".to_string(), |value| format!("{value:.6}"));
                csv.push_str(&format!("{},{},{},{},{:.6},{:.6},{:.6},{:?},{:.6},{},{},{:.6},{:.6},{:.6},{},{},{},{},{},{},{},{:016x},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{}\n",
                    csv_cell(&artifact.name), status, m.ticks, m.violations.len(), m.median_cross_track,
                    m.max_cross_track, m.efficiency, m.final_state, m.min_neighbor_clearance,
                    m.clearance_tick, csv_cell(&m.clearance_pair), m.max_foot_radius, m.r_max,
                    m.frame_delta_distance, m.frame_delta_ticks, m.surface_switches, m.release_events,
                    m.active_nav_ticks, phase_a, phase_b, phase_lag, m.hash,
                    m.translation_efficiency, m.stationary_turn_seconds, m.efficiency, m.translation_efficiency, m.own_distance, m.efficiency_own, m.translation_efficiency_own, m.turn_events.len()));
                summary.push_str(&format!("[{status}] {} | ticks={} | violations={} | cross_track median/max={:.3}/{:.3}px | efficiency translation/total={:.3}/{:.3} | stationary turn={:.2}s | final={:?} | clearance={:.3}px @ tick {} ({}) | hash={:016x}\n",
                    artifact.name, m.ticks, m.violations.len(), m.median_cross_track, m.max_cross_track,
                    m.translation_efficiency, m.efficiency, m.stationary_turn_seconds,
                    m.final_state, m.min_neighbor_clearance, m.clearance_tick,
                    m.clearance_pair, m.hash));
                for violation in &m.violations {
                    summary.push_str(&format!("  - {violation}\n"));
                }
                artifacts.push(artifact);
            }
            Err(error) => {
                failures += 1;
                summary.push_str(&format!("[ERROR] {}: {error}\n", scenario.name));
                csv.push_str(&format!(
                    "{},{},0,1,0,0,0,ERROR,0,0,,0,0,0,0,0,0,0,NA,NA,NA,0000000000000000,NA,NA,NA,NA,NA,NA,NA,NA\n",
                    csv_cell(&scenario.name),
                    "ERROR"
                ));
            }
        }
    }

    std::fs::write(out_dir.join("mirror-clearance.csv"), mirror_csv).map_err(|e| e.to_string())?;

    // O z duplicado é um caso negativo esperado, não uma falha de suíte.
    let z_tie_path = scenario_root.join("z_tie_rejected.ron");
    let z_tie_status = if z_tie_path.exists() {
        let scenario = load_scenario(&z_tie_path)?;
        let config: WorldConfig = scenario.world.try_into()?;
        match World::build(config, calculate_r_max(&species.gait.legs)) {
            Err(error) if error.to_string().contains("DuplicateZ") => "PASS (DuplicateZ rejeitado)",
            Err(error) => {
                failures += 1;
                summary.push_str(&format!(
                    "[FAIL] z_tie_rejected: erro inesperado: {error}\n"
                ));
                "FAIL"
            }
            Ok(_) => {
                failures += 1;
                summary.push_str("[FAIL] z_tie_rejected: mundo com z duplicado foi aceito\n");
                "FAIL"
            }
        }
    } else {
        "SKIP (fixture ausente)"
    };
    summary.push_str(&format!("z_tie_rejected={z_tie_status}\n"));

    let render_items = artifacts
        .iter()
        .map(|item| ScenarioRender {
            name: &item.name,
            world_map_svg: &item.world_map_svg,
            path_overlay_svg: &item.path_overlay_svg,
            nav_plots_svg: &item.nav_plots_svg,
            frame_strip_svg: &item.frame_strip_svg,
        })
        .collect::<Vec<_>>();
    if !render_items.is_empty() {
        let contact_sheet = render_contact_sheet(&render_items, 1600.0);
        write_svg(&contact_sheet, &out_dir.join("stage3_contact_sheet.svg"))?;
    }
    std::fs::write(out_dir.join("scenario-summary.csv"), csv).map_err(|error| error.to_string())?;

    // Fuzz é repetido duas vezes por seed: o hash deve coincidir exatamente.
    summary.push_str(&format!(
        "\nfuzz_ticks_per_seed={fuzz_ticks}\nfuzz_seeds={:?}\n",
        seeds
    ));
    println!("fuzz_command=PROPTEST_CASES=10000 cargo test --workspace --locked");
    println!("fuzz_runtime_command=cargo run -p spider-runtime -- suite {} --species {} --out {} --fuzz-ticks {} --seeds {}",
        scenario_root.display(), species_path.display(), out_dir.display(), fuzz_ticks,
        seeds.iter().map(u64::to_string).collect::<Vec<_>>().join(","));
    for seed in seeds {
        match fuzz_world(seed, fuzz_ticks, &species) {
            Ok(first) => {
                match fuzz_world(seed, fuzz_ticks, &species) {
                    Ok(second) => {
                        let equal = first == second;
                        println!("fuzz_seed={seed} ticks={fuzz_ticks} hash_a={first:016x} hash_b={second:016x} equal={equal}");
                        summary.push_str(&format!("fuzz_seed={seed} hash_a={first:016x} hash_b={second:016x} equal={equal}\n"));
                        if !equal {
                            failures += 1;
                        }
                    }
                    Err(error) => {
                        failures += 1;
                        println!("fuzz_seed={seed} second_run=ERROR error={error}");
                        summary.push_str(&format!(
                            "fuzz_seed={seed} second_run=ERROR error={error}\n"
                        ));
                    }
                }
            }
            Err(error) => {
                failures += 1;
                println!("fuzz_seed={seed} first_run=ERROR error={error}");
                summary.push_str(&format!("fuzz_seed={seed} first_run=ERROR error={error}\n"));
            }
        }
    }
    summary.push_str(&format!(
        "\nscenarios={}\nfailures={}\n",
        artifacts.len(),
        failures
    ));
    std::fs::write(out_dir.join("suite-summary.txt"), &summary)
        .map_err(|error| error.to_string())?;
    println!("{}", summary);
    if failures > 0 {
        return Err(format!(
            "suíte Stage 3 terminou com {failures} falha(s); consulte {}",
            out_dir.display()
        ));
    }
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    let cmd = args.first().ok_or_else(usage)?;
    match cmd.as_str() {
        "map" => {
            if args.len() < 2 {
                return Err(usage());
            }
            let mut species = PathBuf::from("species/generic.ron");
            let mut out = None;
            let mut iter = args[2..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--species" => {
                        species = PathBuf::from(iter.next().ok_or("--species precisa de caminho")?)
                    }
                    "--out" => {
                        out = Some(PathBuf::from(
                            iter.next().ok_or("--out precisa de caminho")?,
                        ))
                    }
                    _ => return Err(usage()),
                }
            }
            map_file(
                Path::new(&args[1]),
                out.as_deref().ok_or_else(usage)?,
                &species,
            )
        }
        "maps" => {
            if args.len() < 2 {
                return Err(usage());
            }
            let mut species = PathBuf::from("species/generic.ron");
            let mut out = None;
            let mut iter = args[2..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--species" => {
                        species = PathBuf::from(iter.next().ok_or("--species precisa de caminho")?)
                    }
                    "--out" => {
                        out = Some(PathBuf::from(
                            iter.next().ok_or("--out precisa de diretório")?,
                        ))
                    }
                    _ => return Err(usage()),
                }
            }
            let source = Path::new(&args[1]);
            let output = out.as_deref().ok_or_else(usage)?;
            let mut files = std::fs::read_dir(source)
                .map_err(|error| error.to_string())?
                .filter_map(|result| result.ok())
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
                .collect::<Vec<_>>();
            files.sort();
            if files.is_empty() {
                return Err(format!("nenhum layout RON em {}", source.display()));
            }
            for file in files {
                let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("world");
                map_file(&file, &output.join(format!("{stem}.svg")), &species)?;
            }
            Ok(())
        }
        "run" => run_scenario_file(&args[1..]),
        "suite" => run_suite(&args[1..]),
        "fuzz" => {
            let mut ticks = 10_000usize;
            let mut seeds = vec![1_u64, 0x5eed_2026, 0x1bad_b002];
            let mut species_path = PathBuf::from("species/generic.ron");
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--ticks" => {
                        ticks = iter
                            .next()
                            .ok_or("--ticks precisa de valor")?
                            .parse()
                            .map_err(|_| "ticks inválido")?
                    }
                    "--seeds" => {
                        seeds = iter
                            .next()
                            .ok_or("--seeds precisa de valores")?
                            .split(',')
                            .map(|value| value.parse().map_err(|_| "seed inválida".to_string()))
                            .collect::<Result<Vec<_>, _>>()?
                    }
                    "--species" => {
                        species_path =
                            PathBuf::from(iter.next().ok_or("--species precisa de caminho")?)
                    }
                    _ => return Err(usage()),
                }
            }
            let species = load_species(&species_path)?;
            println!("fuzz_command=PROPTEST_CASES=10000 cargo run -p spider-runtime -- fuzz --ticks {ticks} --species {}", species_path.display());
            for seed in seeds {
                let first = fuzz_world(seed, ticks, &species)?;
                let second = fuzz_world(seed, ticks, &species)?;
                println!(
                    "seed={seed} ticks={ticks} hash_a={first:016x} hash_b={second:016x} equal={}",
                    first == second
                );
                if first != second {
                    return Err(format!("não determinístico para seed {seed}"));
                }
            }
            Ok(())
        }
        _ => Err(usage()),
    }
}

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}
