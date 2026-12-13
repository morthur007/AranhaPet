#![forbid(unsafe_code)]
use spider_train::{
    es_r2::{generation, R2Config, R2Trainer},
    evaluate, Config, Policy, Species, Trainer, SPECIES,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};

const HELP: &str = "spider-train-r2 train|eval [--species NAME] [--seed N] [--ticks N]\n\
train: --population 64 --sigma 0.05 --learning-rate 0.01 --generations 100\n\
       --episodes-per-candidate 4 --validation-episodes 32 --promotion-streak 5\n\
       --checkpoint PATH [--resume | --warm-start R1_PATH]\n\
eval:  --checkpoint PATH (omit for zero policy) --episodes 128 --fraction X\n\
both:  --v-max-bl X (same value as checkpoint)";

struct Args {
    mode: String,
    values: BTreeMap<String, String>,
    resume: bool,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut args = std::env::args().skip(1);
        let mode = args.next().ok_or(HELP)?;
        let mut values = BTreeMap::new();
        let mut resume = false;
        let common = ["species", "seed", "ticks", "checkpoint", "v-max-bl"];
        let training = [
            "population",
            "sigma",
            "learning-rate",
            "generations",
            "episodes-per-candidate",
            "validation-episodes",
            "promotion-streak",
            "warm-start",
        ];
        let evaluation = ["episodes", "fraction"];
        while let Some(k) = args.next() {
            if k == "--resume" && mode == "train" && !resume {
                resume = true;
                continue;
            }
            let key = k.strip_prefix("--").ok_or("expected --option")?;
            if !(common.contains(&key)
                || (mode == "train" && training.contains(&key))
                || (mode == "eval" && evaluation.contains(&key)))
            {
                return Err(format!("unknown option {k}"));
            }
            if values
                .insert(key.to_owned(), args.next().ok_or("missing option value")?)
                .is_some()
            {
                return Err(format!("duplicate {k}"));
            }
        }
        Ok(Self {
            mode,
            values,
            resume,
        })
    }

    fn get(&self, key: &str, default: &str) -> String {
        self.values
            .get(key)
            .cloned()
            .unwrap_or_else(|| default.into())
    }

    fn number<T: std::str::FromStr>(&self, key: &str, default: &str) -> Result<T, String> {
        self.get(key, default)
            .parse()
            .map_err(|_| format!("invalid --{key}"))
    }
}

fn commit() -> Result<String, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("git rev-parse failed".into());
    }
    let value = String::from_utf8(out.stdout)
        .map_err(|e| e.to_string())?
        .trim()
        .to_owned();
    if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid git commit".into());
    }
    Ok(value)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn save(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())
}

fn train(args: &Args, species: &Species, revision: &str, path: &Path) -> Result<(), String> {
    let mut trainer = if args.resume {
        if [
            "seed",
            "ticks",
            "population",
            "sigma",
            "learning-rate",
            "episodes-per-candidate",
            "validation-episodes",
            "promotion-streak",
            "warm-start",
        ]
        .iter()
        .any(|k| args.values.contains_key(*k))
        {
            return Err(
                "resume restores optimizer, seed, budget and curriculum; do not override".into(),
            );
        }
        R2Trainer::decode(&read(path)?, species, revision)?
    } else {
        if path.exists() {
            return Err("checkpoint already exists; use --resume or a new path".into());
        }
        let settings = R2Config {
            es: Config {
                seed: args.number("seed", "20261213")?,
                population: args.number("population", "64")?,
                sigma: args.number("sigma", "0.05")?,
                learning_rate: args.number("learning-rate", "0.01")?,
                ticks: args.number("ticks", "600")?,
            },
            training_episodes: args.number("episodes-per-candidate", "4")?,
            validation_episodes: args.number("validation-episodes", "32")?,
            promotion_streak: args.number("promotion-streak", "5")?,
        };
        let mut t = R2Trainer::new(settings)?;
        if let Some(source) = args.values.get("warm-start") {
            let old = Trainer::decode(&read(Path::new(source))?, species, revision)?;
            let accepted = t.warm_start(species, &old.policy)?;
            eprintln!("R1 warm-start accepted={accepted}");
        }
        t
    };
    let generations: u64 = args.number("generations", "100")?;
    if generations == 0 {
        return Err("generations must be positive".into());
    }
    println!("generation\tticks/s\tsurvival\tmean_reward\tincumbent_survival\tcenter_survival\tcenter_reward\tholdout_survival\tselected\tstreak_next\tcurriculum_used\tcurriculum_next\tviolations");
    for _ in 0..generations {
        let start = Instant::now();
        let stats = generation(species, &mut trainer)?;
        println!(
            "{}\t{:.2}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{}\t{}\t{}\t{}\t{:?}",
            trainer.generation(),
            stats.ticks as f64 / start.elapsed().as_secs_f64(),
            stats.survival,
            stats.mean_reward,
            stats.incumbent.survival(),
            stats.score.survival(),
            stats.score.reward,
            stats.holdout.survival(),
            stats.selected,
            stats.streak,
            stats.used_level,
            trainer.level(),
            stats.violations
        );
        let best = stats.best.encode(species, revision);
        // Preserve the champion for each level even after promotion. The
        // generic best path is the last *evaluated* level, not the next one.
        save(
            &path.with_extension(format!("best-{}.txt", stats.used_level)),
            &best,
        )?;
        save(&path.with_extension("best.txt"), &best)?;
        save(path, &trainer.encode(species, revision))?;
    }
    Ok(())
}

