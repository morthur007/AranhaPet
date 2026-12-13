use spider_train::{
    es_r2::{generation, R2Config, R2Trainer},
    evaluate, Config, Species, SPECIES,
};

fn config() -> R2Config {
    R2Config {
        es: Config {
            seed: 123,
            population: 4,
            sigma: 0.05,
            learning_rate: 0.01,
            ticks: 90,
        },
        training_episodes: 2,
        validation_episodes: 4,
        promotion_streak: 5,
    }
}

#[test]
fn r2_determinism_elitism_and_resume() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let mut a = R2Trainer::new(config())?;
    let mut b = a.clone();
    for _ in 0..2 {
        let first = generation(&species, &mut a)?;
        let second = generation(&species, &mut b)?;
        assert_eq!(first.score, second.score);
        assert!(first.score.at_least(first.incumbent));
        assert_eq!(first.used_level, 30);
        assert_eq!(a.level(), 30);
        assert_eq!(a.encode(&species, "test"), b.encode(&species, "test"));
    }
    let text = b.encode(&species, "test");
    let mut resumed = R2Trainer::decode(&text, &species, "test")?;
    assert!(R2Trainer::decode(&text, &species, "other").is_err());
    assert!(R2Trainer::decode(&(text + "x"), &species, "test").is_err());
    generation(&species, &mut a)?;
    generation(&species, &mut resumed)?;
    assert_eq!(a.encode(&species, "test"), resumed.encode(&species, "test"));
    Ok(())
}

#[test]
fn r2_initial_policy_matches_baseline() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let trainer = R2Trainer::new(config())?;
    let rows = evaluate(&species, trainer.policy(), 42, 3, 120, 0.3)?;
    assert!(rows.iter().all(|row| row.baseline == row.policy));
    Ok(())
}
