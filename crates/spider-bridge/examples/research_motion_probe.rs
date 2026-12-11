//! H2.4: offline sampled dynamic screening. Never admits a production motor.
//! Fixed neutral body height and yaw only; suspension calibration is H3 work.
use spider_bridge::{
    capability_units::{MotionMeter, MotionUnits},
    compact::constraints,
    functional_profile::{FunctionalProfile, TargetPace},
    morphology::Morphology,
    research_rig::{ResearchRig, RigModel, REFERENCE_L},
    spatial_audit::{Audit, AuditLimits},
    CanonicalSpecies,
};
use spider_core::{
    biomechanics::{
        capsule_ellipsoid_gap, joint_angles, segment_distance, solve_leg, solve_leg_bounded,
        BodyPose3D, Frame3D, Leg3D, LegRequest,
    },
    geometry::{convex_hull, point_in_convex_polygon, point_segment_distance},
    vec3::Vec3,
    Body, BodyContour, BodyLimits, FrameReport, Simulation, Vec2,
};
use spider_runtime::MarginGuard;
use spider_world::{
    continuous::{ContinuousWorld, ScreenEnvelope},
    motor::{MotorController, MotorIntent, MotorPhase},
    Rect,
};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DT: f64 = 1.0 / 60.0;
const EPS: f64 = 1e-7;
const SPECIES: [&str; 3] = [
    "phidippus_regius",
    "trochosa_ruricola",
    "latrodectus_occidentalis",
];

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    intent: MotorIntent,
    ticks: u64,
}

struct Probe<'a> {
    rig: &'a ResearchRig,
    limits: AuditLimits,
    world: ContinuousWorld,
    template: &'a CanonicalSpecies,
    accel: f64,
    yaw: f64,
}

struct Sample {
    frame: Frame3D,
    errors: Vec<String>,
    support_gap: Option<f64>,
    body_gap: Option<f64>,
    // On a failed bounded IK only, retain an unconstrained candidate for
    // display. Never put it into a valid frame or commit it.
    diagnostic: Vec<Leg3D>,
}

fn minimum(slot: &mut Option<f64>, value: f64) {
    *slot = Some(slot.map_or(value, |old| old.min(value)));
}

fn divide(p: Vec3, r: Vec3) -> Vec3 {
    Vec3::new(p.x / r.x, p.y / r.y, p.z / r.z)
}

