use spider_brain::{physiology::Physiology, senses::SenseSpecies};

#[test]
fn effort_rest_food_and_water_have_distinct_effects() {
    let mut model = Physiology::new(SenseSpecies::Trochosa, None).unwrap();
    let initial = model.state();
    for _ in 0..300 {
        model.advance(0.02, 0.85, false).unwrap();
    }
    let worked = model.state();
    assert!(worked.energy < initial.energy && worked.fatigue > initial.fatigue);
    assert!(worked.hunger > initial.hunger && worked.hydration < initial.hydration);
    for _ in 0..300 {
        model.advance(0.02, 0.0, true).unwrap();
    }
    let rested = model.state();
    assert!(rested.energy > worked.energy && rested.fatigue < worked.fatigue);
    assert!(rested.hunger > worked.hunger);
    model.meal(0.6).unwrap();
    let fed = model.state();
    assert!(
        fed.hunger < rested.hunger
            && fed.energy > rested.energy
            && fed.hydration > rested.hydration
    );
    model.drink(1.0).unwrap();
    assert!(model.state().hydration >= fed.hydration);
}

#[test]
fn the_widow_spends_actual_silk_and_fear_decays() {
    let mut widow = Physiology::new(SenseSpecies::Latrodectus, Some(7000.0)).unwrap();
    assert!(widow.spend_silk(2100.0));
    assert_eq!(widow.silk_available(), Some(4900.0));
    assert_eq!(widow.state().silk, Some(0.7));
    assert!(!widow.spend_silk(5000.0));
    assert_eq!(widow.silk_available(), Some(4900.0));
    widow.alarm(0.7).unwrap();
    let fear = widow.state().fear;
    widow.advance(0.8, 0.0, true).unwrap();
    assert!(widow.state().fear < fear);
    let before = widow.state();
    assert!(widow.advance(f64::NAN, 0.0, true).is_err());
    assert_eq!(widow.state(), before);
}
