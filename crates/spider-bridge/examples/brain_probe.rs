//! First real-motor behavioural probes; traces are diagnostic, not a soak.
use spider_brain::{Action, Kind, Point, Stimulus, Temperament};
use spider_bridge::{brain_host::BrainHost, CanonVec2, CanonicalSpecies};
use spider_core::Vec2;
use spider_world::{Rect, Window, WorldConfig};
use std::{fmt::Write, path::Path};

fn stimulus(kind: Kind, x: f64, vx: f64, id: u64) -> Stimulus {
    Stimulus {
        id,
        kind,
        pos: Point::new(x, 700.0),
        vel: Point::new(vx, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size: if kind == Kind::Fly { 20.0 } else { 0.0 },
        landed: kind == Kind::Fly,
    }
}
fn host(root: &Path, temperament: &str) -> Result<BrainHost, String> {
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let text = std::fs::read_to_string(root.join(format!("species/temperament/{temperament}.ron")))
        .map_err(|e| e.to_string())?;
    BrainHost::new(
        species,
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0))?,
            windows: vec![Window {
                id: "main".into(),
                rect: Rect::new(Vec2::new(900.0, 700.0), Vec2::new(1500.0, 1100.0))?,
                z: 1,
            }],
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        CanonVec2::new(1000.0, 700.0),
        0.0,
        Temperament::load(&text)?,
        17,
    )
}
fn run(root: &Path, out: &Path, temperament: &str, case: &str) -> Result<(), String> {
    let mut host = host(root, temperament)?;
    let ticks = if case == "landed_fly" { 1800 } else { 600 };
    if case == "landed_fly" {
        host.brain_mut().drives.hunger = 1.0;
    }
    let mut captured = false;
    let mut acknowledgement = None;
    let mut first = None;
    let mut minimum = f64::INFINITY;
    let mut trace=String::from("tick,action,phase,body_x,body_y,heading,speed,hunger,energy,fear,curiosity,boredom,alertness,shelter_need,clearance,capture,reflex,score1,score2,score3\n");
    for tick in 0..ticks {
        let stimuli = match case {
            "landed_fly" if !captured => vec![stimulus(Kind::Fly, 1450.0, 0.0, 1)],
            "fast_cursor" if tick < 60 => vec![stimulus(Kind::Cursor, 1120.0, -1000.0, 2)],
            "slow_cursor" => vec![stimulus(Kind::Cursor, 1350.0, -1.0, 3)],
            _ => vec![],
        };
        let output = host.tick_canonical(
            &stimuli,
            &[],
            12,
            case == "quiet",
            tick == 0,
            acknowledgement.take(),
        )?;
        let d = &output.decision;
        first.get_or_insert(d.action);
        if let Some(id) = d.capture {
            captured = true;
            acknowledgement = Some(id);
        }
        minimum = minimum.min(output.min_clearance);
        let b = host.body();
        let drives = &host.brain().drives;
        let top = |i: usize| {
            d.scores
                .get(i)
                .map_or(String::new(), |s| format!("{:?}:{:.6}", s.action, s.value))
        };
        writeln!(trace,"{tick},{:?},{:?},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{},{},{},{},{}",d.action,d.phase,b.pos.x,b.pos.y,b.heading,b.vel,drives.hunger,drives.energy,drives.fear,drives.curiosity,drives.boredom,drives.alertness,drives.shelter_need,output.min_clearance,d.capture.is_some(),d.reflex,top(0),top(1),top(2)).map_err(|e|e.to_string())?;
    }
    std::fs::write(out.join(format!("{temperament}-{case}.csv")), trace)
        .map_err(|e| e.to_string())?;
    let expected = match case {
        "landed_fly" => first == Some(Action::Hunt) && captured,
        "fast_cursor" => matches!(first, Some(Action::Freeze | Action::Flee)),
        "slow_cursor" => matches!(first, Some(Action::Observe | Action::Investigate)),
        "quiet" => first == Some(Action::Rest),
        _ => false,
    };
    println!("{} {temperament} {case} first={first:?} capture={captured} min_clearance={minimum:.9} clamp={}",if expected{"PASS"}else{"FAIL"},host.clamped_events());
    if !expected {
        return Err(format!("scripted response failed: {temperament} {case}"));
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = std::env::args().nth(1).ok_or("usage: brain_probe OUTPUT")?;
    let out = Path::new(&output);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut failed = false;
    for temperament in ["generic", "bold", "shy"] {
        for case in ["landed_fly", "fast_cursor", "slow_cursor", "quiet"] {
            if let Err(error) = run(&root, out, temperament, case) {
                eprintln!("ERROR {temperament} {case}: {error}");
                failed = true;
            }
        }
    }
    if failed {
        return Err("brain probe failed".into());
    }
    Ok(())
}
