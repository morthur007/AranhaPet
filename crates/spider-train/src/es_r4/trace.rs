//! Spatial audit of frozen R3 contacts and R4 live rollouts. No replayed
//! controller, no resampled commands and no inferred planar joint geometry.
use super::{
    contact_deadlines,
    spatial::{self, Contact, Sample},
    Environment, Policy, Species, ACTION, DT,
};
use spider_core::{vec3::Vec3, Body, Vec2};
use std::io::{BufRead, Write};

fn io(e: std::io::Error) -> String {
    e.to_string()
}
fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

pub(super) fn write_sample(
    out: &mut impl Write,
    tick: u64,
    sample: &Sample,
    species: &Species,
    details: &[String],
    body: Body,
    actual: bool,
) -> Result<(), String> {
    let metrics = if actual {
        [
            sample.minimum_reach(),
            sample.minimum_gap(),
            sample.minimum_body_gap(),
        ]
    } else {
        [f64::NAN; 3]
    };
    writeln!(
        out,
        "F\t{tick}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        u8::from(actual),
        body.pos.x,
        body.pos.y,
        body.heading,
        body.vel,
        body.omega,
        metrics[0],
        metrics[1],
        metrics[2]
    )
    .map_err(io)?;
    if actual {
        for (i, contact) in sample.contacts.iter().enumerate() {
            let name = &species.rig.legs[i].name;
            writeln!(
                out,
                "L\t{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                u8::from(contact.stance),
                contact.target.x,
                contact.target.y,
                contact.target.z,
                sample.reach[i],
                sample.gap[i],
                sample.body_gap[i]
            )
            .map_err(io)?;
            if let Some(g) = sample.geometry[i] {
                write!(out, "J\t{name}").map_err(io)?;
                for p in g.joints {
                    write!(out, "\t{}\t{}\t{}", p.x, p.y, p.z).map_err(io)?;
                }
                writeln!(out).map_err(io)?;
            }
        }
        if let Some((i, k, j, l, gap)) = sample.closest {
            writeln!(
                out,
                "C\t{}\t{k}\t{}\t{l}\t{gap}",
                species.rig.legs[i].name, species.rig.legs[j].name
            )
            .map_err(io)?;
        }
        for fault in &sample.faults {
            writeln!(out, "V\t{fault}").map_err(io)?;
        }
    }
    for detail in details {
        writeln!(out, "E\t{}", clean(detail)).map_err(io)?;
    }
    Ok(())
}