impl Probe<'_> {
    fn simulation(&self) -> Result<(Simulation, MotorController)> {
        let mut config = self.template.loaded().gait.clone();
        config.legs = self.rig.legs.iter().map(|l| l.planar.clone()).collect();
        config.body_contour = BodyContour {
            half_length: self.rig.prosoma.radii.x,
            half_width: self.rig.prosoma.radii.y,
        };
        // Use the unchanged generic scheduler parameters at reference L.
        // Only body acceleration and turn cap come from the H2.3 hypotheses.
        let nav = &self.template.loaded().nav;
        let sim = Simulation::new(
            Body::new(Vec2::ZERO, 0.0),
            BodyLimits {
                max_accel: self.accel,
                max_omega: nav.max_omega,
            },
            config,
            DT,
        )?;
        let mut motor_config = nav.motor.clone().ok_or("missing motor config")?;
        motor_config.max_stationary_omega = self.yaw.min(motor_config.max_stationary_omega);
        let motor = MotorController::new(motor_config, &sim)?;
        Ok((sim, motor))
    }

    fn sample(&self, planar: &FrameReport, previous: Option<&Frame3D>) -> Result<Sample> {
        let rig = self.rig;
        let body = BodyPose3D {
            origin: Vec3::from_xy(planar.body.pos, rig.height),
            yaw: planar.body.heading,
            pitch: 0.0,
            roll: 0.0,
            abdomen_pitch: 0.0,
            abdomen_yaw: 0.0,
        };
        let mut out = Sample {
            frame: Frame3D {
                tick: planar.tick,
                body,
                legs: Vec::with_capacity(8),
                issues: Vec::new(),
                min_reach_margin: None,
                min_capsule_clearance: None,
                max_foot_speed: 0.0,
                max_segment_delta_rad: 0.0,
            },
            errors: Vec::new(),
            support_gap: None,
            body_gap: None,
            diagnostic: Vec::with_capacity(8),
        };
        if !planar.violations.is_empty() {
            out.errors.push(format!("planar: {:?}", planar.violations));
        }
        if planar.legs.len() != rig.legs.len() {
            return Err("unexpected leg count".into());
        }
        let limits = constraints(self.limits);
        for leg in &rig.legs {
            let p = planar
                .legs
                .iter()
                .find(|p| p.name == leg.name)
                .ok_or("missing planar leg")?;
            let old = previous.and_then(|f| f.legs.iter().find(|p| p.name == leg.name));
            let hip = body.transform(leg.root);
            let foot = Vec3::from_xy(p.foot_world, if p.stance { 0.0 } else { p.swing_height });
            let outward = Vec3::from_xy(foot.xy() - hip.xy(), 0.0);
            let request = LegRequest {
                hip,
                foot,
                outward,
                anatomy: leg.anatomy,
                previous: old.and_then(|p| p.geometry.as_ref().ok().copied()),
                dt: DT,
            };
            let geometry = solve_leg_bounded(request, limits);
            let display = match geometry {
                Ok(g) => Ok(g),
                Err(e) => {
                    out.errors.push(format!("{} bounded IK: {e:?}", leg.name));
                    let raw = solve_leg(hip, foot, outward, Vec3::UP, leg.anatomy);
                    match &raw {
                        Ok(g) => {
                            let angles = joint_angles(g).map(|a| a.map(f64::to_degrees));
                            let rate = request.previous.map(|prev| {
                                prev.joints
                                    .windows(2)
                                    .zip(g.joints.windows(2))
                                    .filter_map(|(a, b)| {
                                        let u = (a[1] - a[0]).unit()?;
                                        let v = (b[1] - b[0]).unit()?;
                                        Some(u.cross(v).len().atan2(u.dot(v)).to_degrees() / DT)
                                    })
                                    .fold(0.0_f64, f64::max)
                            });
                            let floor = g.joints.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
                            out.errors.push(format!("{} unbounded diagnostic: reach={:.6} min_z={floor:.6} joint_deg={angles:?} rate_deg_s={rate:?}", leg.name, g.reach_margin));
                        }
                        Err(raw_error) => out
                            .errors
                            .push(format!("{} analytic IK: {raw_error:?}", leg.name)),
                    }
                    raw
                }
            };
            if let Some(old) = old {
                let speed = foot.dist(old.target) / DT;
                out.frame.max_foot_speed = out.frame.max_foot_speed.max(speed);
                if old.stance && p.stance && foot.dist(old.target) > 1e-9 {
                    out.errors.push(format!("{} stance anchor moved", leg.name));
                }
                if let (Ok(a), Ok(b)) = (&old.geometry, &geometry) {
                    for (u, v) in a.joints.windows(2).zip(b.joints.windows(2)) {
                        let u = (u[1] - u[0]).unit().ok_or("degenerate old segment")?;
                        let v = (v[1] - v[0]).unit().ok_or("degenerate new segment")?;
                        let delta = u.cross(v).len().atan2(u.dot(v));
                        out.frame.max_segment_delta_rad =
                            out.frame.max_segment_delta_rad.max(delta);
                    }
                }
            }
            let entry = Leg3D {
                name: leg.name.clone(),
                target: foot,
                stance: p.stance,
                anatomy: leg.anatomy,
                geometry,
            };
            let mut shown = entry.clone();
            shown.geometry = display;
            out.frame.legs.push(entry);
            out.diagnostic.push(shown);
        }
        // Body and inter-leg tests use actual measured geometry, not the
        // planar proxies. The intentional first-coxa exception matches H2.1b.
        for (i, leg) in out.frame.legs.iter().enumerate() {
            let Ok(g) = &leg.geometry else {
                continue;
            };
            minimum(&mut out.frame.min_reach_margin, g.reach_margin);
            if g.joints[7].dist(leg.target) > EPS
                || g.joints.iter().any(|p| !p.is_finite() || p.z < -EPS)
            {
                out.errors.push(format!("{} contact/floor", leg.name));
            }
            if joint_angles(g).is_none_or(|a| limits.bounds.violations(a).iter().any(|v| *v)) {
                out.errors.push(format!("{} joint bounds", leg.name));
            }
            for (k, pair) in g.joints.windows(2).enumerate() {
                let a = (pair[0] - body.origin).rotate(0.0, 0.0, -body.yaw);
                let b = (pair[1] - body.origin).rotate(0.0, 0.0, -body.yaw);
                let r = leg.anatomy.radii[k];
                let pr = rig.prosoma.radii;
                let start = divide(a, pr);
                let end = divide(b, pr);
                if k == 0 && (start.len() > 1.0 + EPS || start.dot(end - start) <= 0.0) {
                    out.errors.push(format!("{} invalid coxa", leg.name));
                }
                let pg = capsule_ellipsoid_gap(if k == 0 { b } else { a }, b, r, pr);
                let ag = capsule_ellipsoid_gap(
                    a - rig.abdomen.center,
                    b - rig.abdomen.center,
                    r,
                    rig.abdomen.radii,
                );
                match (pg, ag) {
                    (Some(pg), Some(ag)) => {
                        let gap = pg.min(ag);
                        minimum(&mut out.body_gap, gap);
                        if gap <= EPS {
                            out.errors
                                .push(format!("{}:{k} body gap {gap:.9}", leg.name));
                        }
                    }
                    _ => out
                        .errors
                        .push(format!("{}:{k} indeterminate body gap", leg.name)),
                }
                if !self.world.contains_capsule(pair[0].xy(), pair[1].xy(), r) {
                    out.errors
                        .push(format!("{}:{k} capsule outside world", leg.name));
                }
                for other in &out.frame.legs[i + 1..] {
                    let Ok(og) = &other.geometry else {
                        continue;
                    };
                    for (j, q) in og.joints.windows(2).enumerate() {
                        let gap = segment_distance(pair[0], pair[1], q[0], q[1])
                            - r
                            - other.anatomy.radii[j];
                        minimum(&mut out.frame.min_capsule_clearance, gap);
                        if !gap.is_finite() || gap < self.limits.min_gap {
                            out.errors.push(format!(
                                "{}:{k}/{}:{j} capsule gap {gap:.9}",
                                leg.name, other.name
                            ));
                        }
                    }
                }
            }
        }
        let contacts = out
            .frame
            .legs
            .iter()
            .filter(|p| p.stance)
            .map(|p| p.target.xy())
            .collect::<Vec<_>>();
        let com = body.origin.xy() + rig.com.rotate(body.yaw);
        let hull = convex_hull(&contacts);
        if contacts.len() < 4 || !point_in_convex_polygon(com, &hull, EPS) {
            out.errors
                .push("COM outside support polygon or insufficient contacts".into());
        } else {
            let gap = hull
                .iter()
                .enumerate()
                .map(|(i, p)| point_segment_distance(com, *p, hull[(i + 1) % hull.len()]))
                .fold(f64::INFINITY, f64::min);
            out.support_gap = Some(gap);
            if gap <= EPS || !gap.is_finite() {
                out.errors.push("degenerate support margin".into());
            }
        }
        if !self.world.contains_center(planar.body.pos)
            || !self.world.contains_disk(body.origin.xy(), rig.body_extent)
        {
            out.errors.push("body outside world".into());
        }
        if rig.height - rig.prosoma.radii.z <= EPS
            || rig.height + rig.abdomen.center.z - rig.abdomen.radii.z <= EPS
        {
            out.errors.push("body floor".into());
        }
        if out.frame.max_foot_speed > self.template.loaded().gait.gait.max_foot_speed + EPS {
            out.errors
                .push(format!("spatial foot speed {}", out.frame.max_foot_speed));
        }
        let mut audit = Audit::default();
        let mut log = Vec::new();
        audit.observe(&out.frame, self.limits, DT, &mut log)?;
        if !audit.passed() {
            out.errors.push(String::from_utf8_lossy(&log).into_owned());
        }
        Ok(out)
    }
}

