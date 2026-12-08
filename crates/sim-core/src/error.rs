use crate::EntityId;

/// A rejected request. The world is unchanged when one is returned.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SimError {
    #[error("timestep must be a finite number of seconds greater than zero, got {0}")]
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
    #[error("input queue is full ({limit} entries); step the world before queuing more")]
    InputQueueFull { limit: usize },
}
