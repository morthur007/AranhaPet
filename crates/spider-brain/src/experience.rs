//! Innate skill selection with individual, context-specific experience.
use crate::{
    physiology::Needs,
    senses::{PreyClass, SenseSpecies},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Opportunity {
    Prey(Option<PreyClass>),
    Silk,
    LostPrey(Option<PreyClass>, bool),
    WebSite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Strategy {
    Leap,
    CloseLeap,
    PredictiveLunge,
    CloseLunge,
    SwiftWrap,
    DeliberateWrap,
    SweepLastSighting,
    CheckLandmark,
    WideWeb,
    FocusedWeb,
}

impl Strategy {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Leap => "leap",
            Self::CloseLeap => "close_leap",
            Self::PredictiveLunge => "predictive_lunge",
            Self::CloseLunge => "close_lunge",
            Self::SwiftWrap => "swift_wrap",
            Self::DeliberateWrap => "deliberate_wrap",
            Self::SweepLastSighting => "sweep_last_sighting",
            Self::CheckLandmark => "check_landmark",
            Self::WideWeb => "wide_web",
            Self::FocusedWeb => "focused_web",
        }
    }

    fn innate(self) -> (f64, f64, f64) {
        // Prior probability of success, relative time/effort cost, exposure.
        match self {
            Self::Leap => (0.68, 0.09, 0.74),
            Self::CloseLeap => (0.63, 0.15, 0.35),
            Self::PredictiveLunge => (0.69, 0.12, 0.68),
            Self::CloseLunge => (0.63, 0.17, 0.31),
            Self::SwiftWrap => (0.71, 0.08, 0.65),
            Self::DeliberateWrap => (0.65, 0.14, 0.24),
            Self::SweepLastSighting => (0.60, 0.12, 0.46),
            Self::CheckLandmark => (0.53, 0.09, 0.30),
            Self::WideWeb => (0.67, 0.18, 0.38),
            Self::FocusedWeb => (0.60, 0.15, 0.29),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Record {
    pub attempts: u64,
    pub successes: u64,
    pub mean_cost: f64,
    pub mean_benefit: f64,
}

impl Record {
    fn update(&mut self, result: Outcome) {
        self.attempts += 1;
        self.successes += u64::from(result.success);
        let weight = 1.0 / self.attempts as f64;
        self.mean_cost += (result.cost - self.mean_cost) * weight;
        if result.success {
            self.mean_benefit += (result.benefit - self.mean_benefit) / self.successes as f64;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Experience(BTreeMap<(Opportunity, Strategy), Record>);

impl Experience {
    pub fn valid(&self) -> bool {
        self.0.values().all(|row| {
            row.successes <= row.attempts
                && row.attempts < u64::MAX / 2
                && (0.0..=1.0).contains(&row.mean_cost)
                && (0.0..=1.0).contains(&row.mean_benefit)
        })
    }

    pub fn record(&self, context: Opportunity, skill: Strategy) -> Record {
        self.0.get(&(context, skill)).copied().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Candidate {
    pub strategy: Strategy,
    pub probability: f64,
    pub utility: f64,
    pub attempts: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Decision {
    pub context: Opportunity,
    pub strategy: Strategy,
    pub candidates: [Candidate; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Outcome {
    pub context: Opportunity,
    pub strategy: Strategy,
    pub success: bool,
    pub cost: f64,
    pub benefit: f64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Brain {
    species: SenseSpecies,
    experience: Experience,
    decision: Option<Decision>,
    attempt: Option<(Decision, f64)>,
    outcome: Option<Outcome>,
}

impl Brain {
    pub fn new(species: SenseSpecies, experience: Experience) -> Self {
        Self {
            species,
            experience,
            decision: None,
            attempt: None,
            outcome: None,
        }
    }

    pub fn experience(&self) -> &Experience {
        &self.experience
    }
    pub fn decision(&self) -> Option<Decision> {
        self.decision
    }
    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    pub fn choose(
        &mut self,
        context: Opportunity,
        needs: Needs,
        confidence: f64,
    ) -> Option<Decision> {
        if !confidence.is_finite() || self.attempt.is_some() {
            return None;
        }
        let innate = match (self.species, context) {
            (SenseSpecies::Phidippus, Opportunity::Prey(_)) => {
                [Strategy::Leap, Strategy::CloseLeap]
            }
            (SenseSpecies::Trochosa, Opportunity::Prey(_)) => {
                [Strategy::PredictiveLunge, Strategy::CloseLunge]
            }
            (SenseSpecies::Latrodectus, Opportunity::Silk) => {
                [Strategy::SwiftWrap, Strategy::DeliberateWrap]
            }
            (SenseSpecies::Trochosa, Opportunity::LostPrey(..)) => {
                [Strategy::SweepLastSighting, Strategy::CheckLandmark]
            }
            (SenseSpecies::Latrodectus, Opportunity::WebSite) => {
                [Strategy::WideWeb, Strategy::FocusedWeb]
            }
            _ => return None,
        };
        let candidates = innate.map(|strategy| {
            let record = self.experience.record(context, strategy);
            let (prior, cost, exposure) = strategy.innate();
            let n = record.attempts as f64;
            // Four fictitious observations encode the innate prior. Real feedback
            // gradually displaces those observations instead of zeroing a skill.
            let probability = (4.0 * prior + record.successes as f64) / (4.0 + n);
            let cost_estimate = (2.0 * cost + record.mean_cost * n) / (2.0 + n);
            let successes = record.successes as f64;
            let reward = (2.0 + record.mean_benefit * successes) / (2.0 + successes);
            let risk = (1.0 - confidence.clamp(0.0, 1.0)) * 0.22 + needs.fear * 0.42;
            let explore = (0.255 + 0.10 * needs.curiosity) / (1.0 + n);
            let utility = probability * reward * (0.45 + 0.55 * needs.hunger)
                - cost_estimate * (0.6 + 0.6 * (1.0 - needs.energy) + 0.35 * needs.fatigue)
                - exposure * risk
                + explore;
            Candidate {
                strategy,
                probability,
                utility,
                attempts: record.attempts,
            }
        });
        let chosen = if candidates[1].utility > candidates[0].utility {
            candidates[1]
        } else {
            candidates[0]
        };
        let decision = Decision {
            context,
            strategy: chosen.strategy,
            candidates,
        };
        self.decision = Some(decision);
        Some(decision)
    }

    /// Charge from a committed strategy until it has a real outcome.
    pub fn begin(&mut self) {
        if let (None, Some(decision)) = (self.attempt, self.decision) {
            self.attempt = Some((decision, 0.0));
        }
    }

    pub fn advance(&mut self, elapsed: f64, effort: f64) {
        if elapsed.is_finite() && elapsed > 0.0 && (0.0..=1.0).contains(&effort) {
            if let Some((_, cost)) = &mut self.attempt {
                *cost = (*cost + elapsed * (0.065 + 0.12 * effort)).min(1.0);
            }
        }
    }

    pub fn charge(&mut self, cost: f64) {
        if cost.is_finite() && cost >= 0.0 {
            if let Some((_, total)) = &mut self.attempt {
                *total = (*total + cost).min(1.0);
            }
        }
    }

    /// Reevaluate an unknown prey after inspection, carrying the approach cost.
    pub fn resolve_prey_class(&mut self, class: PreyClass, needs: Needs, confidence: f64) {
        if self
            .attempt
            .is_some_and(|(decision, _)| decision.context == Opportunity::Prey(None))
        {
            let previous = self.attempt.take();
            if let Some(decision) = self.choose(Opportunity::Prey(Some(class)), needs, confidence) {
                self.attempt = previous.map(|(_, cost)| (decision, cost));
            } else {
                self.attempt = previous;
            }
        }
    }

    pub fn finish(&mut self, success: bool, benefit: f64) -> Option<Outcome> {
        if !(0.0..=1.0).contains(&benefit) {
            return None;
        }
        let (decision, cost) = self.attempt.take()?;
        let result = Outcome {
            context: decision.context,
            strategy: decision.strategy,
            success,
            cost,
            benefit,
        };
        self.experience
            .0
            .entry((result.context, result.strategy))
            .or_default()
            .update(result);
        self.outcome = Some(result);
        Some(result)
    }
}