fn clean(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}
fn opt(v: Option<f64>) -> String {
    v.map_or_else(|| "-".into(), |v| v.to_string())
}

// Write a complete block for EVERY sampled frame, including rejected frames.
// A failed motor step without a returned candidate gets an E record instead.
fn record(
    out: &mut impl Write,
    rig: &ResearchRig,
    sample: &Sample,
    p: &FrameReport,
    intent: MotorIntent,
    phase: MotorPhase,
) -> Result<()> {
    let status = if sample.errors.is_empty() {
        "ok"
    } else {
        "rejected"
    };
    writeln!(
        out,
        "F\t{}\t{status}\t{phase:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        p.tick,
        p.body.pos.x,
        p.body.pos.y,
        p.body.heading,
        p.body.vel,
        p.body.omega,
        opt(sample.frame.min_reach_margin),
        opt(sample.frame.min_capsule_clearance),
        opt(sample.body_gap),
        opt(sample.support_gap),
        clean(&format!("{intent:?}")),
        clean(&sample.errors.join(" | "))
    )?;
    for (leg, shown) in rig.legs.iter().zip(&sample.diagnostic) {
        let valid = sample
            .frame
            .legs
            .iter()
            .find(|p| p.name == shown.name)
            .is_some_and(|p| p.geometry.is_ok());
        let root = sample.frame.body.transform(leg.root);
        write!(
            out,
            "L\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            shown.name,
            u8::from(shown.stance),
            u8::from(valid),
            shown.target.x,
            shown.target.y,
            shown.target.z,
            root.x,
            root.y,
            root.z
        )?;
        if let Ok(g) = &shown.geometry {
            for p in g.joints {
                write!(out, "\t{}\t{}\t{}", p.x, p.y, p.z)?;
            }
        }
        writeln!(out)?;
    }
    out.flush()?;
    Ok(())
}

