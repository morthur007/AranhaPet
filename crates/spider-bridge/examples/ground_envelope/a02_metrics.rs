//! Optional single-thread measurement of the actual research probe.
//! Inclusive timings: preview includes motor and spatial samples.
use std::{
    io::{self, Write},
    sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    },
    time::Instant,
};

struct Stat {
    calls: AtomicU64,
    nanos: AtomicU64,
}

impl Stat {
    const fn new() -> Self {
        Self {
            calls: AtomicU64::new(0),
            nanos: AtomicU64::new(0),
        }
    }
}

static SAMPLE: Stat = Stat::new();
static PREVIEW: Stat = Stat::new();
static MOTOR: Stat = Stat::new();
static ENABLED: OnceLock<bool> = OnceLock::new();

pub(super) struct Timer {
    start: Option<Instant>,
    stat: &'static Stat,
}

impl Timer {
    fn new(stat: &'static Stat) -> Self {
        let enabled = *ENABLED.get_or_init(|| std::env::var_os("ARANHAPET_H4_A02").is_some());
        Self {
            start: enabled.then(Instant::now),
            stat,
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            self.stat.calls.fetch_add(1, Ordering::Relaxed);
            let nanos = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
            self.stat.nanos.fetch_add(nanos, Ordering::Relaxed);
        }
    }
}

pub(super) fn sample() -> Timer {
    Timer::new(&SAMPLE)
}

pub(super) fn preview() -> Timer {
    Timer::new(&PREVIEW)
}

pub(super) fn motor() -> Timer {
    Timer::new(&MOTOR)
}

pub(super) fn report(mut out: impl Write) -> io::Result<()> {
    writeln!(out, "component\tcalls\tseconds\tcalls_per_s")?;
    for (name, stat) in [
        ("sample_3d", &SAMPLE),
        ("full_preview", &PREVIEW),
        ("motor_tick", &MOTOR),
    ] {
        let calls = stat.calls.load(Ordering::Relaxed);
        let seconds = stat.nanos.load(Ordering::Relaxed) as f64 / 1e9;
        let rate = if seconds > 0.0 {
            calls as f64 / seconds
        } else {
            0.0
        };
        writeln!(out, "{name}\t{calls}\t{seconds:.9}\t{rate:.3}")?;
    }
    Ok(())
}
