//! H3.2b-R2: longitudinal placement windows for the reduced anatomical IK.
//! Bounds are geometric planning constraints, not certification of a swing.
//! The existing whole-frame and predictive 3D gates remain authoritative.
use spider_bridge::research_rig::{ResearchRig, RigLeg};
use spider_core::{
    geometry::{convex_hull, point_in_convex_polygon, point_segment_distance},
    Simulation, Vec2,
};
use std::fmt::Write as _;

const EPS: f64 = 1e-7;

#[derive(Debug, Clone)]
struct Bound {
    name: String,
    group: String,
    pair: usize,
    home: Vec2,
    lower: f64,
    upper: f64,
    chord: f64,
}

#[derive(Debug, Clone)]
struct Window {
    bound: Bound,
    pep: f64,
    aep: f64,
    startup_lead: f64,
}

/// Planning policy for a requested pace. The default preserves R2 exactly.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Policy {
    pub(super) stroke_cap_u: Option<f64>,
    pub(super) steady_touchdown: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PlanningLimits {
    pub(super) min_reach: f64,
    pub(super) policy: Policy,
}

#[derive(Debug, Clone)]
pub(super) struct Plan {
    requested: f64,
    stride: f64,
    lift_reserve: f64,
    windows: Vec<Window>,
    first_aep_reduction: f64,
}

impl Plan {
    pub(super) fn stroke_u(&self) -> f64 {
        self.stride
    }

    /// Establish the two groups approximately half a stride apart.
    /// Delay of the second group is bounded by the neutral rear reach.
    /// No change to steady AEP/PEP or to the physical frame checks.
    pub(super) fn phase_start(
        &mut self,
        sim: &Simulation,
        speed: f64,
        touchdown: bool,
    ) -> Result<(), String> {
        let first = &sim.gait.groups.first().ok_or("missing gait group")?.name;
        let initial = (speed * sim.dt).max(0.5);
        let mut second = (initial + self.stride * 0.5).min(self.stride);
        for w in &self.windows {
            if &w.bound.group != first {
                second = second.min(-w.bound.lower - self.lift_reserve);
            }
        }
        if !second.is_finite() || second < initial {
            return Err("insufficient posterior reserve for initial phase".into());
        }
        for w in &mut self.windows {
            let distance = if &w.bound.group == first {
                initial
            } else {
                second
            };
            w.startup_lead = (-distance - w.pep).clamp(-self.stride, self.stride);
        }
        // At startup the opposite group is still at its neutral anchors.
        // A half-stroke placement avoids launching a full stride into that
        // group. Touchdown-aware windows compensate nominal swing travel.
        let duration = (sim.gait.k / speed).clamp(sim.gait.swing_dur_min, sim.gait.swing_dur_max);
        self.first_aep_reduction = if touchdown {
            speed * duration
        } else {
            self.stride * 0.5
        };
        Ok(())
    }

    fn first_reduction(&self, w: &Window) -> f64 {
        // The first anchor must retain enough posterior travel for the
        // following cycle plus the delayed-liftoff reserve. In particular,
        // do not shorten the rear targets of Phidippus when their PEP is
        // already at the calculated lower bound.
        let min_aep = (w.bound.lower + self.stride + self.lift_reserve).max(0.0);
        self.first_aep_reduction.min((w.aep - min_aep).max(0.0))
    }

    pub(super) fn apply(&self, sim: &mut Simulation) -> Result<(), String> {
        if sim.tick != 0 || sim.legs.len() != self.windows.len() {
            return Err("longitudinal windows require a fresh simulation".into());
        }
        // Transactional even if a configuration is malformed.
        let mut candidate = sim.clone();
        for leg in &mut candidate.legs {
            let w = self
                .windows
                .iter()
                .find(|w| w.bound.name == leg.config.name)
                .ok_or("missing longitudinal window")?;
            leg.configure_walk_window(w.pep, w.aep, w.startup_lead)?;
            leg.configure_first_aep_reduction(self.first_reduction(w))?;
        }
        *sim = candidate;
        Ok(())
    }

    pub(super) fn tsv(&self) -> String {
        let mut text = String::from(
            "leg\tgroup\trequested_u\tplanned_stroke_u\tlower_u\tupper_u\tPEP_u\tAEP_u\tlift_reserve_u\tstartup_lead_u\tchord_limit_u\tfirst_AEP_u\n",
        );
        for w in &self.windows {
            // Writing to String is infallible.
            let _ = writeln!(
                text,
                "{}\t{}\t{:.9}\t{:.9}\t{:.9}\t{:.9}\t{:.9}\t{:.9}\t{:.9}\t{:.9}\t{:.9}\t{:.9}",
                w.bound.name,
                w.bound.group,
                self.requested,
                self.stride,
                w.bound.lower,
                w.bound.upper,
                w.pep,
                w.aep,
                self.lift_reserve,
                w.startup_lead,
                w.bound.chord,
                (w.aep - self.first_reduction(w)).max(0.0),
            );
        }
        text
    }
}

