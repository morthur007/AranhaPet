//! Continuous SharedLife process. stdout is APF1 only; logs go to stderr.
#![forbid(unsafe_code)]
mod presentation;
mod wire;

use presentation::Presentation;
use spider_bridge::shared_life::{Config, SharedLife};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, BufRead},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

struct Options {
    root: PathBuf,
    state: PathBuf,
    width: u32,
    height: u32,
    scale: f64,
    fps: u32,
    population: [u8; 5],
    frames: Option<u64>,
    control: bool,
    headless: bool,
    unpaced: bool,
}
impl Options {
    fn parse() -> Result<Self, Box<dyn std::error::Error>> {
        let mut o = Self {
            root: env::current_dir()?,
            state: PathBuf::from("out/desktop/world.ron"),
            width: 1920,
            height: 1080,
            scale: 10.0,
            fps: 60,
            population: [1; 5],
            frames: None,
            control: false,
            headless: false,
            unpaced: false,
        };
        let mut args = env::args().skip(1);
        while let Some(k) = args.next() {
            match k.as_str() {
                "--control-stdin" => o.control = true,
                "--headless" => o.headless = true,
                "--unpaced" => o.unpaced = true,
                "--root" => o.root = args.next().ok_or("missing root")?.into(),
                "--state" => o.state = args.next().ok_or("missing state")?.into(),
                "--width" => o.width = args.next().ok_or("missing width")?.parse()?,
                "--height" => o.height = args.next().ok_or("missing height")?.parse()?,
                "--scale" => o.scale = args.next().ok_or("missing scale")?.parse()?,
                "--population" => {
                    o.population = parse_population(&args.next().ok_or("missing population")?)?
                }
                "--fps" => o.fps = args.next().ok_or("missing fps")?.parse()?,
                "--frames" => o.frames = Some(args.next().ok_or("missing frames")?.parse()?),
                _ => return Err(format!("unknown option: {k}").into()),
            }
        }
        if !(320..=16384).contains(&o.width)
            || !(240..=16384).contains(&o.height)
            || !o.scale.is_finite()
            || !(2.0..=16.0).contains(&o.scale)
            || !matches!(o.fps, 30 | 60)
            || o.frames == Some(0)
            || (o.unpaced && o.frames.is_none())
        {
            return Err(
                "invalid desktop options (scale 2–16, fps 30/60, unpaced requires finite frames)"
                    .into(),
            );
        }
        Ok(o)
    }
}

// Counts in taxon order: Phidippus, Trochosa, Maratus male/female, Misumena.
// A population is applied only to a new world, never to a loaded snapshot.
fn parse_population(value: &str) -> Result<[u8; 5], Box<dyn std::error::Error>> {
    let values = value
        .split(',')
        .map(str::parse::<u8>)
        .collect::<Result<Vec<_>, _>>()?;
    let counts: [u8; 5] = values
        .try_into()
        .map_err(|_| "population requires exactly five counts")?;
    let total = counts.into_iter().map(u16::from).sum::<u16>();
    if !(1..=8).contains(&total) {
        return Err("population must contain 1–8 spiders in total".into());
    }
    Ok(counts)
}

