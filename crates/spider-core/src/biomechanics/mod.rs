//! Experimental spatial mechanics. No mutation of the certified planar scheduler.
mod ik;
mod clearance;
pub use ik::{solve_leg, Anatomy, LegGeometry, SolveError, SEGMENTS};
pub use clearance::segment_distance;
mod shadow;
pub use shadow::{BodyPose3D, Frame3D, Leg3D, LegProfile, PoseConfig, Shadow3D, SpatialIssue};
