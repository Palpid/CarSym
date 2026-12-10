use crate::{CollisionTarget, EntityId};

/// A rejected request. The world is unchanged when one is returned.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SimError {
    #[error("timestep must be a finite number of seconds of at least 0.0001, got {0}")]
    InvalidTimestep(f64),
    #[error("pose components must be finite and coordinates within MAX_COORDINATE")]
    InvalidPose,
    #[error("input field `{field}` is out of range: {value}")]
    InvalidInput { field: &'static str, value: f64 },
    #[error("unknown entity {0}")]
    UnknownEntity(EntityId),
    #[error("input for tick {command_tick} is stale, world is at tick {current_tick}")]
    StaleInput {
        command_tick: u64,
        current_tick: u64,
    },
    #[error("{limit} events are waiting; step the world before spawning or destroying more")]
    EventQueueFull { limit: usize },
    #[error("spawn height {z} m puts the vehicle into the ground, the lowest is {min_z} m")]
    SpawnBelowGround { z: f64, min_z: f64 },
    #[error("nothing within {max_drop} m under a wheel supports a vehicle at that pose")]
    SpawnUnsupported { max_drop: f64 },
    #[error("spawn overlaps {}", describe(.other))]
    SpawnOverlaps { other: CollisionTarget },
    #[error("input queue is full ({limit} entries); step the world before queuing more")]
    InputQueueFull { limit: usize },
}

fn describe(target: &CollisionTarget) -> String {
    match target {
        CollisionTarget::Actor { actor_id } => format!("actor {actor_id}"),
        CollisionTarget::Obstacle { index } => format!("obstacle {index}"),
        CollisionTarget::Ground => "the ground".to_string(),
    }
}
