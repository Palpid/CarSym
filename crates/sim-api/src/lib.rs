//! The application layer: the one place that turns requests into simulation work.
//!
//! Every interface (command line, MCP, and later the GUI bridge) sends the same
//! [`Request`]s to an [`Api`] and receives the same [`Response`]s and
//! [`ApiError`]s. Interfaces only move bytes and present them.
//!
//! [`OPERATIONS`] is the list of what is implemented, with the JSON Schema of
//! each input and output.

mod api;
mod catalogue;
mod contract;
mod diagnostics;
mod error;
mod files;
mod limits;
mod map;
mod maps;
mod operations;
mod replay;
mod scenario;
mod session;
mod strict;

pub use api::{Api, Reply};
pub use contract::*;
pub use error::{ApiError, ErrorCode};
pub use files::{FileAccess, RootDir};
pub use limits::Limits;
pub use operations::{OPERATIONS, Operation, Request, Response};
pub use replay::RecordingStore;
pub use session::{DEFAULT_VEHICLE, vehicle, vehicle_spec};
pub use sim_assets::{Bounds, FileEntry, Manifest, MapStore, SpawnPoint};
// The core types that appear in the contract, so that an interface needs no
// other dependency to read a response.
pub use sim_core::{
    Control, EntityId, EntitySnapshot, Event, Orientation, Pose, SurfaceKind, SurfacePatch,
    Velocity, WorldSnapshot,
};
pub use sim_physics::{BoxObstacle, VehicleSpec};
pub use sim_replay::{
    Digest, Divergence, DivergenceKind, EXTENSION as RECORDING_EXTENSION, RecordedCommand,
    RecordedMap, Recording,
};

/// Version of the road surface that get_road_surface returns.
pub const SURFACE_VERSION: u32 = 1;

/// Version of the request, response and scenario contract.
pub const API_VERSION: u32 = 1;