fn eval(args: &Args, species: &Species, revision: &str, path: &Path) -> Result<(), String> {
    let episodes: usize = args.number("episodes", "128")?;
    let ticks: u64 = args.number("ticks", "1200")?;
    let seed: u64 = args.number("seed", "9876")?;
    let (policy, default_fraction) = if args.values.contains_key("checkpoint") {
        let text = read(path)?;
        if text.starts_with("spider-train-r2\n") {
            let t = R2Trainer::decode(&text, species, revision)?;
            (t.policy().clone(), t.fraction())
        } else {
            let t = Trainer::decode(&text, species, revision)?;
            let fraction = t.fraction();
            (t.policy, fraction)
        }
    } else {
        (Policy::zero(), 0.3)
    };
    let fraction: f64 = if args.values.contains_key("fraction") {
        args.number("fraction", "0.3")?
    } else {
        default_fraction
    };
    if episodes == 0 || ticks == 0 || !(0.0..=1.0).contains(&fraction) {
        return Err("invalid evaluation settings".into());
    }
    let rows = evaluate(species, &policy, seed, episodes, ticks, fraction)?;
    println!("seed\tmode\talive/ticks\treward\thash\tviolations");
    let mut totals = [(0u64, 0.0); 2];
    for row in rows {
        for (index, (mode, outcome)) in [("baseline", row.baseline), ("policy", row.policy)]
            .into_iter()
            .enumerate()
        {
            println!(
                "{}\t{}\t{}/{}\t{:.9}\t{:016x}\t{:?}",
                row.seed,
                mode,
                outcome.alive,
                ticks,
                outcome.reward,
                outcome.hash,
                outcome.violations
            );
            totals[index].0 += outcome.alive;
            totals[index].1 += outcome.reward;
        }
    }
    println!("mode\tsurvival\tmean_reward");
    for (index, label) in ["baseline", "policy"].into_iter().enumerate() {
        println!(
            "{label}\t{:.6}\t{:.6}",
            totals[index].0 as f64 / (episodes as f64 * ticks as f64),
            totals[index].1 / episodes as f64
        );
    }
    Ok(())
}

fn execute() -> Result<(), String> {
    let args = Args::parse()?;
    if args.mode == "help" || args.mode == "--help" {
        println!("{HELP}");
        return Ok(());
    }
    if !["train", "eval"].contains(&args.mode.as_str()) {
        return Err(HELP.into());
    }
    let name = args.get("species", SPECIES[0]);
    let max_bl = args
        .values
        .get("v-max-bl")
        .map(|x| {
            x.parse::<f64>()
                .map_err(|_| "invalid --v-max-bl".to_owned())
        })
        .transpose()?;
    let species = Species::load(&name, max_bl)?;
    let revision = commit()?;
    let path = PathBuf::from(args.get("checkpoint", &format!("artifacts/es-r2-{name}.txt")));
    if args.mode == "train" {
        train(&args, &species, &revision, &path)
    } else {
        eval(&args, &species, &revision, &path)
    }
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
