//! Opt-in trace from the very same Env transition used by training.
use super::{derive, Env, Outcome, Policy, Species, ACTION};
use spider_core::{geometry::segment_distance, FrameReport, LegMode};
use std::io::Write;

fn field(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ")
}

/// Exact episode seeds used by R1 and R2 eval (no resampling after a failure).
pub fn eval_seed(seed: u64, index: usize) -> u64 {
    derive(seed, 0x4556414c, index as u64)
}

fn record(
    out: &mut impl Write,
    env: &Env<'_>,
    command: (f64, f64),
    frame: Option<&FrameReport>,
    error: Option<&str>,
    reward: f64,
) -> std::io::Result<()> {
    let body = env.sim.body;
    let status = if env.violations.is_empty() {
        "ok"
    } else {
        "FAIL"
    };
    writeln!(
        out,
        "F\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        env.ticks,
        status,
        body.pos.x,
        body.pos.y,
        body.heading,
        body.vel,
        body.omega,
        command.0,
        command.1,
        env.min_margin(),
        reward,
        env.hash(),
        u8::from(frame.is_some())
    )?;
    if let Some(error) = error {
        writeln!(out, "E\t{}", field(error))?;
    }
    let Some(frame) = frame else {
        return Ok(());
    };
    for (i, leg) in env.sim.legs.iter().enumerate() {
        let Some(pose) = frame.legs.iter().find(|p| p.name == leg.config.name) else {
            continue;
        };
        let (end, duration, height, progress) = match leg.mode {
            LegMode::Stance { foot_world } => (foot_world, 0.0, 0.0, 0.0),
            LegMode::Swing {
                end,
                duration,
                h_max,
                elapsed,
                ..
            } => (end, duration, h_max, (elapsed / duration).clamp(0.0, 1.0)),
        };
        writeln!(
            out,
            "L\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            field(&pose.name),
            field(&pose.group),
            u8::from(pose.stance),
            pose.hip_world.x,
            pose.hip_world.y,
            pose.joint_world.x,
            pose.joint_world.y,
            pose.ik_foot_world.x,
            pose.ik_foot_world.y,
            pose.foot_world.x,
            pose.foot_world.y,
            pose.swing_height,
            env.margin(i),
            end.x,
            end.y,
            duration,
            height,
            progress,
            leg.transition_count
        )?;
    }
    for p in &frame.support_hull {
        writeln!(out, "H\t{}\t{}", p.x, p.y)?;
    }
    for (a, b) in &env.sim.neighbor_pairs {
        let Some(first) = frame.legs.iter().find(|p| &p.name == a) else {
            continue;
        };
        let Some(second) = frame.legs.iter().find(|p| &p.name == b) else {
            continue;
        };
        let aa = [
            (first.hip_world, first.joint_world),
            (first.joint_world, first.ik_foot_world),
        ];
        let bb = [
            (second.hip_world, second.joint_world),
            (second.joint_world, second.ik_foot_world),
        ];
        for (i, (a0, a1)) in aa.into_iter().enumerate() {
            for (j, (b0, b1)) in bb.into_iter().enumerate() {
                writeln!(
                    out,
                    "G\t{}\t{}\t{}\t{}\t{}",
                    field(a),
                    field(b),
                    i,
                    j,
                    segment_distance(a0, a1, b0, b1)
                )?;
            }
        }
    }
    for v in &frame.violations {
        writeln!(out, "V\t{}\t{}", v.name, field(&v.detail))?;
    }
    Ok(())
}

pub fn trace(
    species: &Species,
    policy: Option<&Policy>,
    seed: u64,
    ticks: u64,
    fraction: f64,
    out: &mut impl Write,
) -> Result<Outcome, String> {
    fn io(e: std::io::Error) -> String {
        e.to_string()
    }
    let mut env = Env::reset(species, seed, fraction, ticks)?;
    writeln!(
        out,
        "M\t{}\t{}\t{}\t{}\t{}\t{}",
        species.name,
        seed,
        fraction,
        ticks,
        species.bl,
        super::DT
    )
    .map_err(io)?;
    // Clone only for the initial report, never recompute the actual tick report.
    let initial = env.sim.clone().initial_frame()?;
    record(out, &env, (0.0, 0.0), Some(&initial), None, 0.0).map_err(io)?;
    while !env.done() {
        let command = (env.command.v, env.command.omega);
        let action = policy.map(|p| p.action(&env.observation()));
        let group = env.sim.residual_candidate_group().unwrap_or("-");
        writeln!(out, "A\t{}\t{}\t{}", env.ticks + 1, group, action.is_some()).map_err(io)?;
        if let Some(values) = &action {
            let mut names = env.sim.legs.iter().filter(|l| l.config.group == group);
            for i in 0..4 {
                let name = names.next().map_or("-", |l| l.config.name.as_str());
                writeln!(
                    out,
                    "R\t{}\t{}\t{}\t{}\t{}",
                    name,
                    values[4 * i] * 0.05 * species.bl,
                    values[4 * i + 1] * 0.05 * species.bl,
                    values[4 * i + 2] * 0.05,
                    values[4 * i + 3] * 0.025 * species.bl
                )
                .map_err(io)?;
            }
            writeln!(out, "T\t{}", values[ACTION - 1]).map_err(io)?;
        }
        let mut result = None;
        let step = env.advance_observed(action.as_ref(), |r| {
            result = Some(r.cloned().map_err(str::to_owned));
        });
        let frame = result.as_ref().and_then(|r| r.as_ref().ok());
        let error = result
            .as_ref()
            .and_then(|r| r.as_ref().err())
            .map(String::as_str);
        record(out, &env, command, frame, error, step.reward).map_err(io)?;
    }
    let outcome = env.outcome();
    for (name, count) in &outcome.violations {
        writeln!(out, "X\t{}\t{}", field(name), count).map_err(io)?;
    }
    writeln!(
        out,
        "S\t{}\t{}\t{}\t{:016x}",
        outcome.alive, outcome.ticks, outcome.reward, outcome.hash
    )
    .map_err(io)?;
    out.flush().map_err(io)?;
    Ok(outcome)
}
