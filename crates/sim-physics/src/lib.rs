//! Headless raycast-vehicle physics on Rapier, the only authority for motion.
//!
//! The world frame is the `sim-core` one: metres, right-handed, Z up, yaw
//! counter-clockwise from +X. A vehicle's body frame is +X forward, +Y left,
//! +Z up, and its pose is the centre of the chassis box.

mod engine;
mod error;
mod props;
mod scene;
mod simulation;
mod spec;
mod vehicle;

pub use error::PhysicsError;
pub use props::{MAX_PROPS, Prop, PropContact, PropDrive, PropState};
pub use scene::Scene;
pub use sim_core::BoxObstacle;
pub use simulation::Simulation;
pub use spec::{BodyShape, DriveLayout, GRAVITY, VehicleSpec};
