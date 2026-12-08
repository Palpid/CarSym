//! The seam between the world and whatever moves its actors.
//!
//! The world owns identity, lifecycle, inputs and time; a [`Dynamics`]
//! implementation owns motion. This crate stays independent of any physics engine.

use serde::{Deserialize, Serialize};

use crate::{EntityId, EntitySnapshot, Timestep};

/// Unit quaternion rotating body axes (+X forward, +Y left, +Z up) into the
/// world frame.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Orientation {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl Default for Orientation {
    /// Identity: facing +X, upright.
    fn default() -> Self {
        Self::from_yaw(0.0)
    }
}

impl Orientation {
    /// Upright, rotated counter-clockwise about +Z by `yaw` radians.
    pub fn from_yaw(yaw: f64) -> Self {
        let (z, w) = (yaw * 0.5).sin_cos();
        Self {
            x: 0.0,
            y: 0.0,
            z,
            w,
        }
    }

    /// Heading of the body's forward axis projected on the ground, in `[-pi, pi]`.
    pub fn yaw(self) -> f64 {
        let Self { x, y, z, w } = self;
        (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z))
    }
}

/// World-frame velocities: linear in m/s, angular in rad/s.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Velocity {
    pub linear: [f64; 3],
    pub angular: [f64; 3],
}

/// Where one actor is after a dynamics step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyState {
    pub actor_id: EntityId,
    /// Body reference point in the world frame, in metres.
    pub position: [f64; 3],
    pub orientation: Orientation,
    pub velocity: Velocity,
}

/// What an actor ran into.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CollisionTarget {
    Actor {
        actor_id: EntityId,
    },
    /// A static obstacle, identified by its position in the scene description.
    Obstacle {
        index: u32,
    },
    /// The body itself, not a wheel, touched the ground.
    Ground,
}

/// A contact that began during a step. Two actors are reported once, from the
/// one with the lower id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Collision {
    pub actor_id: EntityId,
    pub other: CollisionTarget,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DynamicsStep {
    pub bodies: Vec<BodyState>,
    pub collisions: Vec<Collision>,
}

/// Moves actors forward in time.
pub trait Dynamics {
    /// Advances by exactly `timestep`. `actors` is the complete set of living
    /// actors, ordered by id, with the controls in force for this step.
    fn step(&mut self, timestep: Timestep, actors: &[EntitySnapshot]) -> DynamicsStep;
}
