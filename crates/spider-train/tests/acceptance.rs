use spider_train::{evaluate, train_generation, Config, Env, Policy, Species, Trainer, SPECIES};

#[test]
fn zero_policy_replays_baseline_bit_for_bit() -> Result<(), String> {
    for name in SPECIES {
        let species = Species::load(name, None)?;
        for seed in [7, 19, 31] {
            let mut baseline = Env::reset(&species, seed, 0.3, 600)?;
            let mut residual = Env::reset(&species, seed, 0.3, 600)?;
            let policy = Policy::zero();
            while !baseline.done() {
                let a = baseline.step_baseline();
                let b = residual.step(&policy.action(&residual.observation()));
                assert_eq!(a, b, "{name}: seed {seed}");
                assert_eq!(baseline.hash(), residual.hash());
            }
            assert_eq!(baseline.outcome(), residual.outcome());
        }
    }
    Ok(())
}

#[test]
fn es_reproducible_and_resume_exact() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let cfg = Config {
        seed: 123,
        population: 4,
        sigma: 0.04,
        learning_rate: 0.02,
        ticks: 180,
    };
    let mut a = Trainer::new(cfg)?;
    let mut b = a.clone();
    let initial = evaluate(&species, &a.policy, 42, 2, 120, 0.3)?;
    assert!(initial.iter().all(|row| row.baseline == row.policy));
    train_generation(&species, &mut a)?;
    train_generation(&species, &mut b)?;
    assert_eq!(
        a.encode(&species, "test-commit"),
        b.encode(&species, "test-commit")
    );
    let encoded = b.encode(&species, "test-commit");
    let mut resumed = Trainer::decode(&encoded, &species, "test-commit")?;
    assert!(Trainer::decode(&encoded, &species, "other-commit").is_err());
    assert!(Trainer::decode(&(encoded + "x"), &species, "test-commit").is_err());
    train_generation(&species, &mut a)?;
    train_generation(&species, &mut resumed)?;
    assert_eq!(
        a.encode(&species, "test-commit"),
        resumed.encode(&species, "test-commit")
    );
    Ok(())
}

#[test]
fn frozen_eval_has_both_policies_and_same_seeds() -> Result<(), String> {
    let species = Species::load(SPECIES[0], None)?;
    let rows = evaluate(&species, &Policy::zero(), 42, 3, 120, 0.3)?;
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert_eq!(row.baseline, row.policy);
    }
    Ok(())
}
