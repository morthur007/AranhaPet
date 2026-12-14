//! R5.1 deliberately uses a separate checkpoint and executable.
use spider_train::es_r4::r5::{
    r51::{self, R51},
    Model, SuiteScore,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};
const HELP:&str="spider-train-r51 train --species phidippus_regius --warm-start R5.txt --source-commit SHA --checkpoint R51.txt [--generations 500]\ntrain --resume --checkpoint R51.txt [--source-commit SHA] [--generations 500]\neval --checkpoint R5_OR_R51.txt [--source-commit SHA] [--episodes 128] [--seconds 20] [--seed 87654321]\ntrace --checkpoint R5_OR_R51.txt [--source-commit SHA] --level N --suspension true|false --episode-seed N --out TRACE.tsv --diagnostic DIAG.tsv [--baseline] [--seconds 20]";
struct Args {
    mode: String,
    values: BTreeMap<String, String>,
    resume: bool,
    baseline: bool,
}
impl Args {
    fn parse() -> Result<Self, String> {
        let mut a = std::env::args().skip(1);
        let mode = a.next().unwrap_or_else(|| "help".into());
        let mut values = BTreeMap::new();
        let mut resume = false;
        let mut baseline = false;
        while let Some(k) = a.next() {
            if k == "--resume" && !resume {
                resume = true;
                continue;
            }
            if k == "--baseline" && !baseline {
                baseline = true;
                continue;
            }
            let k = k.strip_prefix("--").ok_or("expected --option")?;
            let v = a.next().ok_or("missing value")?;
            if values.insert(k.to_owned(), v).is_some() {
                return Err("duplicate option".into());
            }
        }
        let allowed: &[&str] = match mode.as_str() {
            "train" if resume => &["species", "checkpoint", "source-commit", "generations"],
            "train" => &[
                "species",
                "checkpoint",
                "source-commit",
                "generations",
                "warm-start",
            ],
            "eval" => &[
                "species",
                "checkpoint",
                "source-commit",
                "episodes",
                "seconds",
                "seed",
            ],
            "trace" => &[
                "species",
                "checkpoint",
                "source-commit",
                "level",
                "suspension",
                "episode-seed",
                "seconds",
                "out",
                "diagnostic",
            ],
            "help" | "--help" => &[],
            _ => return Err(HELP.into()),
        };
        if values.keys().any(|k| !allowed.contains(&k.as_str()))
            || resume && mode != "train"
            || baseline && mode != "trace"
        {
            return Err("unsupported argument".into());
        }
        Ok(Self {
            mode,
            values,
            resume,
            baseline,
        })
    }
    fn get<'a>(&'a self, k: &str, default: &'a str) -> &'a str {
        self.values.get(k).map_or(default, String::as_str)
    }
    fn required(&self, k: &str) -> Result<&str, String> {
        self.values
            .get(k)
            .map(String::as_str)
            .ok_or_else(|| format!("missing --{k}"))
    }
    fn number<T: std::str::FromStr>(&self, k: &str, default: &str) -> Result<T, String> {
        self.get(k, default)
            .parse()
            .map_err(|_| format!("invalid --{k}"))
    }
}
fn commit() -> Result<String, String> {
    let r = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|e| e.to_string())?;
    if !r.status.success() {
        return Err("git revision unavailable".into());
    }
    Ok(String::from_utf8(r.stdout)
        .map_err(|e| e.to_string())?
        .trim()
        .to_owned())
}
fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}
fn source<'a>(args: &'a Args, text: &'a str, revision: &'a str) -> Result<&'a str, String> {
    let saved = text
        .lines()
        .find_map(|l| l.strip_prefix("commit="))
        .ok_or("checkpoint has no commit")?;
    let expected = args.get("source-commit", revision);
    if saved != expected {
        return Err(format!(
            "checkpoint commit {saved} differs; provide --source-commit {saved}"
        ));
    }
    Ok(expected)
}
fn parent(path: &Path) -> Result<(), String> {
    if let Some(p) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn save(path: &Path, text: &str) -> Result<(), String> {
    parent(path)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())
}
fn writer(path: &Path) -> Result<BufWriter<fs::File>, String> {
    parent(path)?;
    Ok(BufWriter::new(
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?,
    ))
}
fn best_path(path: &Path, f: usize) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}.best-{f:02}.txt"))
}
fn cells(model: &Model, mode: &str, g: u64, s: &SuiteScore) {
    for (i, c) in s.cells.iter().enumerate() {
        println!(
            "cell\t{g}\t{mode}\t{}\t{:.6}\t{:.6}\t{}\t{:.6}\t{:.6}\t{}\t{}\t{}\t{:.6}\t{:.6}",
            i / 2,
            model.levels[i / 2],
            model.levels[i / 2] / model.profile.max_bl,
            i % 2,
            c.survival(),
            c.speed(),
            c.complete,
            c.episodes,
            c.budget,
            c.mean_bl_s(),
            c.speed_max
        );
    }
}
fn header() {
    println!("cell_header\tgeneration\tmode\tlevel\tcap_bl_s\tfraction_a5\tsuspension\tsurvival\tspeed_attainment\tcomplete\tepisodes\tbudget_ticks\tmean_actual_bl_s\tmax_actual_bl_s");
    println!("authority_header\tgeneration\tlevel\tcap_bl_s\tx\ty\tduration\theight\tearly");
}
fn authority(model: &Model, t: &R51) {
    for (i, a) in t.authority().iter().enumerate().take(t.frontier() + 1) {
        println!(
            "authority\t{}\t{i}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}",
            t.generation(),
            model.levels[i],
            a[0],
            a[1],
            a[2],
            a[3],
            a[4]
        );
    }
}
fn load(
    args: &Args,
    path: &Path,
    model: &Model,
    revision: &str,
    allow_legacy: bool,
) -> Result<R51, String> {
    let text = read(path)?;
    let commit = source(args, &text, revision)?;
    if allow_legacy && text.starts_with("spider-train-r5-196-34-v1\n") {
        R51::import(&text, model, commit)
    } else {
        R51::decode(&text, model, commit)
    }
}
fn execute() -> Result<(), String> {
    let args = Args::parse()?;
    if matches!(args.mode.as_str(), "help" | "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let model = Model::load(args.get("species", "phidippus_regius"))?;
    let revision = commit()?;
    let path = PathBuf::from(args.required("checkpoint")?);
    if args.mode == "eval" {
        let t = load(&args, &path, &model, &revision, true)?;
        let (a, b, pairs) = r51::evaluate(
            &model,
            &t,
            args.number("seed", "87654321")?,
            args.number("episodes", "128")?,
            args.number("seconds", "20")?,
        )?;
        header();
        authority(&model, &t);
        cells(&model, "baseline", t.generation(), &a);
        cells(&model, "champion", t.generation(), &b);
        println!("pair_header\tlevel\tsuspension\tseed\tbaseline_alive\tchampion_alive\tbudget\tbaseline_faults\tchampion_faults");
        for p in pairs {
            println!(
                "pair\t{}\t{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}",
                p.level,
                u8::from(p.suspension),
                p.seed,
                p.baseline_alive,
                p.champion_alive,
                p.budget,
                p.baseline_faults,
                p.champion_faults
            );
        }
        eprintln!(
            "baseline worst={} faults={:?}\nhybrid worst={} faults={:?}",
            a.worst(),
            a.violations,
            b.worst(),
            b.violations
        );
        return Ok(());
    }
    if args.mode == "trace" {
        let t = load(&args, &path, &model, &revision, true)?;
        let out = PathBuf::from(args.required("out")?);
        let diag = PathBuf::from(args.required("diagnostic")?);
        if out == diag || out.exists() || diag.exists() {
            return Err("trace outputs must be distinct new files".into());
        }
        let mut w = writer(&out)?;
        let mut d = writer(&diag)?;
        r51::trace(
            &model,
            &t,
            args.number("level", &t.frontier().to_string())?,
            args.number("suspension", "true")?,
            args.number("episode-seed", "54321")?,
            args.number("seconds", "20")?,
            args.baseline,
            &mut w,
            &mut d,
        )?;
        w.flush().map_err(|e| e.to_string())?;
        d.flush().map_err(|e| e.to_string())?;
        return Ok(());
    }
    let budget: u64 = args.number("generations", "500")?;
    if budget == 0 {
        return Err("generations must be positive".into());
    }
    let mut t = if args.resume {
        load(&args, &path, &model, &revision, false)?
    } else {
        if path.exists() {
            return Err("checkpoint exists; use --resume or a fresh R5.1 file".into());
        }
        let old = Path::new(args.required("warm-start")?);
        if old == path.as_path() {
            return Err("refusing to overwrite R5 checkpoint".into());
        }
        let text = read(old)?;
        let t = R51::import(&text, &model, source(&args, &text, &revision)?)?;
        eprintln!(
            "R5.1 imported generation={} frontier={} (A5 starts at zero authority)",
            t.generation(),
            t.frontier()
        );
        save(&path, &t.encode(&model, &revision))?;
        t
    };
    println!("record\tgeneration\tticks/s\tlevel_used\tcap_bl_s\tlevel_next\tstage\tselection_min\tconfirmation_min\tarchive_min\tholdout_min\tholdout_mean\tspeed_min\tbaseline_holdout_min\taccepted\tsigma\tstreak\tstagnant\tholdout_faults");
    header();
    authority(&model, &t);
    for _ in 0..budget {
        if t.finished() || t.stalled() {
            break;
        }
        let start = Instant::now();
        let g = r51::generation(&model, &mut t)?;
        println!("generation\t{}\t{:.2}\t{}\t{:.6}\t{}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{}\t{:.8}\t{}\t{}\t{:?}",t.generation(),g.ticks as f64/start.elapsed().as_secs_f64(),g.used,model.levels[g.used],t.frontier(),g.stage,g.selection.worst(),g.confirmation.worst(),g.archive.worst(),g.holdout.worst(),g.holdout.mean(),g.holdout.min_speed(),g.baseline_holdout.worst(),g.accepted,g.sigma,g.streak,g.stagnant,g.holdout.violations);
        cells(&model, "selection", t.generation(), &g.selection);
        cells(&model, "confirmation", t.generation(), &g.confirmation);
        cells(&model, "archive", t.generation(), &g.archive);
        cells(&model, "holdout", t.generation(), &g.holdout);
        cells(
            &model,
            "baseline_holdout",
            t.generation(),
            &g.baseline_holdout,
        );
        authority(&model, &g.best);
        save(&best_path(&path, g.used), &g.best.encode(&model, &revision))?;
        save(&path, &t.encode(&model, &revision))?;
    }
    eprintln!(
        "R5.1 stop={} generation={} level={} cap_bl_s={:.6}",
        if t.finished() {
            "target-qualified"
        } else if t.stalled() {
            "stagnation"
        } else {
            "generation-budget"
        },
        t.generation(),
        t.frontier(),
        model.levels[t.frontier()]
    );
    Ok(())
}
fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
