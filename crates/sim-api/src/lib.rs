//! The application layer: the one place that turns requests into simulation work.
//!
//! Every interface (command line, MCP, and later the GUI bridge) sends the same
//! [`Request`]s to an [`Api`] and receives the same [`Response`]s and
//! [`ApiError`]s. Interfaces only move bytes and present them.
//!
//! [`OPERATIONS`] is the list of what is implemented, with the JSON Schema of
//! each input and output.

mod api;
mod contract;
mod diagnostics;
mod error;
mod files;
mod limits;
mod map;
mod operations;
mod scenario;
mod session;

pub use api::{Api, Reply};
pub use contract::*;
pub use error::{ApiError, ErrorCode};
pub use files::{FileAccess, RootDir};
pub use limits::Limits;
pub use operations::{OPERATIONS, Operation, Request, Response};

/// Version of the request, response and scenario contract.
pub const API_VERSION: u32 = 1;
