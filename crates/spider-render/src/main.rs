//! CLI: `spider-render render <cenario.ron> --out x.svg|png` e
//! `spider-render sheet <cenarios.ron...> --out x.png [--cols N]`.
use spider_render::scene::{build_scene, load_scenarios};
use spider_render::{
    load_walk_run, render_frame_strip, render_gait_timeline, render_scene, render_sheet,
    render_trail, render_walk_contact_sheet, Scene,
};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> String {
    "uso:\n  spider-render render <cenario.ron> [--out arquivo.svg|png]\n  spider-render sheet <cenarios.ron...> --out arquivo.svg|png [--cols N]\n  spider-render walk <cenario-marcha.ron> [--out diretorio]\n  spider-render walk-sheet <reta.ron parada.ron círculo.ron giro.ron zigue-zague.ron> --out arquivo.svg|png".to_string()
}

fn scenes_from(files: &[PathBuf]) -> Result<Vec<Scene>, String> {
    let mut scenes = Vec::new();
    for f in files {
        for sc in load_scenarios(f)? {
            scenes.push(build_scene(&sc)?);
        }
    }
    Ok(scenes)
}

fn write_out(svg: &str, out: &Path) -> Result<(), String> {
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let is_png = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if is_png {
        #[cfg(feature = "png")]
        {
            let bytes = spider_render::png::svg_to_png(svg, 1.5)?;
            return std::fs::write(out, bytes).map_err(|e| format!("{}: {e}", out.display()));
        }
        #[cfg(not(feature = "png"))]
        return Err("compilado sem a feature `png`; use --out arquivo.svg".to_string());
    }
    std::fs::write(out, svg).map_err(|e| format!("{}: {e}", out.display()))
}

fn run(args: &[String]) -> Result<(), String> {
    let cmd = args.first().ok_or_else(usage)?;
    if cmd == "walk" {
        return run_walk(&args[1..]);
    }
    if cmd == "walk-sheet" {
        return run_walk_sheet(&args[1..]);
    }
    let mut files = Vec::new();
    let mut out: Option<PathBuf> = None;
    let mut cols = 7usize;
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = Some(PathBuf::from(it.next().ok_or("--out precisa de um valor")?)),
            "--cols" => {
                cols = it
                    .next()
                    .ok_or("--cols precisa de um valor")?
                    .parse()
                    .map_err(|_| "--cols inválido".to_string())?;
            }
            _ => files.push(PathBuf::from(a)),
        }
    }
    if files.is_empty() {
        return Err(usage());
    }
    let scenes = scenes_from(&files)?;
    let bad = scenes
        .iter()
        .filter(|s| s.chains.iter().any(|c| !c.violations.is_empty()))
        .count();
    match cmd.as_str() {
        "render" => {
            if scenes.len() != 1 {
                return Err(format!(
                    "{} cenas; use `sheet` para vários casos",
                    scenes.len()
                ));
            }
            let svg = render_scene(&scenes[0]);
            let out = out.unwrap_or_else(|| PathBuf::from(format!("out/{}.svg", scenes[0].name)));
            write_out(&svg, &out)?;
            println!("{} ({bad} com violação)", out.display());
        }
        "sheet" => {
            let out = out.ok_or("sheet precisa de --out")?;
            write_out(&render_sheet(&scenes, cols), &out)?;
            println!(
                "{}: {} casos, {bad} com violação",
                out.display(),
                scenes.len()
            );
        }
        _ => return Err(usage()),
    }
    Ok(())
}

fn run_walk(args: &[String]) -> Result<(), String> {
    let scenario = args.first().ok_or_else(usage)?;
    let mut out_dir = PathBuf::from("out/walk");
    let mut it = args[1..].iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => {
                out_dir = PathBuf::from(it.next().ok_or("--out precisa de um valor")?);
            }
            _ => {
                return Err(format!(
                    "argumento desconhecido em walk: {arg}\n{}",
                    usage()
                ))
            }
        }
    }
    let run = load_walk_run(Path::new(scenario))?;
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let safe_name: String = run
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let timeline = render_gait_timeline(&run);
    let trail = render_trail(&run);
    let strip = render_frame_strip(&run);
    let report = run.summary();
    let files = [
        (
            out_dir.join(format!("{safe_name}_gait_timeline.svg")),
            timeline,
        ),
        (out_dir.join(format!("{safe_name}_trail.svg")), trail),
        (out_dir.join(format!("{safe_name}_frame_strip.svg")), strip),
    ];
    for (svg_path, svg) in files {
        write_out(&svg, &svg_path)?;
        #[cfg(feature = "png")]
        {
            let png_path = svg_path.with_extension("png");
            write_out(&svg, &png_path)?;
        }
        println!("{}", svg_path.display());
    }
    let report_path = out_dir.join(format!("{safe_name}_report.txt"));
    std::fs::write(&report_path, report).map_err(|e| format!("{}: {e}", report_path.display()))?;
    println!("{}", report_path.display());
    let violations = run.violations();
    if !violations.is_empty() {
        return Err(format!(
            "{} violações encontradas; consulte o relatório",
            violations.len()
        ));
    }
    Ok(())
}

fn run_walk_sheet(args: &[String]) -> Result<(), String> {
    let mut files = Vec::new();
    let mut out: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--out" {
            out = Some(PathBuf::from(it.next().ok_or("--out precisa de um valor")?));
        } else {
            files.push(PathBuf::from(arg));
        }
    }
    if files.len() != 5 {
        return Err(
            "walk-sheet exige os cinco cenários: reta, parada brusca, círculo, giro e zigue-zague"
                .into(),
        );
    }
    let runs = files
        .iter()
        .map(|path| load_walk_run(path))
        .collect::<Result<Vec<_>, _>>()?;
    let sheet = render_walk_contact_sheet(&runs);
    let out = out.ok_or("walk-sheet precisa de --out arquivo.svg|png")?;
    write_out(&sheet, &out)?;
    if out
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        let svg = out.with_extension("svg");
        write_out(&sheet, &svg)?;
    }
    let total_violations: usize = runs.iter().map(|run| run.violations().len()).sum();
    println!(
        "{}: {} cenários, {} violações",
        out.display(),
        runs.len(),
        total_violations
    );
    if total_violations > 0 {
        return Err("há violações nos cenários; consulte os relatórios individuais".into());
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::FAILURE
        }
    }
}