fn effective(a: f64, b: f64, bend: f64) -> f64 {
    (a * a + b * b + 2.0 * a * b * bend.cos()).sqrt()
}

// Intersect the longitudinal line through the neutral foot with the radial
// annulus about the hip. Never jump to the other connected component across
// an unreachable inner hole. Values are relative to the neutral foot.
fn longitudinal_interval(delta: Vec2, inner: f64, outer: f64) -> Result<(f64, f64), String> {
    if !delta.is_finite()
        || !inner.is_finite()
        || !outer.is_finite()
        || inner < 0.0
        || outer <= inner
        || delta.len() < inner
        || delta.len() > outer
    {
        return Err("neutral contact outside planning annulus".into());
    }
    let y = delta.y.abs();
    let span = (outer * outer - y * y).max(0.0).sqrt();
    let mut lo = -span - delta.x;
    let mut hi = span - delta.x;
    if y < inner {
        let hole = (inner * inner - y * y).sqrt();
        if delta.x > 0.0 {
            lo = lo.max(hole - delta.x);
        } else {
            hi = hi.min(-hole - delta.x);
        }
    }
    Ok((lo, hi))
}

fn radial_bounds(
    rig: &ResearchRig,
    leg: &RigLeg,
    gain: f64,
    h_max: f64,
    reserve: f64,
) -> Result<(f64, f64), String> {
    let l = leg.anatomy.lengths;
    let a = effective(l[2], l[3], leg.anatomy.proximal_bend);
    let b = effective(l[4], l[5], leg.anatomy.distal_bend);
    let tip = l[6] * std::f64::consts::FRAC_1_SQRT_2;
    let c = l[0] + l[1] + tip;
    // Match the existing H3.1 pose hypotheses. Rotation of the root is
    // bounded by the sum of maximum pitch and roll, in radians.
    let angle = (3.5 * gain).to_radians();
    let root_move = 2.0 * leg.root.len() * (angle * 0.5).sin();
    let neutral_height = rig.height + leg.root.z;
    let z_low = neutral_height - root_move - h_max - tip;
    let z_high = neutral_height + root_move + gain * rig.body_length_u * 0.01 - tip;
    let z_max = z_low.abs().max(z_high.abs());
    let q = a + b - reserve;
    if !q.is_finite() || q <= z_max {
        return Err(format!("{} no outer reach at swing height", leg.name));
    }
    let outer = c + (q * q - z_max * z_max).sqrt() - root_move;
    // Use zero vertical separation for the inner bound (conservative).
    // This stays on the outward branch of the reduced-chain workspace.
    let inner = c + (a - b).abs() + reserve + root_move;
    Ok((inner, outer))
}

fn support_contains(points: &[Vec2], com: Vec2, start: f64, end: f64, pad: f64) -> bool {
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end < start {
        return false;
    }
    let hull = convex_hull(points);
    if hull.len() < 3 {
        return false;
    }
    // With fixed anchors and straight translation, containment of both
    // endpoints implies containment of the intervening center segment.
    // Check the anatomical COM AND the scheduler's conservative center.
    [
        com + Vec2::new(start, 0.0),
        Vec2::new(start, 0.0),
        com + Vec2::new(end, 0.0),
        Vec2::new(end, 0.0),
    ]
    .iter()
    .all(|p| {
        point_in_convex_polygon(*p, &hull, EPS)
            && hull
                .iter()
                .enumerate()
                .all(|(i, a)| point_segment_distance(*p, *a, hull[(i + 1) % hull.len()]) >= pad)
    })
}

#[derive(Clone, Copy)]
struct SupportSpan {
    com: Vec2,
    start: f64,
    pad: f64,
}