// Record the virtual two-link chains used by the planar reserve, not the
// seven-link anatomical projection. The minimum is computed over exactly
// the neighbor pairs and four segment combinations used by MarginGuard.
fn record_planar(out: &mut impl Write, sim: &Simulation, frame: &FrameReport) -> Result<()> {
    for l in &frame.legs {
        writeln!(
            out,
            "P\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            l.name,
            l.hip_world.x,
            l.hip_world.y,
            l.joint_world.x,
            l.joint_world.y,
            l.ik_foot_world.x,
            l.ik_foot_world.y
        )?;
    }
    let mut minimum: Option<(&str, usize, &str, usize, f64)> = None;
    for (a, b) in &sim.neighbor_pairs {
        let x = frame
            .legs
            .iter()
            .find(|l| &l.name == a)
            .ok_or("missing planar neighbor")?;
        let y = frame
            .legs
            .iter()
            .find(|l| &l.name == b)
            .ok_or("missing planar neighbor")?;
        let px = [x.hip_world, x.joint_world, x.ik_foot_world];
        let py = [y.hip_world, y.joint_world, y.ik_foot_world];
        for (i, p) in px.windows(2).enumerate() {
            for (j, q) in py.windows(2).enumerate() {
                let gap = spider_core::geometry::segment_distance(p[0], p[1], q[0], q[1]);
                if minimum.is_none_or(|entry| gap.total_cmp(&entry.4).is_lt()) {
                    minimum = Some((a.as_str(), i, b.as_str(), j, gap));
                }
            }
        }
    }
    if let Some((a, i, b, j, gap)) = minimum {
        writeln!(out, "G\t{a}\t{i}\t{b}\t{j}\t{gap:.12}")?;
    }
    out.flush()?;
    Ok(())
}

