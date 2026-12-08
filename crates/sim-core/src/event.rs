use serde::{Deserialize, Serialize};

use crate::EntityId;

/// Something that happened, stamped with the tick the world was at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Spawned { tick: u64, actor_id: EntityId },
    Destroyed { tick: u64, actor_id: EntityId },
}
