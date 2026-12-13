#![forbid(unsafe_code)]
use spider_train::{evaluate, train_generation, Config, Env, Policy, Species, Trainer, SPECIES};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};

const HELP: &str = "spider-train train|eval|bench [--species NAME|all] [--seed N] [--ticks N]\ntrain: --population N --sigma X --learning-rate X --generations N --checkpoint PATH [--resume]\neval: --checkpoint PATH (omit for zero policy) --episodes N --fraction X\nbench: --species all --ticks 100000 --fraction 0.3\nall: --v-max-bl X (override functional Run hypothesis; not a certificate)";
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
        while let Some(k) = args.next() {
            if k == "--resume" {
                if resume {
                    return Err("duplicate --resume".into());
                }
                resume = true;
                continue;
            }
            let key = k.strip_prefix("--").ok_or("expected --option")?;
            if ![
                "species",
                "seed",
                "ticks",
                "population",
                "sigma",
                "learning-rate",
                "generations",
                "checkpoint",
                "episodes",
                "fraction",
                "v-max-bl",
            ]
            .contains(&key)
            {
                return Err(format!("unknown option {k}"));
            }
            if values
                .insert(key.into(), args.next().ok_or("missing option value")?)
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
    let s = String::from_utf8(out.stdout)
        .map_err(|e| e.to_string())?
        .trim()
        .to_owned();
    if s.len() != 40 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid git commit".into());
    }
    Ok(s)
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
fn execute() -> Result<(), String> {
    let args = Args::parse()?;
    if args.mode == "--help" || args.mode == "help" {
        println!("{HELP}");
        return Ok(());
    }
    let name = args.get(
        "species",
        if args.mode == "bench" {
            "all"
        } else {
            SPECIES[0]
        },
    );
    let seed: u64 = args.number("seed", "20261213")?;
    let max_bl = args
        .values
        .get("v-max-bl")
        .map(|x| {
            x.parse::<f64>()
                .map_err(|_| "invalid --v-max-bl".to_owned())
        })
        .transpose()?;
    let ticks: u64 = args.number(
        "ticks",
        if args.mode == "bench" {
            "100000"
        } else {
            "600"
        },
    )?;
    let fraction: f64 = args.number("fraction", "0.3")?;
    if ticks == 0 || !(0.0..=1.0).contains(&fraction) {
        return Err("invalid ticks/fraction".into());
    }
    if args.mode == "bench" {
        let names: Vec<&str> = if name == "all" {
            SPECIES.to_vec()
        } else {
            vec![name.as_str()]
        };
        println!("species\tticks/s");
        let mut failures = Vec::new();
        for n in names {
            let result = (|| -> Result<f64, String> {
                let species = Species::load(n, max_bl)?;
                let mut episode = 0u64;
                let mut count = 0;
                let start = Instant::now();
                // Count actual attempted simulation ticks, including terminal ticks;
                // reset dead episodes, and do not count resets as ticks.
                while count < ticks {
                    let mut env = Env::reset(
                        &species,
                        seed.wrapping_add(episode),
                        fraction,
                        (ticks - count).min(600),
                    )?;
                    while !env.done() {
                        env.step_baseline();
                        count += 1;
                    }
                    episode += 1;
                }
                Ok(count as f64 / start.elapsed().as_secs_f64())
            })();
            match result {
                Ok(rate) => println!("{n}\t{rate:.2}"),
                Err(e) => {
                    eprintln!("{n}: {e}");
                    failures.push(n);
                }
            }
        }
        return if failures.is_empty() {
            Ok(())
        } else {
            Err(format!("bench failed for {}", failures.join(", ")))
        };
    }
    let species = Species::load(&name, max_bl)?;
    let revision = commit()?;
    let path = PathBuf::from(args.get("checkpoint", &format!("artifacts/spider-train-{name}.txt")));
    match args.mode.as_str() {
        "train" => {
            let mut trainer = if args.resume {
                if ["seed", "ticks", "population", "sigma", "learning-rate"]
                    .iter()
                    .any(|k| args.values.contains_key(*k))
                {
                    return Err("resume restores seed/ticks/population/sigma/learning-rate; do not override".into());
                }
                Trainer::decode(
                    &fs::read_to_string(&path).map_err(|e| e.to_string())?,
                    &species,
                    &revision,
                )?
            } else {
                Trainer::new(Config {
                    seed,
                    population: args.number("population", "32")?,
                    sigma: args.number("sigma", "0.2")?,
                    learning_rate: args.number("learning-rate", "0.02")?,
                    ticks,
                })?
            };
            let generations: u64 = args.number("generations", "100")?;
            println!("generation\tticks/s\tsurvival\tmean_reward\tcenter_survival\tcurriculum_used\tcurriculum_next\tviolations");
            for _ in 0..generations {
                let fraction = trainer.curriculum;
                let start = Instant::now();
                let stats = train_generation(&species, &mut trainer)?;
                println!(
                    "{}\t{:.2}\t{:.6}\t{:.6}\t{:.6}\t{}\t{}\t{:?}",
                    trainer.generation,
                    stats.ticks as f64 / start.elapsed().as_secs_f64(),
                    stats.survival,
                    stats.mean_reward,
                    stats.center_survival,
                    fraction,
                    trainer.curriculum,
                    stats.violations
                );
                save(&path, &trainer.encode(&species, &revision))?;
            }
        }
        "eval" => {
            let episodes: usize = args.number("episodes", "16")?;
            if episodes == 0 {
                return Err("episodes must be positive".into());
            }
            let (policy, fraction) = if args.values.contains_key("checkpoint") {
                let t = Trainer::decode(
                    &fs::read_to_string(&path).map_err(|e| e.to_string())?,
                    &species,
                    &revision,
                )?;
                let f = if args.values.contains_key("fraction") {
                    fraction
                } else {
                    t.fraction()
                };
                (t.policy, f)
            } else {
                (Policy::zero(), fraction)
            };
            let rows = evaluate(&species, &policy, seed, episodes, ticks, fraction)?;
            println!("seed\tmode\talive/ticks\treward\thash\tviolations");
            let mut totals = [(0u64, 0.0); 2];
            for r in rows {
                for (i, (label, outcome)) in [("baseline", r.baseline), ("policy", r.policy)]
                    .into_iter()
                    .enumerate()
                {
                    println!(
                        "{}\t{}\t{}/{}\t{:.9}\t{:016x}\t{:?}",
                        r.seed,
                        label,
                        outcome.alive,
                        ticks,
                        outcome.reward,
                        outcome.hash,
                        outcome.violations
                    );
                    totals[i].0 += outcome.alive;
                    totals[i].1 += outcome.reward;
                }
            }
            println!("mode\tsurvival\tmean_reward");
            for (i, label) in ["baseline", "policy"].into_iter().enumerate() {
                println!(
                    "{label}\t{:.6}\t{:.6}",
                    totals[i].0 as f64 / (episodes as f64 * ticks as f64),
                    totals[i].1 / episodes as f64
                );
            }
        }
        _ => return Err(HELP.into()),
    }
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
