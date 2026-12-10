//! Behavioral gates on the certified real motor, independent of the old smoke probe.
use spider_brain::{Action, Goal, Kind, Pace, Phase, Point, Stimulus, Temperament};
use spider_bridge::{brain_host::BrainHost, CanonVec2, CanonicalSpecies};
use spider_core::Vec2;
use spider_world::{Rect, Window, WorldConfig};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

const CASES: [(&str, u64); 13] = [
    ("lingering_cursor", 1800),
    ("escape_vibration", 900),
    ("medium_cursor", 600),
    ("quiet_hold", 600),
    ("rest_near", 900),
    ("observe_remote", 900),
    ("moving_fly", 1800),
    ("airborne_fly", 600),
    ("unreachable_fly", 600),
    ("oversized_fly", 600),
    ("prey_and_threat", 1800),
    ("groom", 600),
    ("explore_T", 3600),
];

fn stimulus(kind: Kind, id: u64, x: f64, y: f64, vx: f64, size: f64, landed: bool) -> Stimulus {
    Stimulus {
        id,
        kind,
        pos: Point::new(x, y),
        vel: Point::new(vx, 0.0),
        intensity: 1.0,
        novelty: 1.0,
        age: 0.0,
        size,
        landed,
    }
}
fn fly(x: f64, y: f64, vx: f64, landed: bool, size: f64) -> Stimulus {
    stimulus(Kind::Fly, 1, x, y, vx, size, landed)
}
fn cursor(x: f64, y: f64, vx: f64) -> Stimulus {
    stimulus(Kind::Cursor, 2, x, y, vx, 0.0, false)
}
fn window(id: &str, x0: f64, y0: f64, x1: f64, y1: f64, z: i32) -> Result<Window, String> {
    Ok(Window {
        id: id.into(),
        rect: Rect::new(Vec2::new(x0, y0), Vec2::new(x1, y1))?,
        z,
    })
}
fn host(root: &Path, temperament: &str, case: &str) -> Result<BrainHost, String> {
    let species = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let text = std::fs::read_to_string(root.join(format!("species/temperament/{temperament}.ron")))
        .map_err(|e| e.to_string())?;
    let (windows, start) = if case == "explore_T" {
        (
            vec![
                window("left", 600.0, 600.0, 1200.0, 1000.0, 1)?,
                window("right", 1200.0, 800.0, 1600.0, 1200.0, 2)?,
            ],
            CanonVec2::new(1000.0, 600.0),
        )
    } else {
        (
            vec![
                window("main", 900.0, 700.0, 1500.0, 1100.0, 1)?,
                window("tiny", 1100.0, 1200.0, 1110.0, 1210.0, 2)?,
            ],
            CanonVec2::new(if case == "rest_near" { 1400.0 } else { 1000.0 }, 700.0),
        )
    };
    let mut host = BrainHost::new(
        species,
        WorldConfig {
            screen: Rect::new(Vec2::ZERO, Vec2::new(2400.0, 1800.0))?,
            windows,
            rail_offset: 0.0,
            margin_extra: 10.0,
        },
        start,
        0.0,
        Temperament::load(&text)?,
        17,
    )?;
    let d = &mut host.brain_mut().drives;
    match case {
        "moving_fly" | "airborne_fly" | "unreachable_fly" | "oversized_fly" | "prey_and_threat" => {
            d.hunger = 1.0
        }
        "quiet_hold" | "rest_near" => {
            d.energy = 0.15;
            d.shelter_need = 0.9;
            d.curiosity = 0.05;
            d.boredom = 0.05;
        }
        "groom" => {
            d.hunger = 0.03;
            d.energy = 0.97;
            d.curiosity = 0.04;
            d.boredom = 0.95;
            d.shelter_need = 0.0;
            d.alertness = 0.0;
        }
        "explore_T" => {
            d.hunger = 0.8;
            d.energy = 1.0;
            d.curiosity = 1.0;
            d.boredom = 0.9;
            d.shelter_need = 0.05;
        }
        _ => {}
    }
    Ok(host)
}
fn inputs(case: &str, tick: u64, captured: bool) -> Vec<Stimulus> {
    let approaching = || {
        cursor(
            1160.0 - 800.0 * tick.min(3) as f64 / 60.0,
            700.0,
            if tick < 3 { -800.0 } else { 0.0 },
        )
    };
    match case {
        "lingering_cursor" if tick < 360 => vec![approaching()],
        "escape_vibration" if tick < 90 => {
            vec![stimulus(Kind::Vibration, 3, 900.0, 700.0, 0.0, 0.0, false)]
        }
        "medium_cursor" if tick < 15 => {
            vec![cursor(1240.0 - 80.0 * tick as f64 / 60.0, 700.0, -80.0)]
        }
        "observe_remote" => vec![cursor(1300.0, 900.0, 0.0)],
        "moving_fly" if !captured => vec![fly(
            1350.0 + 4.0 * tick as f64 / 60.0,
            700.0,
            4.0,
            true,
            20.0,
        )],
        "airborne_fly" => vec![fly(1350.0, 700.0, 0.0, false, 20.0)],
        "unreachable_fly" => vec![fly(1300.0, 900.0, 0.0, true, 20.0)],
        "oversized_fly" => vec![fly(1350.0, 700.0, 0.0, true, 180.0)],
        "prey_and_threat" => {
            let mut result = if captured {
                vec![]
            } else {
                vec![fly(1450.0, 700.0, 0.0, true, 20.0)]
            };
            if tick < 4 {
                result.push(cursor(1160.0 - 800.0 * tick as f64 / 60.0, 700.0, -800.0));
            }
            result
        }
        _ => vec![],
    }
}
fn goal_fields(goal: &Goal) -> (&str, &str, f64, &str) {
    let pace = |p: Pace| match p {
        Pace::Creep => "Creep",
        Pace::Walk => "Walk",
        Pace::Run => "Run",
    };
    match goal {
        Goal::GoTo {
            rail, s, pace: p, ..
        } => ("GoTo", rail, *s, pace(*p)),
        Goal::Follow { rail, pace: p, .. } => ("Follow", rail, 0.0, pace(*p)),
        Goal::Face { .. } => ("Face", "", 0.0, ""),
        Goal::GoToPoint { pace: p, .. } => ("GoToPoint", "", 0.0, pace(*p)),
        Goal::Hold => ("Hold", "", 0.0, ""),
    }
}
fn defensive(action: Action) -> bool {
    matches!(action, Action::Flee | Action::Freeze)
}
#[derive(Default)]
struct Outcome {
    first: Option<Action>,
    first_reflex: bool,
    requests: u64,
    acknowledgements: u64,
    bad_defense: u64,
    defensive_ticks: u64,
    flee_ticks: u64,
    rest_hold: u64,
    rest_approach: u64,
    observe_face: u64,
    observe_hold: u64,
    groom_hold: u64,
    hunt_ticks: u64,
    peak: f64,
    flee_peak: f64,
    flee_max_x: f64,
    transfers: u64,
    minimum: f64,
    first_capture: Option<u64>,
}
impl Outcome {
    fn validate(
        &self,
        case: &str,
        temperament: &str,
        host: &BrainHost,
        initial_energy: f64,
    ) -> bool {
        let first = self.first;
        let capture = self.requests == 1 && self.acknowledgements == 1;
        let physical = self.minimum >= 8.0 && host.clamped_events() == 0;
        let behavior = match case {
            "lingering_cursor" => {
                first == Some(Action::Freeze)
                    && self.bad_defense == 0
                    && self.defensive_ticks >= 360
            }
            "escape_vibration" => {
                first == Some(Action::Flee)
                    && self.flee_ticks >= 30
                    && self.flee_peak >= 80.0
                    && self.flee_max_x >= 1060.0
            }
            "medium_cursor" => {
                if temperament == "bold" {
                    !self.first_reflex && first.is_some_and(|a| !defensive(a))
                } else {
                    self.first_reflex && first == Some(Action::Freeze)
                }
            }
            "quiet_hold" => {
                first == Some(Action::Rest)
                    && self.rest_hold >= 590
                    && self.peak <= 1e-8
                    && host.brain().drives.energy > initial_energy
            }
            "rest_near" => {
                first == Some(Action::Rest)
                    && self.rest_approach > 0
                    && self.rest_hold >= 120
                    && host.brain().drives.energy > initial_energy
            }
            "observe_remote" => {
                first == Some(Action::Observe) && self.observe_face > 0 && self.observe_hold > 0
            }
            "moving_fly" => first == Some(Action::Hunt) && capture,
            "airborne_fly" | "unreachable_fly" | "oversized_fly" => {
                self.hunt_ticks == 0 && self.requests == 0 && self.acknowledgements == 0
            }
            "prey_and_threat" => {
                first == Some(Action::Freeze)
                    && self.bad_defense == 0
                    && capture
                    && self.first_capture.is_some_and(|t| t >= 4)
            }
            "groom" => first == Some(Action::Groom) && self.groom_hold >= 120,
            "explore_T" => {
                first == Some(Action::Explore)
                    && host.brain().visits.contains_key("window:left")
                    && host.brain().visits.contains_key("window:right")
                    && self.transfers >= 1
            }
            _ => false,
        };
        physical && behavior
    }
}
fn run(root: &Path, out: &Path, temperament: &str, case: &str, ticks: u64) -> Result<(), String> {
    let mut host = host(root, temperament, case)?;
    let initial_energy = host.brain().drives.energy;
    let mut trace = BufWriter::new(
        File::create(out.join(format!("{temperament}-{case}.csv"))).map_err(|e| e.to_string())?,
    );
    writeln!(trace,"tick,action,phase,goal,rail,goal_s,pace,body_x,body_y,heading,speed,stopped,arrived,blocked,transferred,hunger,energy,fear,curiosity,boredom,alertness,shelter_need,clearance,capture,ack,reflex,threat_input,prey_input,prey_landed,prey_x,prey_y,visit_left,visit_right,score1,score2,score3").map_err(|e|e.to_string())?;
    let mut result = Outcome {
        minimum: f64::INFINITY,
        ..Outcome::default()
    };
    let mut captured = false;
    let mut acknowledgement = None;
    for tick in 0..ticks {
        let stimuli = inputs(case, tick, captured);
        let prey = stimuli.iter().find(|s| s.kind.prey());
        let threatened = stimuli
            .iter()
            .any(|s| matches!(s.kind, Kind::Cursor | Kind::Vibration))
            && matches!(
                case,
                "lingering_cursor" | "escape_vibration" | "medium_cursor" | "prey_and_threat"
            );
        let pose = host.pose();
        let hunger_before = host.brain().drives.hunger;
        let ack = acknowledgement.take();
        let output = host
            .tick_canonical(&stimuli, &[], 12, case == "quiet_hold", tick == 0, ack)
            .map_err(|e| format!("tick {tick}: {e}"))?;
        let d = &output.decision;
        if tick == 0 {
            result.first = Some(d.action);
            result.first_reflex = d.reflex;
        }
        if threatened
            && matches!(case, "lingering_cursor" | "prey_and_threat")
            && !defensive(d.action)
        {
            result.bad_defense += 1;
        }
        if defensive(d.action) {
            result.defensive_ticks += 1;
        }
        if d.action == Action::Flee {
            result.flee_ticks += 1;
        }
        if d.action == Action::Rest && d.phase == Phase::Hold && output.feedback.stopped {
            result.rest_hold += 1;
        }
        if d.action == Action::Rest && d.phase == Phase::Approach {
            result.rest_approach += 1;
        }
        if d.action == Action::Observe && d.phase == Phase::Face {
            result.observe_face += 1;
        }
        if d.action == Action::Observe && d.phase == Phase::Hold && output.feedback.stopped {
            result.observe_hold += 1;
        }
        if d.action == Action::Groom && d.phase == Phase::Hold && output.feedback.stopped {
            result.groom_hold += 1;
        }
        if d.action == Action::Hunt {
            result.hunt_ticks += 1;
        }
        if output.runtime.support_transferred {
            result.transfers += 1;
        }
        result.minimum = result.minimum.min(output.min_clearance);
        if let Some(id) = d.capture {
            result.requests += 1;
            let valid = prey.is_some_and(|s| {
                s.id == id
                    && s.edible()
                    && s.size / spider_bridge::canonical_reach()
                        < host.brain().temperament().max_prey_ratio
                    && pose.mouth.distance(s.pos)
                        <= host.brain().temperament().capture_radius
                            * spider_bridge::canonical_reach()
            });
            if captured || !valid {
                return Err(format!("invalid or duplicate capture {id} at {tick}"));
            }
            captured = true;
            acknowledgement = Some(id);
            result.first_capture.get_or_insert(tick);
        }
        let b = host.body();
        let drives = &host.brain().drives;
        if ack.is_some() {
            if drives.hunger >= hunger_before {
                return Err(format!("capture was not acknowledged at {tick}"));
            }
            result.acknowledgements += 1;
        } else if drives.hunger < hunger_before {
            return Err(format!(
                "hunger fell without capture acknowledgement at {tick}"
            ));
        }
        result.peak = result.peak.max(b.vel.abs());
        if d.action == Action::Flee {
            result.flee_peak = result.flee_peak.max(b.vel.abs());
            result.flee_max_x = result.flee_max_x.max(b.pos.x);
        }
        let (goal, rail, s, pace) = goal_fields(&d.goal);
        if rail == "window:tiny" {
            return Err(format!("tiny rail selected at {tick}"));
        }
        let top = |i: usize| {
            d.scores.get(i).map_or(String::new(), |score| {
                format!("{:?}:{:.6}", score.action, score.value)
            })
        };
        writeln!(trace,"{tick},{:?},{:?},{goal},{rail},{s:.9},{pace},{:.9},{:.9},{:.9},{:.9},{},{},{},{},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{},{},{},{},{},{},{:.9},{:.9},{},{},{},{},{}",
            d.action,d.phase,b.pos.x,b.pos.y,b.heading,b.vel,output.feedback.stopped,output.feedback.arrived,output.feedback.blocked,output.runtime.support_transferred,drives.hunger,drives.energy,drives.fear,drives.curiosity,drives.boredom,drives.alertness,drives.shelter_need,output.min_clearance,d.capture.is_some(),ack.is_some(),d.reflex,threatened,prey.is_some(),prey.is_some_and(|s|s.landed),prey.map_or(0.0,|s|s.pos.x),prey.map_or(0.0,|s|s.pos.y),host.brain().visits.get("window:left").copied().unwrap_or(0),host.brain().visits.get("window:right").copied().unwrap_or(0),top(0),top(1),top(2)).map_err(|e|e.to_string())?;
    }
    trace.flush().map_err(|e| e.to_string())?;
    let passed = result.validate(case, temperament, &host, initial_energy);
    println!("{} {temperament} {case} first={:?} reflex={} bad_defense={} flee_ticks={} rest_hold={} observe_hold={} groom_hold={} captures={}/{} peak={:.3} min_clearance={:.9} visits={:?} transfers={} clamp={}",if passed{"PASS"}else{"FAIL"},result.first,result.first_reflex,result.bad_defense,result.flee_ticks,result.rest_hold,result.observe_hold,result.groom_hold,result.requests,result.acknowledgements,result.peak,result.minimum,host.brain().visits,result.transfers,host.clamped_events());
    if !passed {
        return Err(format!("behavior contract failed: {temperament}/{case}"));
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = std::env::args()
        .nth(1)
        .ok_or("usage: brain_behavior_probe OUTPUT")?;
    let out = Path::new(&output);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut failures = 0;
    for temperament in ["generic", "bold", "shy"] {
        for (case, ticks) in CASES {
            if let Err(e) = run(&root, out, temperament, case, ticks) {
                eprintln!("ERROR {temperament}/{case}: {e}");
                failures += 1;
            }
        }
    }
    println!("behavior_cases={} failures={failures}", CASES.len() * 3);
    if failures != 0 {
        return Err(format!("{failures} behavioral cases failed"));
    }
    Ok(())
}