// Replay only the rejected exact request and its Stop tail on fresh clones.
// The reserve remains authoritative: the independently replayed branch uses
// the same motor, validation and 240-tick stop bound. It never commits state,
// and continues past spatial errors solely to locate the original planar gate.
fn record_stop_tail(
    probe: &Probe<'_>,
    out: &mut impl Write,
    mut sim: Simulation,
    mut motor: MotorController,
    first: &FrameReport,
    previous: &Frame3D,
    requested: MotorIntent,
) -> Result<()> {
    writeln!(out, "H\tstop-tail\t{}", first.tick)?;
    let mut planar = first.clone();
    let mut previous = previous.clone();
    let mut intent = requested;
    for i in 0..=240 {
        let mut sample = probe.sample(&planar, Some(&previous))?;
        let failure = MarginGuard::validate_continuous(&sim, &planar, &probe.world).err();
        if let Some(error) = &failure {
            sample.errors.push(format!("planar reserve: {error}"));
        }
        record(out, probe.rig, &sample, &planar, intent, motor.phase())?;
        record_planar(out, &sim, &planar)?;
        if let Some(error) = failure {
            writeln!(out, "Q\t{}", clean(&error))?;
            writeln!(out, "S\tPREDICTED_REJECTION\t{}", clean(&error))?;
            out.flush()?;
            return Ok(());
        }
        if motor.phase() == MotorPhase::Walking && sim.turn_entry().settled {
            writeln!(
                out,
                "S\tNOT_REPRODUCED\tStop tail settled without planar rejection"
            )?;
            out.flush()?;
            return Ok(());
        }
        if i == 240 {
            break;
        }
        previous = sample.frame;
        intent = MotorIntent::Stop;
        planar = match motor.step(&mut sim, intent) {
            Ok(frame) => frame,
            Err(error) => {
                writeln!(out, "E\t{}\tStop\t{}", sim.tick + 1, clean(&error))?;
                writeln!(out, "S\tPREDICTED_REJECTION\t{}", clean(&error))?;
                out.flush()?;
                return Ok(());
            }
        };
    }
    writeln!(
        out,
        "S\tPREDICTED_REJECTION\tmargin preflight Stop tail did not settle"
    )?;
    out.flush()?;
    Ok(())
}

