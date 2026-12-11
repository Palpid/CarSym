//! Bodies that are not vehicles of the world: boxes that an outside controller
//! moves, such as the traffic cars near a driven vehicle or, later, the replica
//! of a remote vehicle.
//!
//! A prop is a box rigid body that Rapier treats as one of its own: vehicles
//! collide with it and push it. It is either [`PropDrive::Kinematic`], moved
//! each tick to a target pose by a velocity (so contacts see its real
//! speed), or [`PropDrive::Free`], a dynamic body that the contacts and its own
//! damping move. Props are not actors: they have no identity in the world, no
//! events and no place in a recording.

use serde::{Deserialize, Serialize};
use sim_core::{EntityId, MAX_COORDINATE};

use crate::PhysicsError;

/// Most props one simulation holds.
pub const MAX_PROPS: usize = 256;

/// Longest half extent of a prop, in metres.
pub(crate) const MAX_PROP_HALF_EXTENT: f64 = 20.0;
/// Heaviest prop, in kilograms.
pub(crate) const MAX_PROP_MASS: f64 = 100_000.0;

/// How a prop is moved this tick.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum PropDrive {
    /// Moved to `position` (the centre of the box) heading `yaw` by the end of
    /// the tick, by a velocity of its own. Vehicles cannot move it, but
    /// they feel its speed. A new prop appears at the target.
    Kinematic { position: [f64; 3], yaw: f64 },
    /// A dynamic body: it keeps the velocity it had, and from then on only
    /// contacts, friction and damping act on it. Only its heading can turn.
    /// A prop that does not exist yet cannot be created free.
    Free,
}

/// One prop that must exist this tick.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Prop {
    /// Chosen by the caller; unique among the props of one call.
    pub id: u64,
    /// Fixed when the prop is created.
    pub half_extents: [f64; 3],
    /// Fixed when the prop is created; matters once the prop is free.
    pub mass_kg: f64,
    pub drive: PropDrive,
}

/// Where a prop is after a step.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PropState {
    pub id: u64,
    pub position: [f64; 3],
    pub yaw: f64,
    pub velocity: [f64; 3],
    /// Whether it is dynamic.
    pub free: bool,
}

/// A vehicle that touched a prop during a step.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PropContact {
    pub prop_id: u64,
    pub actor_id: EntityId,
    /// Sum, over the collision substeps of the step, of the impulse the solver
    /// applied between the two, in newton seconds.
    pub impulse: f64,
}

pub(crate) fn validate(props: &[Prop]) -> Result<(), PhysicsError> {
    if props.len() > MAX_PROPS {
        return Err(PhysicsError::TooManyProps {
            requested: props.len(),
            max: MAX_PROPS,
        });
    }
    let bad = |id, requirement| Err(PhysicsError::InvalidProp { id, requirement });
    for (index, prop) in props.iter().enumerate() {
        let id = prop.id;
        if props[..index].iter().any(|other| other.id == id) {
            return bad(id, "is listed twice");
        }
        let extents = prop
            .half_extents
            .iter()
            .all(|&v| v.is_finite() && v > 0.0 && v <= MAX_PROP_HALF_EXTENT);
        if !extents {
            return bad(id, "needs positive, finite half extents of at most 20 m");
        }
        if !(prop.mass_kg.is_finite() && prop.mass_kg > 0.0 && prop.mass_kg <= MAX_PROP_MASS) {
            return bad(id, "needs a mass in (0, 100000] kg");
        }
        if let PropDrive::Kinematic { position, yaw } = prop.drive {
            let near = position.iter().all(|v| v.abs() <= MAX_COORDINATE);
            if !(near && yaw.is_finite()) {
                return bad(id, "needs a finite pose near the origin");
            }
        }
    }
    Ok(())
}
