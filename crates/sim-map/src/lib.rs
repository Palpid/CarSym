//! OpenDRIVE import into a lane graph.
//!
//! Positions are in the file's local frame, which is the `sim-core` world frame:
//! metres, right-handed, Z up, yaw counter-clockwise from +X. Only drivable lanes
//! (see [`LaneType`]) enter the graph. Anything that would change where those
//! lanes are and is not implemented is rejected with [`MapError::Unsupported`],
//! `poly3` and `paramPoly3` geometry included. Signals, objects, road types and
//! priorities are not read by [`LaneGraph::from_xodr`]; [`read_objects`] reads
//! signals, signal references, controllers and objects as neutral data, and
//! [`LaneGraph::with_objects`] attaches them to a map.

mod check;
mod error;
mod geometry;
mod graph;
mod model;
mod objects;
mod parse;
mod prescan;
mod surface;
mod topology;

pub use error::MapError;
pub use graph::{Connectivity, LaneGraph, MAX_SAMPLES};
pub use model::{
    Connection, ContactPoint, DrivingDirection, GeoOffset, Header, Junction, Lane, LaneId,
    LaneSample, LaneType, Road, TrafficRule,
};
pub use objects::{
    Facing, MapObjects, MapSignal, OBJECTS_FORMAT, ObjectKind, ObjectLimits, RoadObject,
    SignalController, SignalKind, SignalReference, TurnRelation, read_objects,
};
pub use surface::{RoadSurface, SurfaceLimits};

/// Bounds on what an untrusted map may make the importer allocate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportLimits {
    pub max_bytes: usize,
    /// XML nodes, including text and comments.
    pub max_nodes: u32,
    /// Attributes of all elements together. One element may have at most 64,
    /// and a document at most 64 namespace declarations.
    pub max_attributes: usize,
}

impl Default for ImportLimits {
    fn default() -> Self {
        Self {
            max_bytes: 64 << 20,
            max_nodes: 4_000_000,
            max_attributes: 8_000_000,
        }
    }
}
