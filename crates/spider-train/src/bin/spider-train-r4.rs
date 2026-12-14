#![forbid(unsafe_code)]
use spider_train::{
    es_r4::{
        import_policy,
        optimizer::{generation, R4Config, R4Trainer},
        rollout, trace, Policy, Species,
    },
    Config, SPECIES,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Instant,
};

const HELP: &str = "spider-train-r4 train|eval|trace|spatialize|bench --species NAME
train: --warm-start R2_PATH | --resume | new; --checkpoint PATH --generations N --level 50
       --population 64 --sigma 0.02 --learning-rate 0.01 --episodes-per-candidate 16 --validation-episodes 32 --finalists 8 --promotion-streak 5
eval: --checkpoint PATH --fraction 0.5 --episodes 128 --ticks 1200 --seed 54321
trace: --checkpoint PATH --episode-seed N --fraction 0.5 --ticks 1200 --out FILE
spatialize: --trace FILE --out FILE (frozen R3 trace, no policy needed)
bench: --episodes 32 --ticks 1200 --fraction 0.3
--source-commit SHA explicit import --v-max-bl X";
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
        let audit = ["fraction", "episodes", "out", "episode-seed", "trace"];
        while let Some(k) = args.next() {
            if k == "--resume" && mode == "train" && !resume {
                resume = true;
                continue;
            }
            let key = k.strip_prefix("--").ok_or("expected --option")?;
            if !(common.contains(&key)
                || (mode == "train" && training.contains(&key))
                || (["eval", "trace", "spatialize", "bench"].contains(&mode.as_str())
                    && audit.contains(&key)))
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
    import_policy(species, &read(path)?, revision)
}
fn train(args: &Args, species: &Species, revision: &str, path: &Path) -> Result<(), String> {
    let mut trainer = if args.resume {
        if args.values.keys().any(|k| {
            ![
                "species",
                "generations",
                "checkpoint",
                "v-max-bl",
                "source-commit",
            ]
            .contains(&k.as_str())
        }) {
            return Err("resume restores all settings; no overrides".into());
        }
        R4Trainer::decode(&read(path)?, species, &args.get("source-commit", revision))?
    } else {
        if path.exists() {
            return Err("checkpoint exists; use --resume or a new path".into());
        }
        let settings = R4Config {
            es: Config {
                seed: args.number("seed", "123")?,
                population: args.number("population", "64")?,
                sigma: args.number("sigma", "0.02")?,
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
            (Policy::initial(settings.es.seed), 30)
        };
        let level = args.number("level", &level.to_string())?;
        R4Trainer::new(settings, level, policy)?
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
        let best = s.best.champion_weights(species, revision);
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
fn eval(
    args: &Args,
    species: &Species,
    revision: &str,
    path: &Path,
    bench: bool,
) -> Result<(), String> {
    let (policy, level) = if args.values.contains_key("checkpoint") {
        policy_from(path, species, &args.get("source-commit", revision))?
    } else {
        (Policy::zero(), 30)
    };
    let fraction: f64 = args.number("fraction", &(f64::from(level) / 100.0).to_string())?;
    let ticks: u64 = args.number("ticks", "1200")?;
    let episodes: usize = args.number("episodes", if bench { "32" } else { "128" })?;
    let seed: u64 = args.number("seed", "54321")?;
    if !(1..=100_000).contains(&ticks)
        || !(1..=4096).contains(&episodes)
        || !(0.0..=1.0).contains(&fraction)
    {
        return Err("invalid eval limits".into());
    }
    let start = Instant::now();
    let mut total = 0;
    let mut alive = [0u64; 2];
    let mut reward = [0.0; 2];
    let mut complete = [0u64; 2];
    let mut faults = [BTreeMap::<String, u64>::new(), BTreeMap::new()];
    if !bench {
        println!("seed\tbaseline_alive\tpolicy_alive\tbaseline_reward\tpolicy_reward\tbaseline_hash\tpolicy_hash\tbaseline_violations\tpolicy_violations");
    }
    for i in 0..episodes {
        let episode = spider_train::audit::eval_seed(seed, i);
        let a = rollout(species, None, episode, ticks, fraction)?;
        total += a.ticks;
        if bench {
            continue;
        }
        let b = rollout(species, Some(&policy), episode, ticks, fraction)?;
        total += b.ticks;
        for (j, r) in [&a, &b].into_iter().enumerate() {
            alive[j] += r.alive;
            reward[j] += r.reward;
            complete[j] += if r.alive == ticks { 1 } else { 0 };
            for (kind, count) in &r.violations {
                *faults[j].entry(kind.clone()).or_default() += count;
            }
        }
        println!(
            "{episode}\t{}\t{}\t{}\t{}\t{:016x}\t{:016x}\t{:?}\t{:?}",
            a.alive, b.alive, a.reward, b.reward, a.hash, b.hash, a.violations, b.violations
        );
    }
    if bench {
        println!(
            "species={} ticks={} ticks/s={:.2}",
            species.legacy.name,
            total,
            total as f64 / start.elapsed().as_secs_f64()
        );
    } else {
        println!("mode\tsurvival\tcomplete\tmean_reward\tviolations");
        for j in 0..2 {
            println!(
                "{}\t{:.6}\t{}\t{:.6}\t{:?}",
                ["baseline_3d", "policy_3d"][j],
                alive[j] as f64 / (ticks as f64 * episodes as f64),
                complete[j],
                reward[j] / episodes as f64,
                faults[j]
            );
        }
    }
    Ok(())
}
fn writer(path: &Path) -> Result<BufWriter<fs::File>, String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    Ok(BufWriter::new(
        fs::File::create(path).map_err(|e| e.to_string())?,
    ))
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
    let path = PathBuf::from(args.get("checkpoint", &format!("artifacts/es-r4-{name}.txt")));
    match args.mode.as_str() {
        "train" => train(&args, &species, &revision, &path),
        "eval" => eval(&args, &species, &revision, &path, false),
        "bench" => eval(&args, &species, &revision, &path, true),
        "trace" => {
            let (policy, level) = if args.values.contains_key("checkpoint") {
                let (p, l) = policy_from(&path, &species, &args.get("source-commit", &revision))?;
                (Some(p), l)
            } else {
                (None, 30)
            };
            let fraction: f64 = args.number("fraction", &(f64::from(level) / 100.0).to_string())?;
            let ticks: u64 = args.number("ticks", "1200")?;
            let seed: u64 = args.number("episode-seed", "54321")?;
            let out = PathBuf::from(args.get("out", "artifacts/r4-trace.tsv"));
            let mut w = writer(&out)?;
            let result = trace::live(&species, policy.as_ref(), seed, ticks, fraction, &mut w)?;
            w.flush().map_err(|e| e.to_string())?;
            if result != rollout(&species, policy.as_ref(), seed, ticks, fraction)? {
                return Err("instrumentation changed R4 rollout".into());
            }
            println!(
                "seed={seed} alive={} ticks={} hash={:016x} violations={:?}",
                result.alive, result.ticks, result.hash, result.violations
            );
            Ok(())
        }
        "spatialize" => {
            let input = PathBuf::from(args.values.get("trace").ok_or("--trace is required")?);
            let out = PathBuf::from(args.values.get("out").ok_or("--out is required")?);
            if input == out || out.exists() {
                return Err("spatialize output must be a new file".into());
            }
            let input = BufReader::new(fs::File::open(input).map_err(|e| e.to_string())?);
            let mut w = writer(&out)?;
            let r = trace::spatialize(&species, input, &mut w)?;
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{:016x}",
                r.frames,
                r.alive,
                r.first_spatial_failure
                    .map_or_else(|| "-".into(), |t| t.to_string()),
                r.terminal_class,
                r.planar_proxy_frames,
                r.spatial_proxy_pass_frames,
                r.hash
            );
            Ok(())
        }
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