struct Frozen {
    tick: u64,
    actual: bool,
    body: Body,
    contacts: [Option<Contact>; 8],
    command: (f64, f64),
    status: String,
    hash: u64,
    details: Vec<String>,
    planar: Vec<String>,
}
#[derive(Default)]
pub struct FrozenReport {
    pub frames: u64,
    pub first_spatial_failure: Option<u64>,
    pub terminal_class: String,
    pub hash: u64,
    pub alive: u64,
    pub planar_proxy_frames: u64,
    pub spatial_proxy_pass_frames: u64,
}
fn flush_frozen(
    out: &mut impl Write,
    species: &Species,
    f: Frozen,
    previous: &mut Option<Sample>,
    report: &mut FrozenReport,
) -> Result<(), String> {
    if f.tick != report.frames {
        return Err("nonconsecutive frozen trace".into());
    }
    report.frames += 1;
    report.hash = f.hash;
    if !f.actual {
        writeln!(
            out,
            "F\t{}\t0\t{}\t{}\t{}\t{}\t{}\tNaN\tNaN\tNaN",
            f.tick, f.body.pos.x, f.body.pos.y, f.body.heading, f.body.vel, f.body.omega
        )
        .map_err(io)?;
        for d in f.details {
            writeln!(out, "E\t{}", clean(&d)).map_err(io)?;
        }
        report.terminal_class = "no_actual_frame".into();
        return Ok(());
    }
    let mut contacts = [Contact {
        target: Vec3::ZERO,
        stance: true,
    }; 8];
    for (dst, src) in contacts.iter_mut().zip(f.contacts) {
        *dst = src.ok_or("incomplete frozen leg frame")?;
    }
    let s = spatial::reconstruct(species, f.body, contacts, previous.as_ref());
    if !s.faults.is_empty() && report.first_spatial_failure.is_none() {
        report.first_spatial_failure = Some(f.tick);
    }
    let proxy = f.planar.iter().any(|v| spatial::planar_proxy(v));
    let nonproxy = f.planar.iter().any(|v| !spatial::planar_proxy(v));
    if proxy {
        report.planar_proxy_frames += 1;
        if s.faults.is_empty() {
            report.spatial_proxy_pass_frames += 1;
        }
    }
    let class = if proxy && s.faults.is_empty() && !nonproxy {
        "planar_only_at_tick"
    } else if proxy && s.faults.contains("spatial_ik") {
        "indeterminate_bounded_ik"
    } else if proxy && s.faults.contains("spatial_leg_clearance") {
        "confirmed_spatial_clearance"
    } else if proxy {
        "other_spatial_or_planar_failure"
    } else if !s.faults.is_empty() {
        "spatial_failure"
    } else if f.status == "FAIL" {
        "nonproxy_planar_failure"
    } else {
        "pass"
    };
    report.terminal_class = class.into();
    let mut details = f.details;
    details.extend(s.details.iter().cloned());
    write_sample(out, f.tick, &s, species, &details, f.body, true)?;
    let deadline = contact_deadlines(species, f.body, f.command.0, f.command.1, &s)?;
    write!(out, "D").map_err(io)?;
    for value in deadline {
        write!(out, "\t{value}").map_err(io)?;
    }
    writeln!(out).map_err(io)?;
    writeln!(
        out,
        "P\t{}\t{}\t{}\t{}",
        class, f.status, f.command.0, f.command.1
    )
    .map_err(io)?;
    *previous = Some(s);
    Ok(())
}
fn parse<T: std::str::FromStr>(parts: &[&str], i: usize) -> Result<T, String> {
    parts
        .get(i)
        .ok_or_else(|| "truncated trace".to_owned())?
        .parse()
        .map_err(|_| format!("invalid trace field {i}"))
}

