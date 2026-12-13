use spider_train::{
    audit::trace,
    es_r3::{generation, R3Config, R3Trainer},
    evaluate, Config, Policy, Species, SPECIES,
};

#[test]
fn audit_does_not_change_episode() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let policy = Policy::zero();
    let rows = evaluate(&species, &policy, 9876, 3, 180, 0.5)?;
    for row in rows {
        let mut bytes = Vec::new();
        assert_eq!(
            trace(&species, None, row.seed, 180, 0.5, &mut bytes)?,
            row.baseline
        );
        bytes.clear();
        assert_eq!(
            trace(&species, Some(&policy), row.seed, 180, 0.5, &mut bytes)?,
            row.policy
        );
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        assert!(text.contains("F\t0\t"));
        assert_eq!(
            text.lines().filter(|l| l.starts_with("F\t")).count() as u64,
            row.policy.ticks + 1
        );
    }
    Ok(())
}

#[test]
fn r3_resume_and_determinism() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let config = R3Config {
        es: Config {
            seed: 19,
            population: 8,
            sigma: 0.05,
            learning_rate: 0.01,
            ticks: 90,
        },
        training_episodes: 2,
        validation_episodes: 4,
        finalists: 2,
        promotion_streak: 5,
    };
    let mut a = R3Trainer::new(config, 50, Policy::zero())?;
    let mut b = a.clone();
    let first = generation(&species, &mut a)?;
    let second = generation(&species, &mut b)?;
    assert_eq!(first.champion, second.champion);
    let checkpoint = a.encode(&species, "test");
    assert_eq!(checkpoint, b.encode(&species, "test"));
    let mut resumed = R3Trainer::decode(&checkpoint, &species, "test")?;
    assert!(R3Trainer::decode(&(checkpoint + "x"), &species, "test").is_err());
    generation(&species, &mut a)?;
    generation(&species, &mut resumed)?;
    assert_eq!(a.encode(&species, "test"), resumed.encode(&species, "test"));
    Ok(())
}
