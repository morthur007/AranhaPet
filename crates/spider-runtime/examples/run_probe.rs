//! Experimental moving envelope. Measurements here do not enable Pace::Run.
mod common;
use spider_core::{Body, BodyLimits, FrameReport, Simulation, Vec2};
use spider_world::invariants::{
    body_displacement_is_valid, foot_is_within_r_max, foot_step_is_valid, stance_anchor_is_valid,
};
use spider_world::motor::{MotorController, MotorIntent};
use spider_world::{calculate_r_max, load_species, LoadedSpecies};
use std::io::{self, Write};
use std::path::Path;

const DT: f64 = 1.0 / 60.0;
const SPEEDS: [f64; 9] = [45.0, 60.0, 80.0, 100.0, 130.0, 160.0, 200.0, 250.0, 300.0];
const ACCELS: [f64; 3] = [180.0, 360.0, 720.0];
const OMEGAS: [f64; 11] = [
    -0.30, -0.20, -0.12, -0.08, -0.04, 0.0, 0.04, 0.08, 0.12, 0.20, 0.30,
];
const SAMPLE_TICKS: usize = 600;

#[derive(Clone, Copy, Debug)]
enum Entry {
    Rest,
    AfterBrake,
    Moving,
}

#[derive(Default)]
struct Evidence {
    min_clearance: Option<f64>,
    min_tick: u64,
    ticks: u64,
    swings: usize,
    floor: usize,
    emergency: usize,
    stance_samples: usize,
    samples: usize,
    min_stance: usize,
    radius_ratio: f64,
    foot_speed_ratio: f64,
    peak_speed: f64,
    accel_time: Option<f64>,
    brake_distance: Option<f64>,
    first_failure: Option<String>,
}

impl Evidence {
    fn observe(
        &mut self,
        sim: &Simulation,
        prev: &FrameReport,
        frame: &FrameReport,
        r_max: f64,
        speed: f64,
    ) {
        self.ticks = frame.tick;
        let stance = frame.legs.iter().filter(|leg| leg.stance).count();
        let clearance = common::minimum_clearance(sim, frame);
        if self.min_clearance.is_none_or(|old| clearance < old) {
            self.min_clearance = Some(clearance);
            self.min_tick = frame.tick;
        }
        if self.samples == 0 || stance < self.min_stance {
            self.min_stance = stance;
        }
        self.stance_samples += stance;
        self.samples += frame.legs.len();
        for ((old, new), leg) in prev.legs.iter().zip(&frame.legs).zip(&sim.legs) {
            self.radius_ratio = self
                .radius_ratio
                .max(new.foot_world.dist(frame.body.pos) / r_max);
            self.foot_speed_ratio = self
                .foot_speed_ratio
                .max(new.foot_world.dist(old.foot_world) / DT / sim.gait.max_foot_speed);
            if let spider_core::LegMode::Swing {
                start,
                duration,
                elapsed: 0.0,
                ..
            } = leg.mode
            {
                self.swings += 1;
                self.floor += usize::from(duration <= sim.gait.swing_dur_min + 1e-12);
                let reach = start.dist(new.hip_world);
                let inner = (leg.config.l1 - leg.config.l2).abs() + 1e-9;
                self.emergency += usize::from(
                    reach >= leg.max_reach() - sim.gait.emergency_margin
                        || reach <= inner + sim.gait.emergency_margin,
                );
            }
        }
        self.peak_speed = self.peak_speed.max(frame.body.vel.abs());
        if self.first_failure.is_some() {
            return;
        }
        let error = if !frame.violations.is_empty() {
            Some(format!("{:?}", frame.violations))
        } else if clearance < 8.0 {
            Some(format!("folga {clearance:.9} < 8 u"))
        } else if stance < 4 {
            Some(format!("{stance} pés em stance"))
        } else if !body_displacement_is_valid(prev.body.pos, frame.body.pos, Vec2::ZERO, speed, DT)
        {
            Some("deslocamento do corpo".into())
        } else {
            prev.legs
                .iter()
                .zip(&frame.legs)
                .find_map(|(before, after)| {
                    let valid = foot_is_within_r_max(frame.body.pos, after.foot_world, r_max)
                        && stance_anchor_is_valid(
                            before.foot_world,
                            before.stance,
                            after.foot_world,
                            after.stance,
                            Vec2::ZERO,
                        )
                        && foot_step_is_valid(
                            before.foot_world,
                            after.foot_world,
                            Vec2::ZERO,
                            sim.gait.max_foot_speed,
                            DT,
                        );
                    (!valid).then(|| format!("alcance ou deslocamento do pé {}", after.name))
                })
        };
        self.first_failure = error.map(|error| format!("tick {}: {error}", frame.tick));
    }
}

