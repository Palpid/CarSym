//! Deterministic record and replay (gauntlet G08).
//!
//! A recording holds the inputs of a run, not its states: how the world was
//! made, which map by content, and every command with the tick it took effect
//! on, plus hashes of the state and of the events at regular ticks and at the
//! end. Replaying feeds the same inputs to a new world and compares the hashes.
//!
//! It holds for one build on one platform: floating point results are not
//! claimed to agree across either, so a recording of another is refused.

mod error;
mod format;
mod player;
mod recorder;

pub use error::ReplayError;
pub use format::{
    Checkpoint, Digest, RecordedCommand, RecordedMap, Recording, RecordingLimits, Setup,
};
pub use player::{Divergence, DivergenceKind, Player};
pub use recorder::Recorder;

/// What the `format` member of a recording says.
pub const FORMAT: &str = "carsym-recording";
/// Version of the file format.
pub const VERSION: u32 = 1;
/// File name extension of a recording.
pub const EXTENSION: &str = "carsymrec";
/// Ticks between two checkpoints of a new recording: one second at 60 Hz.
pub const CHECKPOINT_INTERVAL: u32 = 60;

/// The build that records, and the only one that replays what it recorded.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Operating system and processor architecture of this build.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}
