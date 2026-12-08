use serde::{Deserialize, Serialize};

use crate::{CollisionTarget, EntityId};

/// Something that happened, stamped with the tick the world was at.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Spawned {
        tick: u64,
        actor_id: EntityId,
    },
    Destroyed {
        tick: u64,
        actor_id: EntityId,
    },
    /// Contact began during the step that started at `tick`.
    Collision {
        tick: u64,
        actor_id: EntityId,
        other: CollisionTarget,
    },
}
