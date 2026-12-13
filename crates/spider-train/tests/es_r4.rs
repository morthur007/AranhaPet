use spider_train::{
    es_r4::{
        self,
        optimizer::{generation, R4Config, R4Trainer},
        Policy, Species, ACTION, OBS,
    },
    Config, SPECIES,
};

#[test]
fn spatial_zero_is_deterministic_and_sensors_finite() -> Result<(), String> {
    for name in SPECIES {
        let species = Species::load(name, None)?;
        let mut a = es_r4::Environment::reset(&species, 17, 0.3, 120)?;
        let mut b = es_r4::Environment::reset(&species, 17, 0.3, 120)?;
        while !a.done() {
            let obs = a.observation()?;
            assert_eq!(obs.len(), OBS);
            assert!(obs.iter().all(|v| v.is_finite()));
            a.step(&[0.0; ACTION])?;
            b.step(&[0.0; ACTION])?;
            assert_eq!(a.outcome(), b.outcome());
        }
    }
    Ok(())
}

#[test]
fn r4_checkpoint_and_resume() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let config = R4Config {
        es: Config {
            seed: 19,
            population: 4,
            sigma: 0.02,
            learning_rate: 0.01,
            ticks: 30,
        },
        training_episodes: 2,
        validation_episodes: 4,
        finalists: 2,
        promotion_streak: 5,
    };
    let mut a = R4Trainer::new(config, 30, Policy::zero())?;
    let mut b = a.clone();
    generation(&species, &mut a)?;
    generation(&species, &mut b)?;
    let checkpoint = a.encode(&species, "test");
    assert_eq!(checkpoint, b.encode(&species, "test"));
    let mut resumed = R4Trainer::decode(&checkpoint, &species, "test")?;
    assert!(R4Trainer::decode(&(checkpoint + "x"), &species, "test").is_err());
    generation(&species, &mut a)?;
    generation(&species, &mut resumed)?;
    assert_eq!(a.encode(&species, "test"), resumed.encode(&species, "test"));
    Ok(())
}

#[test]
fn zero_policy_matches_spatial_baseline_and_trace() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let a = es_r4::rollout(&species, None, 123, 90, 0.3)?;
    let zero = Policy::zero();
    let b = es_r4::rollout(&species, Some(&zero), 123, 90, 0.3)?;
    assert_eq!(a, b);
    let mut trace = Vec::new();
    assert_eq!(
        a,
        es_r4::trace::live(&species, Some(&zero), 123, 90, 0.3, &mut trace)?
    );
    Ok(())
}

#[test]
fn planar_trace_is_classified_without_replaying_policy() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let mut input = Vec::new();
    let a = spider_train::audit::trace(&species.legacy, None, 123, 90, 0.3, &mut input)?;
    let mut out = Vec::new();
    let r = es_r4::trace::spatialize(&species, input.as_slice(), &mut out)?;
    assert_eq!(r.hash, a.hash);
    assert_eq!(r.alive, a.alive);
    assert_eq!(r.frames, a.ticks + 1);
    Ok(())
}

#[test]
fn legacy_policy_import_is_explicit_and_new_network_is_finite() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let legacy = spider_train::Trainer::new(Config {
        seed: 123,
        population: 4,
        sigma: 0.02,
        learning_rate: 0.01,
        ticks: 30,
    })?;
    let checkpoint = legacy.encode(&species.legacy, "test");
    assert!(R4Trainer::decode(&checkpoint, &species, "test").is_err());
    let (policy, level) = es_r4::import_policy(&species, &checkpoint, "test")?;
    assert_eq!(level, 30);
    let env = es_r4::Environment::reset(&species, 17, 0.3, 30)?;
    assert!(policy
        .action(&env.observation()?)
        .iter()
        .all(|x| x.is_finite()));
    Ok(())
}
