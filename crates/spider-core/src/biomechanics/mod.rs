//! Experimental spatial mechanics. No mutation of the certified planar scheduler.
mod clearance;
mod ik;
pub use clearance::segment_distance;
pub use ik::{solve_leg, Anatomy, LegGeometry, SolveError, SEGMENTS};
mod shadow;
pub use shadow::{BodyPose3D, Frame3D, Leg3D, LegProfile, PoseConfig, Shadow3D, SpatialIssue};
mod joints;
pub use joints::{joint_angles, JointAngles, JointBounds, JOINT_NAMES};
mod bounded;
pub use bounded::{solve_leg_bounded, LegConstraints, LegRequest};
mod attachments;
pub use attachments::{compact_generic, prosoma_radius, LegAttachment, PROSOMA_RADII};
mod body_clearance;
pub use body_clearance::{
    capsule_ellipsoid_gap, check_body_clearance, BodyClearance, ABDOMEN_CENTER, ABDOMEN_RADII,
};
pub mod jump;
