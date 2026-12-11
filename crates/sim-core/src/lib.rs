//! Authoritative, headless simulation state.
//!
//! Units are metres, radians and seconds. The world frame is right-handed with
//! Z up (the OpenDRIVE convention); presentation adapters convert from it.

mod command;
mod dynamics;
mod error;
mod event;
mod obstacle;
mod rng;
mod snapshot;
mod surface;
mod time;
mod vehicle_class;
mod world;

pub use command::{Command, CommandOutcome, InputCommand, Pose};
pub use dynamics::{
    BodyState, Collision, CollisionTarget, Dynamics, DynamicsStep, Orientation, Velocity,
};
pub use error::SimError;
pub use event::Event;
pub use obstacle::BoxObstacle;
pub use rng::SimRng;
pub use snapshot::{Control, EntitySnapshot, WorldSnapshot};
pub use surface::{SurfaceKind, SurfaceMesh, SurfacePatch};
pub use time::{MIN_TIMESTEP, Timestep};
pub use vehicle_class::VehicleClass;
pub use world::{
    EntityId, MAX_COORDINATE, MAX_PENDING_EVENTS, MAX_QUEUED_INPUTS, World, WorldConfig,
};
