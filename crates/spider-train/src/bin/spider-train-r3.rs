#![forbid(unsafe_code)]
use spider_train::{
    audit::{eval_seed, trace},
    es_r2::R2Trainer,
    es_r3::{generation, R3Config, R3Trainer},
    evaluate, Config, Policy, Species, Trainer, SPECIES,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};

const HELP: &str = "spider-train-r3 train|audit [--species NAME] [--seed N] [--ticks N]\ntrain: --warm-start R2_PATH | --resume | new; --checkpoint PATH --generations N --level 50\n       --population 64 --sigma 0.05 --learning-rate 0.01 --episodes-per-candidate 16 --validation-episodes 32 --finalists 8 --promotion-streak 5\naudit: --checkpoint PATH --fraction 0.5 --episodes 128 --replays 12 --out DIR [--episode-seed N]\nboth: --source-commit SHA (explicit checkpoint import) --v-max-bl X";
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
        let common = [
            "species",
            "seed",
            "ticks",
            "checkpoint",
            "v-max-bl",
            "source-commit",
        ];
        let training = [
            "warm-start",
            "generations",
            "level",
            "population",
            "sigma",
            "learning-rate",
            "episodes-per-candidate",
            "validation-episodes",
            "finalists",
            "promotion-streak",
        ];
        let audit = ["fraction", "episodes", "replays", "out", "episode-seed"];
        while let Some(k) = args.next() {
            if k == "--resume" && mode == "train" && !resume {
                resume = true;
                continue;
            }
            let key = k.strip_prefix("--").ok_or("expected --option")?;
            if !(common.contains(&key)
                || (mode == "train" && training.contains(&key))
                || (mode == "audit" && audit.contains(&key)))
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
    let out = Command::new("git")
        .arg("-C")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("git rev-parse failed".into());
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(|e| e.to_string())?
        .trim()
        .into())
}
fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}
fn save(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    let tmp = PathBuf::from(name);
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())
}
fn policy_from(path: &Path, species: &Species, revision: &str) -> Result<(Policy, u32), String> {
    let text = read(path)?;
    if text.starts_with("spider-train-r3\n") {
        let t = R3Trainer::decode(&text, species, revision)?;
        Ok((t.policy().clone(), t.level()))
    } else if text.starts_with("spider-train-r2\n") {
        let t = R2Trainer::decode(&text, species, revision)?;
        Ok((t.policy().clone(), t.level()))
    } else {
        let t = Trainer::decode(&text, species, revision)?;
        Ok((t.policy, t.curriculum))
    }
}
fn train(args: &Args, species: &Species, revision: &str, path: &Path) -> Result<(), String> {
    let mut trainer =
        if args.resume {
            if args.values.keys().any(|k| {
                !["species", "generations", "checkpoint", "v-max-bl"].contains(&k.as_str())
            }) {
                return Err("resume restores all settings; no overrides".into());
            }
            R3Trainer::decode(&read(path)?, species, revision)?
        } else {
            if path.exists() {
                return Err("checkpoint exists; use --resume or a new path".into());
            }
            let settings = R3Config {
                es: Config {
                    seed: args.number("seed", "123")?,
                    population: args.number("population", "64")?,
                    sigma: args.number("sigma", "0.05")?,
                    learning_rate: args.number("learning-rate", "0.01")?,
                    ticks: args.number("ticks", "1200")?,
                },
                training_episodes: args.number("episodes-per-candidate", "16")?,
                validation_episodes: args.number("validation-episodes", "32")?,
                finalists: args.number("finalists", "8")?,
                promotion_streak: args.number("promotion-streak", "5")?,
            };
            let (policy, level) = if let Some(source) = args.values.get("warm-start") {
                policy_from(
                    Path::new(source),
                    species,
                    &args.get("source-commit", revision),
                )?
            } else {
                (Trainer::new(settings.es)?.policy, 30)
            };
            let level = args.number("level", &level.to_string())?;
            R3Trainer::new(settings, level, policy)?
        };
    let generations: u64 = args.number("generations", "100")?;
    if generations == 0 {
        return Err("generations must be positive".into());
    }
    println!("generation\tticks/s\tpopulation_survival\tmean_reward\tincumbent_survival\tchampion_survival\tchampion_reward\tconfirmation_survival\tholdout_survival\taccepted\tsigma_used\tsigma_next\tstagnant\tstreak\tlevel_used\tlevel_next\tviolations");
    for _ in 0..generations {
        let start = Instant::now();
        let s = generation(species, &mut trainer)?;
        println!("{}\t{:.2}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{:.6}\t{}\t{:.6}\t{:.6}\t{}\t{}\t{}\t{}\t{:?}", trainer.generation(), s.ticks as f64 / start.elapsed().as_secs_f64(), s.population.survival(), s.population.reward / (s.population.budget / s.best.episode_ticks()) as f64, s.incumbent.survival(), s.champion.survival(), s.champion.reward, s.confirmation.survival(), s.holdout.survival(), s.accepted, s.sigma_used, s.sigma_next, s.stagnant, s.streak, s.used_level, trainer.level(), s.violations);
        // History only for actually accepted champions; never overwrite R2 input.
        let best = s.best.champion_v1(species, revision);
        if s.accepted
            || !path
                .with_extension(format!("best-{}.txt", s.used_level))
                .exists()
        {
            save(
                &path.with_extension(format!("best-{}.txt", s.used_level)),
                &best,
            )?;
            save(
                &path.with_extension(format!("champion-{:08}.txt", trainer.generation())),
                &best,
            )?;
        }
        save(&path.with_extension("best.txt"), &best)?;
        save(path, &trainer.encode(species, revision))?;
    }
    Ok(())
}
fn audit(args: &Args, species: &Species, revision: &str, path: &Path) -> Result<(), String> {
    let (policy, level) = if args.values.contains_key("checkpoint") {
        policy_from(path, species, &args.get("source-commit", revision))?
    } else {
        (Policy::zero(), 30)
    };
    let fraction: f64 = args.number("fraction", &(f64::from(level) / 100.0).to_string())?;
    let ticks: u64 = args.number("ticks", "1200")?;
    let episodes: usize = args.number("episodes", "128")?;
    let replays: usize = args.number("replays", "12")?;
    let seed: u64 = args.number("seed", "54321")?;
    if !(0.0..=1.0).contains(&fraction)
        || !(1..=100_000).contains(&ticks)
        || !(1..=4096).contains(&episodes)
        || !(1..=128).contains(&replays)
    {
        return Err("invalid audit limits".into());
    }
    let out = PathBuf::from(args.get("out", "artifacts/es-audit"));
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let io = |e: std::io::Error| e.to_string();
    let mut summary = BufWriter::new(fs::File::create(out.join("episodes.tsv")).map_err(io)?);
    writeln!(summary, "seed\tbaseline_alive\tpolicy_alive\tbaseline_reward\tpolicy_reward\tbaseline_hash\tpolicy_hash\tbaseline_violations\tpolicy_violations").map_err(io)?;
    let exact: Option<u64> = args
        .values
        .get("episode-seed")
        .map(|s| s.parse().map_err(|_| "invalid episode-seed".to_owned()))
        .transpose()?;
    let rows = if exact.is_some() {
        Vec::new()
    } else {
        evaluate(species, &policy, seed, episodes, ticks, fraction)?
    };
    for row in &rows {
        writeln!(
            summary,
            "{}\t{}\t{}\t{}\t{}\t{:016x}\t{:016x}\t{:?}\t{:?}",
            row.seed,
            row.baseline.alive,
            row.policy.alive,
            row.baseline.reward,
            row.policy.reward,
            row.baseline.hash,
            row.policy.hash,
            row.baseline.violations,
            row.policy.violations
        )
        .map_err(io)?;
    }
    // Balanced selection: largest improvements, largest regressions, both fail, both finish.
    let mut groups = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (i, row) in rows.iter().enumerate() {
        let delta = row.policy.alive as i64 - row.baseline.alive as i64;
        let group = if delta > 0 {
            0
        } else if delta < 0 {
            1
        } else if row.policy.alive < ticks {
            2
        } else {
            3
        };
        groups[group].push((delta.abs(), i));
    }
    for group in &mut groups {
        group.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    }
    let mut selected = Vec::new();
    if let Some(seed) = exact {
        selected.push((seed, None));
    } else {
        for rank in 0..episodes {
            for group in &groups {
                if let Some(&(_, index)) = group.get(rank) {
                    if selected.len() < replays {
                        selected.push((rows[index].seed, Some(index)));
                    }
                }
            }
            if selected.len() >= replays {
                break;
            }
        }
    }
    let mut index = BufWriter::new(fs::File::create(out.join("replays.tsv")).map_err(io)?);
    writeln!(
        index,
        "seed\tbaseline\tpolicy\tbaseline_alive\tpolicy_alive"
    )
    .map_err(io)?;
    for (episode, row) in selected {
        let baseline_name = format!("{episode}-baseline.tsv");
        let policy_name = format!("{episode}-policy.tsv");
        let a = trace(
            species,
            None,
            episode,
            ticks,
            fraction,
            &mut BufWriter::new(fs::File::create(out.join(&baseline_name)).map_err(io)?),
        )?;
        let b = trace(
            species,
            Some(&policy),
            episode,
            ticks,
            fraction,
            &mut BufWriter::new(fs::File::create(out.join(&policy_name)).map_err(io)?),
        )?;
        if let Some(i) = row {
            if a != rows[i].baseline || b != rows[i].policy {
                return Err("audit changed trajectory/outcome".into());
            }
        } else {
            writeln!(
                summary,
                "{}\t{}\t{}\t{}\t{}\t{:016x}\t{:016x}\t{:?}\t{:?}",
                episode,
                a.alive,
                b.alive,
                a.reward,
                b.reward,
                a.hash,
                b.hash,
                a.violations,
                b.violations
            )
            .map_err(io)?;
        }
        writeln!(
            index,
            "{}\t{}\t{}\t{}\t{}",
            episode, baseline_name, policy_name, a.alive, b.alive
        )
        .map_err(io)?;
        eprintln!(
            "audit seed={episode} baseline={}/{} policy={}/{}",
            a.alive, ticks, b.alive, ticks
        );
    }
    summary.flush().map_err(io)?;
    index.flush().map_err(io)?;
    save(&out.join("metadata.txt"), &format!("species={}\ncommit={}\nsource_commit={}\nfraction={}\nticks={}\nseed={}\nfirst_eval_seed={}\ncheckpoint={}\n", species.name, revision, args.get("source-commit", revision), fraction, ticks, seed, eval_seed(seed,0), path.display()))?;
    Ok(())
}
fn execute() -> Result<(), String> {
    let args = Args::parse()?;
    if args.mode == "help" || args.mode == "--help" {
        println!("{HELP}");
        return Ok(());
    }
    let name = args.get("species", SPECIES[0]);
    let max_bl = args
        .values
        .get("v-max-bl")
        .map(|s| {
            s.parse::<f64>()
                .map_err(|_| "invalid --v-max-bl".to_owned())
        })
        .transpose()?;
    let species = Species::load(&name, max_bl)?;
    let revision = commit()?;
    let path = PathBuf::from(args.get("checkpoint", &format!("artifacts/es-r3-{name}.txt")));
    match args.mode.as_str() {
        "train" => train(&args, &species, &revision, &path),
        "audit" => audit(&args, &species, &revision, &path),
        _ => Err(HELP.into()),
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