// A finite deterministic placement search. For a common stroke S, each
// leg's AEP is in [max(0, lower+S+lift_reserve), min(upper, advance, S-trigger)].
// Its PEP is AEP-S. This allows shorter initial forward placement on a
// front leg without requiring a shorter steady-state stroke on that leg.
fn place_group(
    group: &[&Bound],
    stroke: f64,
    advance: f64,
    lift_reserve: f64,
    trigger: f64,
    support: SupportSpan,
) -> Option<[f64; 4]> {
    if group.len() != 4 {
        return None;
    }
    let mut lower = [0.0; 4];
    let mut upper = [0.0; 4];
    for (i, leg) in group.iter().enumerate() {
        lower[i] = (leg.lower + stroke + lift_reserve).max(0.0);
        upper[i] = leg.upper.min(advance).min(stroke - trigger);
        if lower[i] > upper[i] {
            return None;
        }
    }
    let mut best: Option<(f64, [f64; 4])> = None;
    // Three offsets per leg; largest feasible sampled stroke is selected
    // outside this function. Not a claim of a global continuous optimum.
    for code in 0..81 {
        let mut digits = code;
        let mut aep = [0.0; 4];
        for (i, x) in aep.iter_mut().enumerate() {
            *x = lower[i] + (upper[i] - lower[i]) * f64::from(digits % 3) * 0.5;
            digits /= 3;
        }
        let points: Vec<_> = group
            .iter()
            .zip(aep)
            .map(|(leg, x)| leg.home + Vec2::new(x, 0.0))
            .collect();
        if !support_contains(&points, support.com, support.start, stroke, support.pad) {
            continue;
        }
        let score = aep.iter().map(|x| (x - advance).powi(2)).sum::<f64>();
        if best.as_ref().is_none_or(|(old, _)| score < *old) {
            best = Some((score, aep));
        }
    }
    best.map(|(_, aep)| aep)
}

