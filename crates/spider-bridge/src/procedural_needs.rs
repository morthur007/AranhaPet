//! Measure locomotor effort from poses that the motor actually accepted.
use crate::procedural_gait::{ProceduralGait, DT};
use spider_core::biomechanics::BodyPose3D;

pub(crate) fn effort(motor: &ProceduralGait, before: BodyPose3D, after: BodyPose3D) -> f64 {
    let profile = motor.profile();
    let translation = before.origin.xy().dist(after.origin.xy()) / (profile.max_speed * DT);
    let rotation = (after.yaw - before.yaw).abs() / (profile.max_yaw * DT);
    (translation + 0.45 * rotation).clamp(0.0, 1.0)
}