// One pending frame at most. A stalled compositor cannot stall ecology or
// accumulate a queue of old animation frames. The pipe writer never owns world state.
#[derive(Default)]
struct Latest {
    pending: Mutex<Option<Vec<u8>>>,
    ready: Condvar,
}
impl Latest {
    fn publish(&self, frame: Vec<u8>) {
        *self.pending.lock().expect("frame slot") = Some(frame);
        self.ready.notify_one();
    }
    fn take(&self) -> Vec<u8> {
        let mut guard = self.pending.lock().expect("frame slot");
        loop {
            if let Some(frame) = guard.take() {
                return frame;
            }
            guard = self.ready.wait(guard).expect("frame slot");
        }
    }
}
fn state_parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}
fn initial_config(o: &Options) -> Config {
    // Reserve a small border for cilia, posture exaggeration and rounding.
    let w = f64::from(o.width - 24);
    let h = f64::from(o.height - 24);
    let scale = o.scale.min(w / 160.0).min(h / 96.0);
    let [phidippus, trochosa, maratus, maratus_females, misumena] = o.population;
    Config {
        phidippus,
        trochosa,
        maratus,
        maratus_females,
        misumena,
        desktop_mm: Some([
            (w / scale).floor().clamp(160.0, 1000.0) as u16,
            (h / scale).floor().clamp(96.0, 1000.0) as u16,
        ]),
        ..Config::default()
    }
}
fn effective_scale(o: &Options, world: &SharedLife) -> f64 {
    let (w, h) = world.dimensions();
    o.scale
        .min(f64::from(o.width - 24) / w)
        .min(f64::from(o.height - 24) / h)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let o = Options::parse()?;
    fs::create_dir_all(state_parent(&o.state))?;
    // OS advisory file lock is released automatically even on a crash.
    let mut lock_name = o.state.as_os_str().to_os_string();
    lock_name.push(".lock");
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(PathBuf::from(lock_name))?;
    lock.try_lock()
        .map_err(|e| format!("checkpoint already in use or cannot be locked: {e}"))?;
    let mut world = if o.state.exists() {
        SharedLife::load(&o.root, &o.state)?
    } else {
        SharedLife::new(&o.root, initial_config(&o))?
    };
    let scale = effective_scale(&o, &world);
    let config = world.config();
    eprintln!(
        "AranhaPet: população inicial [{},{},{},{},{}], {} indivíduos no checkpoint",
        config.phidippus,
        config.trochosa,
        config.maratus,
        config.maratus_females,
        config.misumena,
        world.animals().len()
    );
    eprintln!(
        "AranhaPet: tick {}, habitat {:?} mm, escala {:.3} px/mm, {} FPS",
        world.tick(),
        world.dimensions(),
        scale,
        o.fps
    );
    let mut presentation = if o.headless {
        None
    } else {
        Some(Presentation::new(&o.root, &world, scale)?)
    };
    // Validate all assets before saving a newly created habitat.
    world.save(&o.state)?;
    let stop = Arc::new(AtomicBool::new(false));
    if o.control {
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            for line in io::stdin().lock().lines() {
                if line.is_err() || line.is_ok_and(|s| s.trim() == "stop") {
                    break;
                }
            }
            stop.store(true, Ordering::Release);
        });
    }
    let latest = Arc::new(Latest::default());
    // Finite tests use synchronous output so every frame can be validated.
    let async_output = !o.headless && o.frames.is_none();
    if async_output {
        let latest = Arc::clone(&latest);
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            while !stop.load(Ordering::Acquire) {
                let frame = latest.take();
                if stop.load(Ordering::Acquire) {
                    break;
                }
                if wire::write_frame(&mut io::stdout().lock(), &frame).is_err() {
                    stop.store(true, Ordering::Release);
                    break;
                }
            }
        });
    }
    let period = Duration::from_secs_f64(1.0 / f64::from(o.fps));
    let ticks_per_frame = u64::from(240 / o.fps);
    let mut deadline = Instant::now();
    let mut last_save = Instant::now();
    let mut count = 0_u64;
    let result: Result<(), Box<dyn std::error::Error>> = (|| {
        while !stop.load(Ordering::Acquire) && o.frames.is_none_or(|n| count < n) {
            if let Some(presentation) = &mut presentation {
                let frame = presentation.frame(&world)?;
                if async_output {
                    latest.publish(frame);
                } else {
                    wire::write_frame(&mut io::stdout().lock(), &frame)?;
                }
            }
            world.advance_ticks(ticks_per_frame)?;
            count += 1;
            if last_save.elapsed() >= Duration::from_secs(10) {
                world.save(&o.state)?;
                last_save = Instant::now();
            }
            if !o.unpaced {
                deadline += period;
                let now = Instant::now();
                if deadline > now {
                    thread::sleep(deadline - now);
                } else if now.duration_since(deadline) > period * 2 {
                    deadline = now;
                }
            }
        }
        Ok(())
    })();
    stop.store(true, Ordering::Release);
    if async_output {
        latest.publish(Vec::new());
    } // wake an idle writer
      // The simulation owns the snapshot, not the asynchronous presenter.
    world.save(&o.state)?;
    eprintln!("AranhaPet: salvo tick {}, {} frames", world.tick(), count);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn latest_replaces_old_frame() {
        let slot = Latest::default();
        slot.publish(vec![1]);
        slot.publish(vec![2]);
        assert_eq!(slot.take(), vec![2]);
    }
    #[test]
    fn population_is_bounded_and_maps_to_taxa() {
        assert_eq!(parse_population("0,2,1,3,0").unwrap(), [0, 2, 1, 3, 0]);
        for invalid in [
            "0,0,0,0,0",
            "8,1,0,0,0",
            "1,1",
            "1,1,1,1,1,1",
            "-1,0,0,0,2",
            "255,0,0,0,0",
        ] {
            assert!(parse_population(invalid).is_err());
        }
        let o = Options {
            root: ".".into(),
            state: "test.ron".into(),
            width: 3840,
            height: 1040,
            scale: 10.0,
            fps: 60,
            population: [0, 2, 1, 3, 0],
            frames: None,
            control: false,
            headless: false,
            unpaced: false,
        };
        let c = initial_config(&o);
        assert_eq!(
            [
                c.phidippus,
                c.trochosa,
                c.maratus,
                c.maratus_females,
                c.misumena
            ],
            o.population
        );
        assert_eq!(c.desktop_mm, Some([381, 101]));
    }
    #[test]
    fn default_monitor_preserves_requested_scale() {
        let o = Options {
            root: ".".into(),
            state: "test.ron".into(),
            width: 1920,
            height: 1040,
            scale: 10.0,
            fps: 60,
            population: [1; 5],
            frames: None,
            control: false,
            headless: false,
            unpaced: false,
        };
        assert_eq!(initial_config(&o).desktop_mm, Some([189, 101]));
    }
}
