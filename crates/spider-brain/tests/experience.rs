use spider_brain::{
    experience::{Brain, Experience, Opportunity, Strategy},
    physiology::Physiology,
    senses::{PreyClass, SenseSpecies},
};

#[test]
fn feedback_updates_probabilities_and_only_the_matching_context() {
    let species = SenseSpecies::Phidippus;
    let needs = Physiology::new(species, None).unwrap().state();
    let fly = Opportunity::Prey(Some(PreyClass::Fly));
    let ant = Opportunity::Prey(Some(PreyClass::Ant));
    let mut brain = Brain::new(species, Experience::default());
    let innate = brain.choose(fly, needs, 0.95).unwrap();
    assert_eq!(innate.strategy, Strategy::Leap);
    brain.begin();
    brain.advance(0.6, 0.8);
    let outcome = brain.finish(false, 0.0).unwrap();
    assert!(outcome.cost > 0.0 && !outcome.success);
    assert!(brain.finish(false, 0.0).is_none());
    assert_eq!(
        brain.choose(fly, needs, 0.95).unwrap().strategy,
        Strategy::CloseLeap
    );
    assert_eq!(
        brain.choose(ant, needs, 0.95).unwrap().strategy,
        Strategy::Leap
    );
}

#[test]
fn innate_risk_preference_depends_on_confidence_and_internal_state() {
    let species = SenseSpecies::Trochosa;
    let context = Opportunity::Prey(Some(PreyClass::Cricket));
    let mut needs = Physiology::new(species, None).unwrap().state();
    let mut brain = Brain::new(species, Experience::default());
    assert_eq!(
        brain.choose(context, needs, 0.95).unwrap().strategy,
        Strategy::PredictiveLunge
    );
    needs.fear = 0.60;
    assert_eq!(
        brain.choose(context, needs, 0.35).unwrap().strategy,
        Strategy::CloseLunge
    );
    assert_eq!(
        brain
            .experience()
            .record(context, Strategy::CloseLunge)
            .attempts,
        0
    );
}

#[test]
fn inspection_selects_the_learned_prey_strategy_and_preserves_approach_cost() {
    let species = SenseSpecies::Phidippus;
    let needs = Physiology::new(species, None).unwrap().state();
    let fly = Opportunity::Prey(Some(PreyClass::Fly));
    let unknown = Opportunity::Prey(None);
    let mut brain = Brain::new(species, Experience::default());
    brain.choose(fly, needs, 0.95).unwrap();
    brain.begin();
    brain.finish(false, 0.0).unwrap();

    assert_eq!(
        brain.choose(unknown, needs, 0.95).unwrap().strategy,
        Strategy::Leap
    );
    brain.begin();
    brain.advance(0.6, 0.8);
    brain.resolve_prey_class(PreyClass::Fly, needs, 0.95);
    let choice = brain.decision().unwrap();
    assert_eq!(choice.context, fly);
    assert_eq!(choice.strategy, Strategy::CloseLeap);
    let result = brain.finish(true, 1.0).unwrap();
    assert_eq!(result.strategy, choice.strategy);
    assert!(result.cost > 0.09);
    assert_eq!(
        brain.experience().record(unknown, Strategy::Leap).attempts,
        0
    );
}
