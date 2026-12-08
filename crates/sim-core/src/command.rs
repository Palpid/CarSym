use serde::{Deserialize, Serialize};

use crate::EntityId;

/// Position in metres and heading in radians, counter-clockwise about +Z from +X.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
}

/// Driver input for one actor, taking effect on the step that starts at `tick`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputCommand {
    pub tick: u64,
    pub actor_id: EntityId,
    /// Pedal position in `[0, 1]`.
    pub throttle: f64,
    /// Pedal position in `[0, 1]`.
    pub brake: f64,
    /// Normalized steering in `[-1, 1]`; positive turns left (yaw increases).
    pub steer: f64,
    /// `-1` reverse, `0` neutral, `1..` forward gears.
    pub gear: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Spawn { pose: Pose },
    Destroy { actor_id: EntityId },
    Input(InputCommand),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CommandOutcome {
    Spawned { actor_id: EntityId },
    Destroyed { actor_id: EntityId },
    InputQueued,
}