fn run(
    probe: &Probe<'_>,
    scenario: Scenario,
    out: &mut impl Write,
    tail: &mut impl Write,
) -> Result<()> {
    let (mut sim, mut motor) = probe.simulation()?;
    let mut guard = MarginGuard::default();
    let start = sim.initial_frame()?;
    let mut prior = probe.sample(&start, None)?;
    if let Err(e) = MarginGuard::validate_continuous(&sim, &start, &probe.world) {
        prior.errors.push(e);
    }
    record(
        out,
        probe.rig,
        &prior,
        &start,
        MotorIntent::Stop,
        motor.phase(),
    )?;
    record_planar(out, &sim, &start)?;
    if !prior.errors.is_empty() {
        return Err(prior.errors.join(" | ").into());
    }
    let mut meter = MotionMeter::new(probe.rig.body_length_u, DT, &start)?;
    let mut yaw_travel = 0.0;
    // Each scenario is independent, including failures. Only exact requested
    // actions are accepted; a MarginGuard alternative is NOT a passing probe.
    for i in 0..scenario.ticks + 300 {
        let intent = if i < scenario.ticks {
            scenario.intent
        } else {
            MotorIntent::Stop
        };
        let mut candidate = sim.clone();
        let mut candidate_motor = motor.clone();
        let planar = match candidate_motor.step(&mut candidate, intent) {
            Ok(p) => p,
            Err(e) => {
                writeln!(
                    out,
                    "E\t{}\t{}\t{}",
                    sim.tick + 1,
                    clean(&format!("{intent:?}")),
                    clean(&e)
                )?;
                out.flush()?;
                return Err(e.into());
            }
        };
        let mut next = match probe.sample(&planar, Some(&prior.frame)) {
            Ok(sample) => sample,
            Err(e) => {
                writeln!(
                    out,
                    "E\t{}\t{}\t{}",
                    planar.tick,
                    clean(&format!("{intent:?}")),
                    clean(&format!("spatial sample: {e}"))
                )?;
                out.flush()?;
                return Err(e);
            }
        };
        let mut guarded = sim.clone();
        let mut guarded_motor = motor.clone();
        let mut next_guard = guard.clone();
        let guard_error = match next_guard.step_continuous_detailed(
            &mut guarded,
            &mut guarded_motor,
            intent,
            &probe.world,
        ) {
            Ok((checked, applied, evidence)) => {
                if applied != intent
                    || checked != planar
                    || guarded != candidate
                    || guarded_motor != candidate_motor
                {
                    Some(format!(
                        "planar reserve: applied={applied:?} rejected={evidence:?}"
                    ))
                } else {
                    None
                }
            }
            Err(e) => Some(format!("planar reserve: {e}")),
        };
        if let Some(error) = &guard_error {
            next.errors.push(error.clone());
        }
        if planar.tick != sim.tick + 1 {
            next.errors.push("clock mismatch".into());
        }
        if next.errors.is_empty() {
            next.errors
                .extend(meter.observe(&planar).err().map(|e| format!("meter: {e}")));
        }
        record(
            out,
            probe.rig,
            &next,
            &planar,
            intent,
            candidate_motor.phase(),
        )?;
        record_planar(out, &candidate, &planar)?;
        if let Some(error) = guard_error {
            // Preserve the real rejection even if the diagnostic itself fails.
            if let Err(diagnostic) = record_stop_tail(
                probe,
                tail,
                candidate.clone(),
                candidate_motor.clone(),
                &planar,
                &prior.frame,
                intent,
            ) {
                writeln!(
                    tail,
                    "S\tDIAGNOSTIC_ERROR\t{}",
                    clean(&diagnostic.to_string())
                )?;
                tail.flush()?;
                eprintln!(
                    "{} {} Stop-tail diagnostic: {diagnostic}",
                    probe.rig.scientific_name, scenario.name
                );
            }
            eprintln!(
                "{} {} Stop-tail diagnostic requested: {error}",
                probe.rig.scientific_name, scenario.name
            );
        }
        if !next.errors.is_empty() {
            return Err(next.errors.join(" | ").into());
        }
        yaw_travel += planar.body.omega * DT;
        sim = candidate;
        motor = candidate_motor;
        guard = next_guard;
        prior = next;
        if i + 1 >= scenario.ticks
            && sim.body.vel.abs() < 1e-8
            && sim.body.omega.abs() < 1e-8
            && motor.phase() == MotorPhase::Walking
            && sim.turn_entry().settled
        {
            let m = meter.measurement()?;
            let steps: u64 = m.legs.iter().map(|l| l.touchdowns).sum();
            let performed = match scenario.intent {
                MotorIntent::Walk { v, .. } => {
                    m.travel_bl >= v * (scenario.ticks as f64 * DT) / probe.rig.body_length_u * 0.75
                        && steps > 0
                }
                MotorIntent::Turn { omega } => {
                    yaw_travel * omega.signum() >= omega.abs() * scenario.ticks as f64 * DT * 0.75
                        && steps > 0
                }
                MotorIntent::Stop => m.travel_bl <= EPS && yaw_travel.abs() <= EPS && steps == 0,
            };
            println!(
                "{} {}: {m:?} yaw_rad={yaw_travel} hash={:016x}",
                probe.rig.scientific_name,
                scenario.name,
                sim.trajectory_hash()
            );
            if !performed {
                return Err(
                    format!("insufficient intended motion: {m:?}, yaw_rad={yaw_travel}").into(),
                );
            }
            return Ok(());
        }
    }
    Err("settling timeout after 300 recovery ticks".into())
}

