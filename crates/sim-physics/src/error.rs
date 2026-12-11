/// A rejected physics configuration.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PhysicsError {
    #[error("vehicle spec field `{field}` {requirement}")]
    InvalidSpec {
        field: &'static str,
        requirement: &'static str,
    },
    #[error("obstacle {index} needs finite values, positive half extents and a nearby centre")]
    InvalidObstacle { index: usize },
    #[error("road surface patch {index} is not a usable triangle mesh")]
    InvalidSurface { index: usize },
    #[error("timestep {seconds} s is too long for this suspension, the limit is {max_seconds} s")]
    UnstableTimestep { seconds: f64, max_seconds: f64 },
    #[error("{requested} props exceed the limit of {max}")]
    TooManyProps { requested: usize, max: usize },
    #[error("prop {id} {requirement}")]
    InvalidProp { id: u64, requirement: &'static str },
}
