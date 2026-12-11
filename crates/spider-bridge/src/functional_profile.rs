//! H2.3: declarative design targets, never motor admission.
use crate::{
    capability_units::{CanonicalMotion, LinearMagnitudes, MotionUnits, RelativeMotion},
    morphology::Morphology,
    research_rig::ResearchRig,
};
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

macro_rules! skills {
    ($($name:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
        pub enum Skill { $($name),+ }
        impl Skill {
            pub const ALL: &'static [Self] = &[$(Self::$name),+];
        }
    };
}

skills!(
    Rest,
    WalkTo,
    Face,
    Stop,
    Observe,
    Approach,
    Stalk,
    RunTo,
    Pursue,
    GroundPounce,
    JumpTo,
    Pounce,
    EscapeJump,
    AttachSilk,
    LaySilk,
    BuildWeb,
    TraverseWeb,
    RepairWeb,
    SenseVibration,
    SafetySilk,
    Immobilize,
    Capture,
    Feed,
    Groom,
    Flee,
    Freeze,
);

/// Project scope and intended specialization, NOT a statement about whether
/// every real member of the species can perform the action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Priority {
    Primary,
    Complementary,
    Limited,
    Deferred,
    Disabled,
}

impl Priority {
    pub fn in_scope(self) -> bool {
        matches!(self, Self::Primary | Self::Complementary | Self::Limited)
    }
}