fn rig_metadata(out: &Path, rig: &ResearchRig) -> Result<()> {
    let mut f = File::create(out.join("rig.tsv"))?;
    writeln!(
        f,
        "M\t{}\t{}\t{}\t{}\t{}",
        rig.scientific_name, rig.body_length_u, rig.height, rig.com.x, rig.com.y
    )?;
    for (name, e) in [("prosoma", rig.prosoma), ("abdomen", rig.abdomen)] {
        writeln!(
            f,
            "B\t{name}\t{}\t{}\t{}\t{}\t{}\t{}",
            e.center.x, e.center.y, e.center.z, e.radii.x, e.radii.y, e.radii.z
        )?;
    }
    for l in &rig.legs {
        write!(f, "R\t{}", l.name)?;
        for r in l.anatomy.radii {
            write!(f, "\t{r}")?;
        }
        writeln!(f)?;
    }
    Ok(())
}

fn species(root: &Path, out: &Path, name: &str) -> Result<bool> {
    let out = out.join(name);
    fs::create_dir_all(&out)?;
    let morph = Morphology::load(&root.join(format!("species/morphology/{name}.ron")))?;
    let model = RigModel::load(&root.join(format!("species/rigs/{name}.ron")))?;
    let functional = FunctionalProfile::load(&root.join(format!("species/functional/{name}.ron")))?;
    let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?;
    let rig = ResearchRig::build(&morph, &model, REFERENCE_L, limits)?;
    rig_metadata(&out, &rig)?;
    if functional.scientific_name() != rig.scientific_name || functional.family() != morph.family {
        return Err("functional profile identity mismatch".into());
    }
    let template = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
    let ground = functional.ground();
    let units = MotionUnits::new(rig.body_length_u, 1.0)?;
    let creep = ground.canonical(TargetPace::Creep, units)?.values();
    let walk = ground.canonical(TargetPace::Walk, units)?.values();
    let yaw = ground.stationary_yaw_rad_s.min(0.10);
    let probe = Probe {
        rig: &rig,
        limits,
        template: &template,
        world: ContinuousWorld::new(
            Rect::new(Vec2::new(-3000.0, -3000.0), Vec2::new(3000.0, 3000.0))?,
            ScreenEnvelope::new(rig.r_max, rig.body_extent, 10.0)?,
        )?,
        accel: walk.acceleration.min(walk.braking),
        yaw: ground.stationary_yaw_rad_s,
    };
    let scenarios = [
        Scenario {
            name: "idle",
            intent: MotorIntent::Stop,
            ticks: 120,
        },
        Scenario {
            name: "creep",
            intent: MotorIntent::Walk {
                v: creep.speed,
                omega: 0.0,
            },
            ticks: 360,
        },
        Scenario {
            name: "walk",
            intent: MotorIntent::Walk {
                v: walk.speed,
                omega: 0.0,
            },
            ticks: 360,
        },
        Scenario {
            name: "turn-cw",
            intent: MotorIntent::Turn { omega: yaw },
            ticks: 360,
        },
        Scenario {
            name: "turn-ccw",
            intent: MotorIntent::Turn { omega: -yaw },
            ticks: 360,
        },
    ];
    let mut passed = true;
    for scenario in scenarios {
        let mut trace = BufWriter::new(File::create(out.join(format!("{}.tsv", scenario.name)))?);
        let tail_path = out.join(format!("{}-stop-tail.tsv", scenario.name));
        let mut tail = BufWriter::new(File::create(&tail_path)?);
        let result = run(&probe, scenario, &mut trace, &mut tail);
        tail.flush()?;
        drop(tail);
        if fs::metadata(&tail_path)?.len() == 0 {
            fs::remove_file(&tail_path)?;
        }
        let (status, reason) = match result {
            Ok(()) => ("PASS", String::new()),
            Err(e) => {
                passed = false;
                ("FAIL", clean(&e.to_string()))
            }
        };
        writeln!(trace, "S\t{status}\t{reason}")?;
        trace.flush()?;
        println!("{name}/{}={status} {reason}", scenario.name);
    }
    Ok(passed)
}

