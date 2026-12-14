//! Single-command autonomous R5 curriculum, with explicit source provenance.
use spider_train::es_r4::r5::{evaluate, generation, trace, Model, Settings, SuiteScore, Trainer};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};
const HELP:&str="spider-train-r5 train --species phidippus_regius --warm-start R4.txt --checkpoint R5.txt [--source-commit SHA] [--generations 500] [--population 32] [--episodes-per-candidate 16] [--validation-episodes 8] [--finalists 8] [--seconds 20] [--seed 123] [--sigma 0.02] [--learning-rate 0.01] [--promotion-threshold 0.95] [--promotion-streak 3] [--stall-limit 150]\ntrain --resume --checkpoint R5.txt [--source-commit SHA] [--generations 500]\neval --checkpoint R5.txt [--source-commit SHA] [--episodes 32] [--seconds 20] [--seed 87654321]\npreflight --species NAME\ntrace --checkpoint R5.txt --level N --suspension true|false --episode-seed N --out PATH";
struct Args {
    mode: String,
    values: BTreeMap<String, String>,
    resume: bool,
}
impl Args {
    fn parse() -> Result<Self, String> {
        let mut a = std::env::args().skip(1);
        let mode = a.next().unwrap_or_else(|| "help".into());
        let mut values = BTreeMap::new();
        let mut resume = false;
        while let Some(k) = a.next() {
            if k == "--resume" && !resume {
                resume = true;
                continue;
            }
            let k = k.strip_prefix("--").ok_or("expected --option")?;
            let v = a.next().ok_or("missing option value")?;
            if values.insert(k.to_owned(), v).is_some() {
                return Err("duplicate option".into());
            }
        }
        let allowed: &[&str] = match mode.as_str() {
            "train" if resume => &["species", "checkpoint", "source-commit", "generations"],
            "train" => &[
                "species",
                "warm-start",
                "checkpoint",
                "source-commit",
                "generations",
                "population",
                "episodes-per-candidate",
                "validation-episodes",
                "finalists",
                "seconds",
                "seed",
                "sigma",
                "learning-rate",
                "promotion-threshold",
                "promotion-streak",
                "stall-limit",
                "curriculum",
                "target",
                "fidelity",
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
            ],
            "preflight" => &["species"],
            "help" | "--help" => &[],
            _ => return Err(HELP.into()),
        };
        if values.keys().any(|k| !allowed.contains(&k.as_str())) || resume && mode != "train" {
            return Err("unsupported argument".into());
        }
        Ok(Self {
            mode,
            values,
            resume,
        })
    }
    fn get<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.values.get(key).map_or(default, String::as_str)
    }
    fn number<T: std::str::FromStr>(&self, key: &str, default: &str) -> Result<T, String> {
        self.get(key, default)
            .parse()
            .map_err(|_| format!("invalid --{key}"))
    }
    fn required(&self, key: &str) -> Result<&str, String> {
        self.values
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| format!("missing --{key}"))
    }
}
fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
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
fn save(path: &Path, text: &str) -> Result<(), String> {
    if let Some(p) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())
}
fn best_path(path: &Path, frontier: usize) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}.best-{frontier:02}.txt"))
}
fn cells(model: &Model, mode: &str, g: u64, score: &SuiteScore) {
    for (i, c) in score.cells.iter().enumerate() {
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
fn execute() -> Result<(), String> {
    let args = Args::parse()?;
    if matches!(args.mode.as_str(), "help" | "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let name = args.get("species", "phidippus_regius");
    let model = Model::load(name)?;
    let revision = commit()?;
    eprintln!(
        "species={name} a5_max_bl_s={:.6} a5_clock_hz={} original_v_ref_bl_s={:.6}",
        model.profile.max_bl, model.profile.hz, model.levels[0]
    );
    for (i, v) in model.levels.iter().enumerate() {
        eprintln!(
            "level={i} cap_bl_s={v:.6} fraction_a5={:.6}",
            v / model.profile.max_bl
        );
    }
    if args.mode == "preflight" {
        eprintln!("preset/windows reconstructed; not a runtime certificate");
        return Ok(());
    }
    let path = PathBuf::from(args.required("checkpoint")?);
    if args.mode == "eval" {
        let text = read(&path)?;
        let t = Trainer::decode(&text, &model, source(&args, &text, &revision)?)?;
        let (a, b) = evaluate(
            &model,
            t.policy(),
            t.frontier(),
            args.number("seed", "87654321")?,
            args.number("episodes", "32")?,
            args.number("seconds", "20")?,
        )?;
        println!("record\tgeneration\tmode\tlevel\tcap_bl_s\tfraction_a5\tsuspension\tsurvival\tspeed_attainment\tcomplete\tepisodes\tbudget_ticks\tmean_actual_bl_s\tmax_actual_bl_s");
        cells(&model, "baseline", t.generation(), &a);
        cells(&model, "champion", t.generation(), &b);
        eprintln!(
            "baseline worst={} faults={:?}\nchampion worst={} faults={:?}",
            a.worst(),
            a.violations,
            b.worst(),
            b.violations
        );
        return Ok(());
    }
    if args.mode == "trace" {
        let text = read(&path)?;
        let t = Trainer::decode(&text, &model, source(&args, &text, &revision)?)?;
        let level = args.number("level", &t.frontier().to_string())?;
        let out = PathBuf::from(args.required("out")?);
        let mut f = std::io::BufWriter::new(
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(out)
                .map_err(|e| e.to_string())?,
        );
        trace(
            &model,
            Some(t.policy()),
            level,
            args.number("suspension", "true")?,
            args.number("episode-seed", "54321")?,
            args.number("seconds", "20")?,
            &mut f,
        )?;
        use std::io::Write as _;
        f.flush().map_err(|e| e.to_string())?;
        return Ok(());
    }
    let budget: u64 = args.number("generations", "500")?;
    if budget == 0 {
        return Err("generations must be positive".into());
    }
    let mut t = if args.resume {
        let text = read(&path)?;
        Trainer::decode(&text, &model, source(&args, &text, &revision)?)?
    } else {
        if path.exists() {
            return Err("checkpoint exists; use --resume".into());
        }
        if args.get("curriculum", "auto") != "auto"
            || args.get("target", "a5") != "a5"
            || args.get("fidelity", "mixed") != "mixed"
        {
            return Err("R5 requires automatic A5 mixed fidelity".into());
        }
        let old = read(Path::new(args.required("warm-start")?))?;
        let policy = model.import(&old, source(&args, &old, &revision)?)?;
        let settings = Settings {
            seed: args.number("seed", "123")?,
            population: args.number("population", "32")?,
            episodes: args.number("episodes-per-candidate", "16")?,
            validation: args.number("validation-episodes", "8")?,
            finalists: args.number("finalists", "8")?,
            seconds: args.number("seconds", "20")?,
            sigma: args.number("sigma", "0.02")?,
            learning_rate: args.number("learning-rate", "0.01")?,
            threshold: args.number("promotion-threshold", "0.95")?,
            promotion: args.number("promotion-streak", "3")?,
            stall_limit: args.number("stall-limit", "150")?,
        };
        Trainer::new(settings, policy)?
    };
    println!("record\tgeneration\tticks/s\tlevel_used\tcap_bl_s\tfraction_a5\tlevel_next\tpopulation_mean\tselection_min\tconfirmation_min\tholdout_min\tholdout_mean\tspeed_min\taccepted\tsigma\tstreak\tstagnant\tholdout_faults");
    println!("cell_header\tgeneration\tmode\tlevel\tcap_bl_s\tfraction_a5\tsuspension\tsurvival\tspeed_attainment\tcomplete\tepisodes\tbudget_ticks\tmean_actual_bl_s\tmax_actual_bl_s");
    for _ in 0..budget {
        if t.finished() || t.stalled() {
            break;
        }
        let start = Instant::now();
        let g = generation(&model, &mut t)?;
        let cap = model.levels[g.used];
        println!("generation\t{}\t{:.2}\t{}\t{cap:.6}\t{:.6}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{}\t{:.8}\t{}\t{}\t{:?}",t.generation(),g.ticks as f64/start.elapsed().as_secs_f64(),g.used,cap/model.profile.max_bl,t.frontier(),g.population_mean,g.selection.worst(),g.confirmation.worst(),g.holdout.worst(),g.holdout.mean(),g.holdout.min_speed(),g.accepted,g.sigma,g.streak,g.stagnant,g.holdout.violations);
        cells(&model, "selection", t.generation(), &g.selection);
        cells(&model, "confirmation", t.generation(), &g.confirmation);
        cells(&model, "archive", t.generation(), &g.archive);
        cells(&model, "holdout", t.generation(), &g.holdout);
        save(&best_path(&path, g.used), &g.best.encode(&model, &revision))?;
        save(&path, &t.encode(&model, &revision))?;
    }
    eprintln!(
        "R5 stop={} generation={} level={} cap_bl_s={:.6}",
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
