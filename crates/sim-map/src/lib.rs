//! OpenDRIVE import into a lane graph.
//!
//! Positions are in the file's local frame, which is the `sim-core` world frame:
//! metres, right-handed, Z up, yaw counter-clockwise from +X. Only lanes of type
//! `driving` enter the graph. Anything that would change where those lanes are
//! and is not implemented is rejected with [`MapError::Unsupported`]. Signals,
//! objects, road types and priorities are not read.

mod error;
mod geometry;
mod graph;
mod model;
mod parse;
mod topology;

pub use error::MapError;
pub use graph::{LaneGraph, MAX_SAMPLES};
pub use model::{
    Connection, ContactPoint, DrivingDirection, GeoOffset, Header, Junction, Lane, LaneId,
    LaneSample, Road, TrafficRule,
};

/// Bounds on what an untrusted map may make the importer allocate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportLimits {
    pub max_bytes: usize,
    /// XML nodes, including text and comments.
    pub max_nodes: u32,
}

impl Default for ImportLimits {
    fn default() -> Self {
        Self {
            max_bytes: 64 << 20,
            max_nodes: 4_000_000,
        }
    }
}
