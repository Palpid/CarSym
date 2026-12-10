use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sim_core::{BoxObstacle, MAX_COORDINATE, SurfaceMesh};

use crate::PhysicsError;

/// Static geometry: an infinite flat ground at `z = 0` plus obstacles.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Collision events refer to obstacles by their index here.
    pub obstacles: Vec<BoxObstacle>,
    /// The road surface of a map. With one, the flat ground lies just under its
    /// lowest point instead of at `z = 0`.
    #[serde(skip)]
    pub surface: Option<Arc<SurfaceMesh>>,
}

impl Scene {
    pub(crate) fn validate(&self) -> Result<(), PhysicsError> {
        let valid = |obstacle: &BoxObstacle| {
            obstacle.center.iter().all(|v| v.abs() <= MAX_COORDINATE)
                && obstacle
                    .half_extents
                    .iter()
                    .all(|&v| v > 0.0 && v <= MAX_COORDINATE)
                && obstacle.yaw.is_finite()
                && obstacle.pitch.abs() < std::f64::consts::FRAC_PI_2
        };
        match self.obstacles.iter().position(|o| !valid(o)) {
            Some(index) => Err(PhysicsError::InvalidObstacle { index }),
            None => Ok(()),
        }
    }
}