fn measure(
    species: &LoadedSpecies,
    speed: f64,
    accel: f64,
    omega: f64,
    entry: Entry,
    evidence: &mut Evidence,
) -> Result<(), String> {
    let r_max = calculate_r_max(&species.gait.legs);
    let mut sim = Simulation::new(
        Body::new(Vec2::new(1400.0, 700.0), std::f64::consts::FRAC_PI_2),
        BodyLimits {
            max_accel: accel,
            max_decel: None,
            max_omega: species.nav.max_omega,
        },
        species.gait.clone(),
        DT,
    )?;
    let mut motor = MotorController::new(species.nav.motor.clone().ok_or("motor ausente")?, &sim)?;
    let mut previous = sim.initial_frame()?;
    let mut step = |intent, evidence: &mut Evidence| -> Result<(f64, f64), String> {
        let frame = motor.step(&mut sim, intent)?;
        evidence.observe(&sim, &previous, &frame, r_max, speed);
        let motion = (frame.body.vel.abs(), frame.body.pos.dist(previous.body.pos));
        previous = frame;
        Ok(motion)
    };
    // Prefix and measured segment share the controller and gait state.
    if !matches!(entry, Entry::Rest) {
        for _ in 0..127 {
            step(
                MotorIntent::Walk {
                    v: 45.0,
                    omega: 0.0,
                },
                evidence,
            )?;
        }
    }
    if matches!(entry, Entry::AfterBrake) {
        // Reach zero before requesting the new motion, with no extra settling interval.
        let brake_ticks = (45.0 / (accel * DT)).ceil() as usize;
        for _ in 0..brake_ticks {
            step(MotorIntent::Stop, evidence)?;
        }
    }
    for tick in 1..=SAMPLE_TICKS {
        let (actual_speed, _) = step(MotorIntent::Walk { v: speed, omega }, evidence)?;
        if evidence.accel_time.is_none() && actual_speed >= speed - 1e-8 {
            evidence.accel_time = Some(tick as f64 * DT);
        }
    }
    // Measure stopping along the actual integrated path.
    let mut brake_distance = 0.0;
    for _ in 0..SAMPLE_TICKS {
        let (stopping_speed, displacement) = step(MotorIntent::Stop, evidence)?;
        brake_distance += displacement;
        if stopping_speed <= 1e-8 {
            evidence.brake_distance = Some(brake_distance);
            break;
        }
    }
    if evidence.accel_time.is_none() || evidence.brake_distance.is_none() {
        return Err("velocidade alvo ou parada não observada".into());
    }
    Ok(())
}