pub(super) fn plan(
    rig: &ResearchRig,
    sim: &Simulation,
    speed: f64,
    gain: f64,
    phase_ticks: u32,
    curve_ratio: f64,
    limits: PlanningLimits,
) -> Result<Plan, String> {
    let min_reach = limits.min_reach;
    let policy = limits.policy;
    if rig.legs.len() != 8
        || sim.legs.len() != 8
        || sim.gait.groups.len() != 2
        || !speed.is_finite()
        || speed <= EPS
        || !(0.0..=1.0).contains(&gain)
        || !(-0.25..=0.25).contains(&curve_ratio)
        || phase_ticks > 2
        || !min_reach.is_finite()
        || min_reach < 8.0
        || policy
            .stroke_cap_u
            .is_some_and(|cap| !cap.is_finite() || cap <= 0.0)
    {
        return Err("invalid longitudinal planning inputs".into());
    }
    let mut bounds = Vec::with_capacity(8);
    let ratio = curve_ratio.abs();
    let speed_chord = sim.gait.max_foot_speed * sim.gait.swing_dur_max / 1.5_f64.hypot(3.1 * ratio);
    for leg in &rig.legs {
        let core = sim
            .legs
            .iter()
            .find(|l| l.config.name == leg.name)
            .ok_or("missing planning leg")?;
        let (inner, outer) = radial_bounds(rig, leg, gain, sim.gait.h_max, min_reach)?;
        // A5 may move the neutral contact, not the anatomical root. Use
        // that exact contact for both the radial and support geometry.
        let home = core.config.home_local;
        let (lower, upper) = longitudinal_interval(home - leg.root.xy(), inner, outer)
            .map_err(|e| format!("{}: {e}", leg.name))?;
        bounds.push(Bound {
            name: leg.name.clone(),
            group: core.config.group.clone(),
            pair: leg.pair,
            home,
            lower,
            upper,
            chord: (core.max_reach() / (1.0 + 2.0 * ratio)).min(speed_chord),
        });
    }
    let nominal_advance = speed * sim.gait.foot_lookahead;
    let threshold = sim
        .legs
        .iter()
        .map(|l| l.config.step_threshold)
        .fold(f64::INFINITY, f64::min);
    // An explicit amplitude is a longitudinal distance, not a time preset.
    // Keep the nominal forward placement bias but admit the requested stroke.
    // With no explicit cap retain the original R2 arithmetic exactly.
    let (advance, requested) = policy.stroke_cap_u.map_or(
        (nominal_advance, nominal_advance + threshold),
        |requested| {
            (
                nominal_advance.max((requested - threshold).max(0.0)),
                requested,
            )
        },
    );
    let lift_reserve = speed * sim.dt * (1.0 + 3.0 * f64::from(phase_ticks));
    let trigger = (speed * sim.dt).max(1.0);
    let pad = (speed * sim.dt).max(0.5);
    let base_duration = (sim.gait.k / speed).clamp(sim.gait.swing_dur_min, sim.gait.swing_dur_max);
    // A steady-speed planning hypothesis, not a support gate: the new
    // tetrad cannot support the body until at least the base swing duration
    // has elapsed. The actual startup, lift delays, braking and every
    // predicted frame MUST still pass the unchanged anatomical COM gate.
    let support = SupportSpan {
        com: rig.com,
        start: if policy.steady_touchdown {
            speed * base_duration
        } else {
            0.0
        },
        pad,
    };
    let mut stroke = bounds.iter().fold(requested, |s, b| {
        s.min(b.upper - b.lower - lift_reserve)
            .min(b.chord - lift_reserve)
    });
    if !stroke.is_finite() || !advance.is_finite() {
        return Err("nonfinite longitudinal stroke".into());
    }
    let groups: Vec<Vec<&Bound>> = sim
        .gait
        .groups
        .iter()
        .map(|g| {
            let mut members: Vec<_> = bounds.iter().filter(|b| b.group == g.name).collect();
            members.sort_by_key(|b| b.pair);
            members
        })
        .collect();
    // 0.5 u resolution; all actually executed frames still have to pass
    // the complete spatial IK, collision, COM, swing and Stop forecasts.
    while stroke > trigger + EPS {
        let mut windows = Vec::with_capacity(8);
        for (group_index, group) in groups.iter().enumerate() {
            let Some(aep) = place_group(group, stroke, advance, lift_reserve, trigger, support)
            else {
                break;
            };
            for (bound, x) in group.iter().zip(aep) {
                let duration =
                    (sim.gait.k / speed).clamp(sim.gait.swing_dur_min, sim.gait.swing_dur_max);
                let startup_lead = if group_index == 0 {
                    (speed * duration + lift_reserve).min(stroke * 0.5)
                } else {
                    0.0
                };
                windows.push(Window {
                    bound: (**bound).clone(),
                    pep: x - stroke,
                    aep: x,
                    startup_lead,
                });
            }
        }
        if windows.len() == 8 {
            return Ok(Plan {
                requested,
                stride: stroke,
                lift_reserve,
                windows,
                first_aep_reduction: 0.0,
            });
        }
        stroke -= 0.5;
    }
    Err("no common longitudinal window with nominal tetrad support".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longitudinal_annulus_and_inner_hole() {
        let (lo, hi) = longitudinal_interval(Vec2::new(6.0, 4.0), 3.0, 10.0).expect("annulus");
        let span = 84.0_f64.sqrt();
        assert!((lo + span + 6.0).abs() < EPS);
        assert!((hi - span + 6.0).abs() < EPS);
        let (lo, _) =
            longitudinal_interval(Vec2::new(6.0, 0.0), 3.0, 10.0).expect("outward branch");
        assert!((lo + 3.0).abs() < EPS);
        assert!(longitudinal_interval(Vec2::new(1.0, 0.0), 3.0, 10.0).is_err());
    }

    #[test]
    fn nominal_support_covers_both_ends() {
        let feet = [
            Vec2::new(-5.0, -5.0),
            Vec2::new(-5.0, 5.0),
            Vec2::new(5.0, -5.0),
            Vec2::new(5.0, 5.0),
        ];
        assert!(support_contains(&feet, Vec2::ZERO, 0.0, 4.0, 0.5));
        assert!(!support_contains(&feet, Vec2::ZERO, 0.0, 6.0, 0.5));
    }

    #[test]
    fn first_target_keeps_the_posterior_reserve() {
        let mut window = Window {
            bound: Bound {
                name: "L4".into(),
                group: "B".into(),
                pair: 4,
                home: Vec2::ZERO,
                lower: -25.935406349,
                upper: 192.799528225,
                chord: 98.119658119,
            },
            pep: -22.319436738,
            aep: 22.060320146,
            startup_lead: 21.415444335,
        };
        let plan = Plan {
            requested: 145.174905980,
            stride: 44.379756884,
            lift_reserve: 3.615969611,
            windows: Vec::new(),
            first_aep_reduction: 12.655893637,
        };
        assert!(plan.first_reduction(&window) < EPS);
        window.bound.lower = -184.0;
        assert!((plan.first_reduction(&window) - plan.first_aep_reduction).abs() < EPS);
    }

    #[test]
    fn touchdown_span_is_distinct_from_the_precontact_span() {
        let feet = [
            Vec2::new(2.0, -5.0),
            Vec2::new(2.0, 5.0),
            Vec2::new(12.0, -5.0),
            Vec2::new(12.0, 5.0),
        ];
        assert!(!support_contains(&feet, Vec2::ZERO, 0.0, 10.0, 0.5));
        assert!(support_contains(&feet, Vec2::ZERO, 3.0, 10.0, 0.5));
        assert!(!support_contains(&feet, Vec2::ZERO, 3.0, 13.0, 0.5));
    }
}