fn main() -> Result<()> {
    let out = std::env::args_os()
        .nth(1)
        .ok_or("usage: research_motion_probe OUT")?;
    let out = Path::new(&out);
    fs::create_dir_all(out)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut failed = false;
    for name in SPECIES {
        match species(&root, out, name) {
            Ok(pass) => failed |= !pass,
            Err(e) => {
                failed = true;
                let dir = out.join(name);
                fs::create_dir_all(&dir)?;
                fs::write(dir.join("setup-error.txt"), e.to_string())?;
                eprintln!("{name}: {e}");
            }
        }
    }
    if failed {
        return Err("H2.4 dynamic screening requires review".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_frame_and_rejected_ik_keep_real_targets() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let name = SPECIES[0];
        let m = Morphology::load(&root.join(format!("species/morphology/{name}.ron")))?;
        let model = RigModel::load(&root.join(format!("species/rigs/{name}.ron")))?;
        let limits = AuditLimits::load(&root.join("species/biomechanics/generic.ron"))?;
        let rig = ResearchRig::build(&m, &model, REFERENCE_L, limits)?;
        let template = CanonicalSpecies::load(&root.join("species/generic.ron"))?;
        let probe = Probe {
            rig: &rig,
            limits,
            template: &template,
            accel: 147.6,
            yaw: 0.3,
            world: ContinuousWorld::new(
                Rect::new(Vec2::new(-3000.0, -3000.0), Vec2::new(3000.0, 3000.0))?,
                ScreenEnvelope::new(rig.r_max, rig.body_extent, 10.0)?,
            )?,
        };
        let (mut sim, _) = probe.simulation()?;
        let initial = sim.initial_frame()?;
        let good = probe.sample(&initial, None)?;
        assert!(good.errors.is_empty(), "{:?}", good.errors);
        assert_eq!(good.frame.legs.len(), 8);
        let mut bad = initial.clone();
        bad.tick += 1;
        bad.legs[0].foot_world = Vec2::new(2000.0, 2000.0);
        let rejected = probe.sample(&bad, Some(&good.frame))?;
        assert!(!rejected.errors.is_empty());
        let leg = rejected
            .diagnostic
            .iter()
            .find(|l| l.name == bad.legs[0].name)
            .ok_or("missing diagnostic leg")?;
        assert!(leg.geometry.is_err());
        assert!(leg.target.xy().dist(bad.legs[0].foot_world) < EPS);
        let mut trace = Vec::new();
        record(
            &mut trace,
            &rig,
            &rejected,
            &bad,
            MotorIntent::Stop,
            MotorPhase::Walking,
        )?;
        let trace = String::from_utf8(trace)?;
        assert!(trace.contains("\trejected\t"));
        assert!(trace.contains("bounded IK"));
        assert_eq!(trace.lines().filter(|l| l.starts_with("L\t")).count(), 8);
        // Regression from the first H2.4 report: the exact walk request at
        // tick 25 fails because its speculative Stop tail reaches tick 60.
        let mut main_trace = Vec::new();
        let mut tail_trace = Vec::new();
        let result = run(
            &probe,
            Scenario {
                name: "walk",
                intent: MotorIntent::Walk {
                    v: 44.28,
                    omega: 0.0,
                },
                ticks: 360,
            },
            &mut main_trace,
            &mut tail_trace,
        );
        let main_trace = String::from_utf8(main_trace)?;
        let tail_trace = String::from_utf8(tail_trace)?;
        assert!(result.is_err());
        assert!(main_trace.contains("F\t25\trejected\t"));
        assert!(!main_trace.contains("F\t26\t"));
        assert!(tail_trace.starts_with("H\tstop-tail\t25\n"));
        assert!(tail_trace.contains("F\t60\trejected\t"));
        assert!(tail_trace.contains("Q\tmargin preflight tick 60 R3/R4:"));
        assert!(tail_trace.contains("S\tPREDICTED_REJECTION\t"));
        assert!(tail_trace.contains("P\tR3\t"));
        Ok(())
    }
}
