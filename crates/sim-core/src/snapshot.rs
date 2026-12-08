use serde::{Deserialize, Serialize};

use crate::{EntityId, Event, Orientation, Pose, Timestep, Velocity};

/// The input currently held by an actor.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub throttle: f64,
    pub brake: f64,
    pub steer: f64,
    pub gear: i8,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EntitySnapshot {
    pub id: EntityId,
    /// Position and heading; `pose.yaw` always agrees with `orientation`.
    pub pose: Pose,
    pub orientation: Orientation,
    pub velocity: Velocity,
    pub control: Control,
}

/// A self-contained copy of the observable world state.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldSnapshot {
    pub tick: u64,
    pub timestep: Timestep,
    pub seed: u64,
    pub rng_state: u64,
    /// Ordered by id.
    pub entities: Vec<EntitySnapshot>,
    /// Events returned by the step that produced `tick`.
    pub events: Vec<Event>,
}