/// No research rig has an admitted dynamic executor yet. No deserializable
/// Ready flag exists; H3-H9 must supply actual evidence and motor admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    AwaitingCertification,
    Deferred,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillEntry {
    skill: Skill,
    priority: Priority,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum HuntingStyle {
    VisualPounce,
    GroundPursuit,
    WebAmbush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum TargetOrigin {
    EngineeringHypothesis,
    ProjectRequirement,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundTargets {
    pub creep_bl_s: f64,
    pub walk_bl_s: f64,
    pub run_bl_s: f64,
    pub acceleration_bl_s2: f64,
    pub braking_bl_s2: f64,
    pub stationary_yaw_rad_s: f64,
    pub moving_yaw_rad_s: f64,
    pub run_bout_s: f64,
    pub recovery_s: f64,
    pub origin: TargetOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPace {
    Creep,
    Walk,
    Run,
}

fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

impl GroundTargets {
    fn validate(self) -> Result<(), String> {
        if self.origin != TargetOrigin::EngineeringHypothesis
            || ![
                self.creep_bl_s,
                self.walk_bl_s,
                self.run_bl_s,
                self.acceleration_bl_s2,
                self.braking_bl_s2,
                self.stationary_yaw_rad_s,
                self.moving_yaw_rad_s,
                self.run_bout_s,
                self.recovery_s,
            ]
            .into_iter()
            .all(positive)
            || self.creep_bl_s > self.walk_bl_s
            || self.walk_bl_s >= self.run_bl_s
            || self.moving_yaw_rad_s > self.stationary_yaw_rad_s
        {
            return Err("invalid ground target envelope".into());
        }
        Ok(())
    }

    /// Scalar targets only. No governor, runtime config or authorization.
    pub fn canonical(
        self,
        pace: TargetPace,
        units: MotionUnits,
    ) -> Result<CanonicalMotion, String> {
        self.validate()?;
        let speed = match pace {
            TargetPace::Creep => self.creep_bl_s,
            TargetPace::Walk => self.walk_bl_s,
            TargetPace::Run => self.run_bl_s,
        };
        units.to_canonical(RelativeMotion::new(LinearMagnitudes {
            speed,
            acceleration: self.acceleration_bl_s2,
            braking: self.braking_bl_s2,
            ..LinearMagnitudes::default()
        })?)
    }
}

/// H5 task-level requirements. Ratios use total task duration and measured
/// walk/run baselines, not instantaneous ballistic speed or target cruise.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JumpTargets {
    pub hunt_min_bl: f64,
    pub hunt_desired_bl: f64,
    pub experimental_bl: f64,
    pub effective_walk_ratio_min: f64,
    pub effective_walk_ratio_desired: [f64; 2],
    pub require_faster_than_run: bool,
    pub require_real_capture: bool,
    pub origin: TargetOrigin,
}

impl JumpTargets {
    fn validate(self) -> Result<(), String> {
        if self.origin != TargetOrigin::ProjectRequirement
            || ![
                self.hunt_min_bl,
                self.hunt_desired_bl,
                self.experimental_bl,
                self.effective_walk_ratio_min,
                self.effective_walk_ratio_desired[0],
                self.effective_walk_ratio_desired[1],
            ]
            .into_iter()
            .all(positive)
            || self.hunt_min_bl < 2.0
            || self.hunt_desired_bl < 3.0
            || self.experimental_bl < 5.0
            || self.hunt_min_bl > self.hunt_desired_bl
            || self.hunt_desired_bl > self.experimental_bl
            || self.effective_walk_ratio_min < 5.0
            || self.effective_walk_ratio_desired[0] < 10.0
            || self.effective_walk_ratio_min > self.effective_walk_ratio_desired[0]
            || self.effective_walk_ratio_desired[1] < 15.0
            || self.effective_walk_ratio_desired[0] > self.effective_walk_ratio_desired[1]
            || !self.require_faster_than_run
            || !self.require_real_capture
        {
            return Err("jump target weakens or contradicts H5 requirements".into());
        }
        Ok(())
    }
}

/// Material expressed as equivalent thread length, not mass or energy.
/// Rates and budgets are initial engineering hypotheses for H6 experiments.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SilkTargets {
    pub reserve_bl: f64,
    pub lay_rate_bl_s: f64,
    pub regeneration_bl_s: f64,
    pub max_thread_bl: f64,
    pub web_budget_bl: f64,
    pub max_threads: u32,
    pub origin: TargetOrigin,
}

impl SilkTargets {
    fn validate(self) -> Result<(), String> {
        if self.origin != TargetOrigin::EngineeringHypothesis
            || ![
                self.reserve_bl,
                self.lay_rate_bl_s,
                self.regeneration_bl_s,
                self.max_thread_bl,
                self.web_budget_bl,
            ]
            .into_iter()
            .all(positive)
            || self.regeneration_bl_s >= self.lay_rate_bl_s
            || self.max_thread_bl > self.web_budget_bl
            || self.web_budget_bl > self.reserve_bl
            || self.max_threads < 3
        {
            return Err("invalid silk resource targets".into());
        }
        Ok(())
    }
}

/// Private fields prevent mutating a validated profile in place. Strict RON
/// schema also prevents personality or a claimed certified status from being
/// smuggled into species parameters. Parse/load are the supported entrypoints.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "ProfileSource")]
pub struct FunctionalProfile {
    scientific_name: String,
    family: String,
    style: HuntingStyle,
    rationale: String,
    ground: GroundTargets,
    jump: Option<JumpTargets>,
    silk: Option<SilkTargets>,
    skills: Vec<SkillEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileSource {
    scientific_name: String,
    family: String,
    style: HuntingStyle,
    rationale: String,
    ground: GroundTargets,
    jump: Option<JumpTargets>,
    silk: Option<SilkTargets>,
    skills: Vec<SkillEntry>,
}

impl TryFrom<ProfileSource> for FunctionalProfile {
    type Error = String;

    fn try_from(source: ProfileSource) -> Result<Self, String> {
        let profile = Self {
            scientific_name: source.scientific_name,
            family: source.family,
            style: source.style,
            rationale: source.rationale,
            ground: source.ground,
            jump: source.jump,
            silk: source.silk,
            skills: source.skills,
        };
        profile.validate()?;
        Ok(profile)
    }
}

impl FunctionalProfile {
    pub fn parse(text: &str) -> Result<Self, String> {
        ron::from_str(text).map_err(|e| e.to_string())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text)
    }

    pub fn scientific_name(&self) -> &str {
        &self.scientific_name
    }

    pub fn family(&self) -> &str {
        &self.family
    }

    pub fn style(&self) -> HuntingStyle {
        self.style
    }

    pub fn ground(&self) -> GroundTargets {
        self.ground
    }

    pub fn jump(&self) -> Option<JumpTargets> {
        self.jump
    }

    pub fn silk(&self) -> Option<SilkTargets> {
        self.silk
    }

    pub fn priority(&self, skill: Skill) -> Priority {
        // Completeness is checked on every construction. Fail closed anyway.
        self.skills
            .iter()
            .find(|e| e.skill == skill)
            .map_or(Priority::Disabled, |e| e.priority)
    }

    pub fn availability(&self, skill: Skill) -> Availability {
        match self.priority(skill) {
            Priority::Disabled => Availability::Disabled,
            Priority::Deferred => Availability::Deferred,
            _ => Availability::AwaitingCertification,
        }
    }

    /// Verify provenance against the same morphology used to build the rig.
    /// Return actual body-relative conversion, never R_max or R_canon.
    pub fn units_for(
        &self,
        morphology: &Morphology,
        rig: &ResearchRig,
        px_per_u: f64,
    ) -> Result<MotionUnits, String> {
        morphology.validate()?;
        if self.scientific_name != morphology.scientific_name
            || self.family != morphology.family
            || self.scientific_name != rig.scientific_name
            || morphology.scale(rig.body_length_u)? != rig.units
        {
            return Err("functional profile does not match morphology/rig".into());
        }
        MotionUnits::new(rig.body_length_u, px_per_u)
    }

    fn validate(&self) -> Result<(), String> {
        if [&self.scientific_name, &self.family, &self.rationale]
            .iter()
            .any(|v| v.trim().is_empty())
        {
            return Err("missing functional profile metadata".into());
        }
        self.ground.validate()?;
        let mut seen = BTreeSet::new();
        if self.skills.iter().any(|e| !seen.insert(e.skill))
            || Skill::ALL.iter().any(|s| !seen.contains(s))
        {
            return Err("duplicate or missing skill declaration".into());
        }
        let active = |s| self.priority(s).in_scope();
        let primary = |s| self.priority(s) == Priority::Primary;
        for s in [
            Skill::Rest,
            Skill::WalkTo,
            Skill::Face,
            Skill::Stop,
            Skill::Approach,
            Skill::Capture,
            Skill::Feed,
            Skill::Groom,
            Skill::Flee,
            Skill::Freeze,
        ] {
            if !active(s) {
                return Err(format!("common skill excluded: {s:?}"));
            }
        }
        let jumps = [Skill::JumpTo, Skill::Pounce, Skill::EscapeJump];
        let web = [Skill::BuildWeb, Skill::TraverseWeb, Skill::RepairWeb];
        let silk = [Skill::AttachSilk, Skill::LaySilk];
        match self.style {
            HuntingStyle::VisualPounce => {
                if self.family != "Salticidae"
                    || !jumps.iter().copied().all(primary)
                    || !primary(Skill::Stalk)
                    || !primary(Skill::Observe)
                    || web.iter().copied().any(active)
                    || silk.iter().copied().any(active)
                    || self.silk.is_some()
                    || self.priority(Skill::SafetySilk) != Priority::Deferred
                {
                    return Err("inconsistent visual-pounce specialization".into());
                }
                self.jump.ok_or("missing H5 targets")?.validate()?;
            }
            HuntingStyle::GroundPursuit => {
                if self.family != "Lycosidae"
                    || ![Skill::RunTo, Skill::Pursue, Skill::GroundPounce]
                        .into_iter()
                        .all(primary)
                    || jumps
                        .iter()
                        .any(|s| self.priority(*s) != Priority::Disabled)
                    || web.iter().copied().any(active)
                    || silk.iter().copied().any(active)
                    || self.jump.is_some()
                    || self.silk.is_some()
                {
                    return Err("inconsistent ground-pursuit specialization".into());
                }
            }
            HuntingStyle::WebAmbush => {
                if self.family != "Theridiidae"
                    || self.priority(Skill::RunTo) != Priority::Limited
                    || self.priority(Skill::GroundPounce) != Priority::Disabled
                    || jumps
                        .iter()
                        .any(|s| self.priority(*s) != Priority::Disabled)
                    || !web.iter().chain(&silk).copied().all(primary)
                    || ![Skill::SenseVibration, Skill::Immobilize]
                        .into_iter()
                        .all(primary)
                    || self.jump.is_some()
                {
                    return Err("inconsistent web-ambush specialization".into());
                }
                self.silk.ok_or("missing H6 targets")?.validate()?;
            }
        }
        Ok(())
    }
}