fn quality(species: &LoadedSpecies) -> Result<bool, String> {
    println!("speed,emergency_steps,seconds,steps_per_second,peak_foot_ratio,margin_ok");
    let sample = |tenths: i32| -> Result<f64, String> {
        let speed = f64::from(tenths) / 10.0;
        let mut e = Evidence::default();
        measure(species, speed, 180.0, 0.0, Entry::Rest, &mut e)?;
        let seconds = e.ticks as f64 * DT;
        let rate = e.emergency as f64 / seconds;
        println!(
            "{speed},{},{seconds},{rate},{},{}",
            e.emergency,
            e.foot_speed_ratio,
            e.first_failure.is_none()
        );
        Ok(rate)
    };
    let (mut lo, mut hi) = (2000, 2259);
    let threshold = (sample(lo)? + sample(hi)?) / 2.0;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if sample(mid)? >= threshold {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    eprintln!(
        "threshold={threshold} lower={} upper={}",
        lo as f64 / 10.0,
        hi as f64 / 10.0
    );
    Ok(spider_runtime::RUN_CANDIDATE <= lo as f64 / 10.0)
}

fn run() -> Result<bool, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let species = load_species(&root.join("species/generic.ron"))?;
    if std::env::args().nth(1).as_deref() == Some("--quality") {
        return quality(&species);
    }
    let mut csv = io::BufWriter::new(io::stdout().lock());
    writeln!(csv, "speed_u_s,accel_u_s2,omega_rad_s,entry,status,min_clearance_u,peak_speed_u_s,accel_time_s,brake_distance_u,min_clearance_tick,physical_ok,margin_ok,swing_at_floor_fraction,emergency_steps,duty_factor,min_stance,max_foot_radius_ratio,max_foot_speed_ratio,first_failure").map_err(|e| e.to_string())?;
    let mut probe = |speed: f64| -> Result<bool, String> {
        let mut safe = [true; OMEGAS.len()];
        for accel in ACCELS {
            for (index, omega) in OMEGAS.into_iter().enumerate() {
                for entry in [Entry::Rest, Entry::AfterBrake, Entry::Moving] {
                    let mut evidence = Evidence::default();
                    if let Err(error) = measure(&species, speed, accel, omega, entry, &mut evidence)
                    {
                        evidence.first_failure.get_or_insert(error);
                    }
                    let passed = evidence.first_failure.is_none();
                    if accel == 180.0 {
                        safe[index] &= passed;
                    }
                    let value = |number: Option<f64>| {
                        number.map_or_else(String::new, |v| format!("{v:.9}"))
                    };
                    let failure = evidence
                        .first_failure
                        .unwrap_or_default()
                        .replace('"', "\"\"");
                    let status = if passed { "PASS" } else { "FAIL" };
                    writeln!(
                        csv,
                        "{speed},{accel},{omega},{entry:?},{status},{},{:.9},{},{},{},{},{},{},{},{},{},{},{},\"{failure}\"",
                        value(evidence.min_clearance),
                        evidence.peak_speed,
                        value(evidence.accel_time),
                        value(evidence.brake_distance),
                        evidence.min_tick,
                        evidence.min_clearance.is_some_and(|v| v >= 6.0),
                        evidence.min_clearance.is_some_and(|v| v >= 8.0),
                        value((evidence.swings > 0).then(|| evidence.floor as f64 / evidence.swings as f64)),
                        evidence.emergency,
                        value((evidence.samples > 0).then(|| evidence.stance_samples as f64 / evidence.samples as f64)),
                        evidence.min_stance,
                        evidence.radius_ratio,
                        evidence.foot_speed_ratio
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        csv.flush().map_err(|e| e.to_string())?;
        let zero = OMEGAS.len() / 2;
        let limit = |indices: &[usize]| {
            indices
                .iter()
                .take_while(|&&i| safe[i])
                .map(|&i| OMEGAS[i].abs())
                .last()
                .unwrap_or(0.0)
        };
        let negative = limit(&(0..=zero).rev().collect::<Vec<_>>());
        let positive = limit(&(zero..OMEGAS.len()).collect::<Vec<_>>());
        let conservative = negative.min(positive);
        eprintln!("speed={speed} negative={negative} positive={positive} conservative={conservative} straight_ok={}", safe[zero]);
        Ok(conservative >= 0.08)
    };
    let mut clean = 0.0;
    for speed in SPEEDS {
        if probe(speed)? {
            clean = speed;
            continue;
        }
        if clean == 0.0 {
            return Ok(false);
        }
        let mut failed = speed;
        while failed - clean > 1.0 {
            let mid = ((failed + clean) / 2.0).floor();
            if probe(mid)? {
                clean = mid;
            } else {
                failed = mid;
            }
        }
        eprintln!("first_failed_boundary={failed}");
        break;
    }
    let candidate = clean * 0.9;
    eprintln!("last_clean={clean} v_run_max_candidate={candidate}");
    const SPRINT_SAMPLE: f64 = 225.9;
    if (candidate - SPRINT_SAMPLE).abs() > 1e-9 {
        return Err(format!(
            "novo candidato {candidate} exige revisão da tabela de navegação"
        ));
    }
    probe(candidate)
}

fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(2),
        Err(error) => {
            eprintln!("status=ERROR detail={error}");
            std::process::exit(1);
        }
    }
}
