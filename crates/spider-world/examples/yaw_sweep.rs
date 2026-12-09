//! Executa o núcleo da marcha diretamente, sem aplicar os limites do navegador.
use spider_core::{body::BodyLimits, Body, Simulation, Vec2};
use spider_render::walk::WalkRun;
use spider_world::{load_species, LoadedSpecies};
use std::{
    f64::consts::PI,
    io::{self, Write},
    path::Path,
};

const DT: f64 = 1.0 / 60.0;
const RATES: [f64; 6] = [0.04, 0.06, 0.08, 0.12, 0.2, 0.3];

#[derive(Clone, Copy, PartialEq)]
enum Protocol {
    Rest,
    Brake,
    Moving,
}
impl Protocol {
    fn name(self) -> &'static str {
        match self {
            Self::Rest => "rest",
            Self::Brake => "post_brake",
            Self::Moving => "moving",
        }
    }
}

fn measure(
    species: &LoadedSpecies,
    name: &str,
    v: f64,
    omega: f64,
    protocol: Protocol,
) -> Result<String, String> {
    let mut sim = Simulation::new(
        Body::new(Vec2::ZERO, 0.0),
        BodyLimits {
            max_accel: species.nav.max_accel,
            max_omega: species.nav.max_omega,
        },
        species.gait.clone(),
        DT,
    )?;
    let mut frames = vec![sim.initial_frame()?];
    if protocol != Protocol::Rest {
        for _ in 0..120 {
            frames.push(sim.step(v, 0.0)?);
        }
    }
    if protocol == Protocol::Brake {
        while sim.body.vel != 0.0 {
            frames.push(sim.step(0.0, 0.0)?);
        }
    }
    let onset = sim.tick;
    let moving_v = if protocol == Protocol::Brake { 0.0 } else { v };
    let mut angle = 0.0;
    let mut t90 = None;
    let mut t180 = None;
    while sim.tick - onset < 1200 || (moving_v == 0.0 && t180.is_none()) {
        let frame = sim.step(moving_v, omega)?;
        angle += frame.body.omega.abs() * DT;
        if moving_v == 0.0 {
            let elapsed = (sim.tick - onset) as f64 * DT;
            if angle >= PI / 2.0 && t90.is_none() {
                t90 = Some(elapsed);
            }
            if angle >= PI && t180.is_none() {
                t180 = Some(elapsed);
            }
        }
        frames.push(frame);
    }
    let run = WalkRun {
        name: name.into(),
        frames,
        trajectory_hash: sim.trajectory_hash(),
        dt: DT,
        neighbor_pairs: sim.neighbor_pairs.clone(),
    };
    let min = run
        .minimum_neighbor_clearance()
        .ok_or("sem pares vizinhos")?;
    let first = run
        .frames
        .iter()
        .find_map(|f| f.active_group.as_deref())
        .unwrap_or("none");
    let violations: usize = run.frames.iter().map(|f| f.violations.len()).sum();
    let time = |x: Option<f64>| x.map(|t| format!("{t:.6}")).unwrap_or_default();
    Ok(format!(
        "{name},{first},{v},{moving_v},{omega},{},{onset},{},{:.9},{},{}:{},{violations},{},{}",
        protocol.name(),
        sim.tick,
        min.distance_px,
        min.tick,
        min.first_leg,
        min.second_leg,
        time(t90),
        time(t180)
    ))
}
fn main() -> Result<(), String> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(out,"species,initial_group,v,yaw_phase_v,omega,protocol,onset_tick,end_tick,min_clearance_px,min_tick,pair,violations,t90_s,t180_s").map_err(|e|e.to_string())?;
    for name in [
        "generic",
        "generic_swapped",
        "generic_wide10",
        "generic_wide20",
    ] {
        let species = load_species(&Path::new("species").join(format!("{name}.ron")))?;
        for protocol in [Protocol::Rest, Protocol::Brake, Protocol::Moving] {
            for v in [0.0, 15.0, 25.0, 35.0, 45.0] {
                for rate in [0.01, 0.02, 0.03].into_iter().chain(RATES) {
                    if rate < RATES[0]
                        && (name.starts_with("generic_wide")
                            || (v != 0.0 && protocol != Protocol::Brake))
                    {
                        continue;
                    }
                    for sign in [-1.0, 1.0] {
                        let row = measure(&species, name, v, rate * sign, protocol)?;
                        writeln!(out, "{row}").map_err(|e| e.to_string())?;
                    }
                }
            }
        }
    }
    out.flush().map_err(|e| e.to_string())
}