/// Accept exactly the R3 trace schema already emitted by audit::trace.
/// Source contact coordinates and body pose are round-tripped f64 values.
pub fn spatialize(
    species: &Species,
    input: impl BufRead,
    out: &mut impl Write,
) -> Result<FrozenReport, String> {
    let mut previous = None;
    let mut current: Option<Frozen> = None;
    let mut report = FrozenReport::default();
    let mut meta = false;
    let mut finished = false;
    for line in input.lines() {
        let line = line.map_err(io)?;
        let p: Vec<_> = line.split('\t').collect();
        if finished {
            return Err("records after frozen summary".into());
        }
        match p.first().copied() {
            Some("M") => {
                if meta
                    || p.get(1) != Some(&species.legacy.name.as_str())
                    || parse::<f64>(&p, 5)?.to_bits() != species.legacy.bl.to_bits()
                    || parse::<f64>(&p, 6)?.to_bits() != DT.to_bits()
                {
                    return Err("frozen metadata mismatch".into());
                }
                meta = true;
                writeln!(
                    out,
                    "M\t{}\t{}\t{}\t{}\t{}\t{}",
                    p[1], p[2], p[3], p[4], p[5], p[6]
                )
                .map_err(io)?;
            }
            Some("F") => {
                if !meta {
                    return Err("missing metadata".into());
                }
                if let Some(f) = current.take() {
                    flush_frozen(out, species, f, &mut previous, &mut report)?;
                }
                current = Some(Frozen {
                    tick: parse(&p, 1)?,
                    status: p.get(2).ok_or("missing status")?.to_string(),
                    actual: parse::<u8>(&p, 13)? == 1,
                    body: Body {
                        pos: Vec2::new(parse(&p, 3)?, parse(&p, 4)?),
                        heading: parse(&p, 5)?,
                        vel: parse(&p, 6)?,
                        omega: parse(&p, 7)?,
                    },
                    contacts: [None; 8],
                    command: (parse(&p, 8)?, parse(&p, 9)?),
                    hash: parse(&p, 12)?,
                    details: Vec::new(),
                    planar: Vec::new(),
                });
            }
            Some("L") => {
                let f = current.as_mut().ok_or("leg without frame")?;
                let name = p.get(1).ok_or("missing leg name")?;
                let i = species
                    .rig
                    .legs
                    .iter()
                    .position(|l| l.name == *name)
                    .ok_or("unknown frozen leg")?;
                if f.contacts[i].is_some() {
                    return Err("duplicate frozen leg".into());
                }
                f.contacts[i] = Some(Contact {
                    target: Vec3::new(parse(&p, 10)?, parse(&p, 11)?, parse(&p, 12)?),
                    stance: parse::<u8>(&p, 3)? == 1,
                });
            }
            Some("V") => {
                let f = current.as_mut().ok_or("violation without frame")?;
                f.planar
                    .push(p.get(1).ok_or("missing violation name")?.to_string());
                f.details.push(p[1..].join(" "));
            }
            Some("E" | "X") => {
                current
                    .as_mut()
                    .ok_or("error without frame")?
                    .details
                    .push(p[1..].join(" "));
            }
            Some("S") => {
                flush_frozen(
                    out,
                    species,
                    current.take().ok_or("missing final frame")?,
                    &mut previous,
                    &mut report,
                )?;
                report.alive = parse(&p, 1)?;
                let ticks: u64 = parse(&p, 2)?;
                let hash = u64::from_str_radix(p.get(4).ok_or("missing frozen hash")?, 16)
                    .map_err(|e| e.to_string())?;
                if ticks + 1 != report.frames || hash != report.hash || report.alive > ticks {
                    return Err("frozen summary mismatch".into());
                }
                writeln!(
                    out,
                    "S\t{}\t{}\t{:016x}\t{}\t{}",
                    report.alive,
                    ticks,
                    hash,
                    report.terminal_class,
                    report
                        .first_spatial_failure
                        .map_or_else(|| "-".into(), |v| v.to_string())
                )
                .map_err(io)?;
                finished = true;
            }
            Some("A" | "R" | "T" | "H" | "G") => {}
            _ => return Err("unknown frozen record".into()),
        }
    }
    if !finished {
        return Err("missing frozen summary".into());
    }
    out.flush().map_err(io)?;
    Ok(report)
}

pub fn live(
    species: &Species,
    policy: Option<&Policy>,
    seed: u64,
    ticks: u64,
    fraction: f64,
    out: &mut impl Write,
) -> Result<super::Outcome, String> {
    let mut env = Environment::reset(species, seed, fraction, ticks)?;
    writeln!(
        out,
        "M\t{}\t{seed}\t{fraction}\t{ticks}\t{}\t{DT}",
        species.legacy.name, species.legacy.bl
    )
    .map_err(io)?;
    env.trace_row(out)?;
    while !env.done() {
        let obs = env.observation()?;
        let action = policy.map_or([0.0; ACTION], |p| p.action(&obs));
        let command = env.env.command;
        let deadlines = contact_deadlines(
            species,
            env.env.sim.body,
            command.v,
            command.omega,
            &env.sample,
        )?;
        env.step(&action)?;
        env.trace_row(out)?;
        write!(out, "A").map_err(io)?;
        for a in action {
            write!(out, "\t{a}").map_err(io)?;
        }
        writeln!(out).map_err(io)?;
        write!(out, "D").map_err(io)?;
        for d in deadlines {
            write!(out, "\t{d}").map_err(io)?;
        }
        writeln!(out).map_err(io)?;
        writeln!(
            out,
            "P\t{}\t{}\t{}\t{}",
            if env.env.violations.is_empty() {
                "pass"
            } else {
                "failure"
            },
            if env.env.violations.is_empty() {
                "ok"
            } else {
                "FAIL"
            },
            command.v,
            command.omega
        )
        .map_err(io)?;
    }
    let r = env.outcome();
    writeln!(
        out,
        "S\t{}\t{}\t{:016x}\t{:?}\t{}",
        r.alive,
        r.ticks,
        r.hash,
        r.violations,
        env.planar_proxy_count()
    )
    .map_err(io)?;
    out.flush().map_err(io)?;
    Ok(r)
}
