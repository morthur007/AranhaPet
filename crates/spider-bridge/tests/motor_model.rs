use spider_brain::Pace;
use spider_bridge::motor_model::{MotorModel, Primitive, TimingSample};

fn sample(extent: f64, arrival: u64, settled: u64) -> TimingSample {
    TimingSample {
        primitive: Primitive::Straight,
        pace: Pace::Run,
        extent,
        arrival_ticks: arrival,
        settled_ticks: settled,
    }
}
#[test]
fn timing_model_interpolates_only_between_real_samples() {
    let model = MotorModel::new(vec![sample(100.0, 60, 100), sample(200.0, 90, 130)]).unwrap();
    let predicted = model
        .predict(Primitive::Straight, Pace::Run, 150.0)
        .unwrap();
    assert_eq!(
        (predicted.arrival_ticks, predicted.settled_ticks),
        (75.0, 115.0)
    );
    assert!(model
        .predict(Primitive::Straight, Pace::Run, 99.0)
        .is_none());
    assert!(model
        .predict(Primitive::Straight, Pace::Run, 201.0)
        .is_none());
    assert!(model
        .predict(Primitive::Straight, Pace::Walk, 150.0)
        .is_none());
    assert!(model.predict(Primitive::FaceCw, Pace::Run, 150.0).is_none());
}
#[test]
fn timing_model_rejects_duplicate_invalid_and_empty_tables() {
    assert!(MotorModel::new(vec![]).is_err());
    assert!(MotorModel::new(vec![sample(100.0, 60, 59)]).is_err());
    assert!(MotorModel::new(vec![sample(f64::NAN, 60, 100)]).is_err());
    assert!(MotorModel::new(vec![sample(100.0, 60, 100), sample(100.0, 65, 110)]).is_err());
}
