//! The recording and what makes one acceptable. A recording file is untrusted:
//! everything that decides how much work a replay does is checked first.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sim_core::{BoxObstacle, EntityId, Pose, WorldSnapshot};

use crate::{APP_VERSION, CHECKPOINT_INTERVAL, FORMAT, ReplayError, VERSION, platform};

/// Longest name kept in a recording, in bytes.
const MAX_NAME_BYTES: usize = 64;
/// Longest part of a parser's message repeated to the caller.
const MAX_MESSAGE: usize = 200;
const MAX_INTERVAL: u32 = 3_600;

/// Bounds on what a recording may make a process hold or simulate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordingLimits {
    pub max_bytes: usize,
    pub max_ticks: u32,
    pub max_commands: usize,
    /// Vehicles alive at once.
    pub max_actors: usize,
    pub max_obstacles: usize,
    /// Vehicles alive summed over every step: the work of replaying.
    pub max_actor_ticks: u64,
}

/// The map of a recorded world, identified by content.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedMap {
    pub id: String,
    pub version: String,
    /// Of the package file, lowercase hexadecimal.
    pub sha256: String,
}

/// How the recorded world was made.
#[derive(Debug, Clone, PartialEq)]
pub struct Setup {
    pub seed: u64,
    pub timestep_seconds: f64,
    pub vehicle: String,
    pub map: Option<RecordedMap>,
    /// Those added by the request; the map brings its own.
    pub obstacles: Vec<BoxObstacle>,
}

/// An input to the world, with the number of completed steps when it took
/// effect.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordedCommand {
    Spawn {
        tick: u64,
        pose: Pose,
    },
    Destroy {
        tick: u64,
        actor_id: EntityId,
    },
    /// The controls of a vehicle from the step that starts at `tick` on;
    /// recorded only when they change.
    Input {
        tick: u64,
        actor_id: EntityId,
        throttle: f64,
        brake: f64,
        steer: f64,
        gear: i8,
    },
}

impl RecordedCommand {
    pub fn tick(&self) -> u64 {
        match *self {
            Self::Spawn { tick, .. } | Self::Destroy { tick, .. } | Self::Input { tick, .. } => {
                tick
            }
        }
    }
}

/// SHA-256, in hexadecimal, of the observable state of a world and of every
/// event of its steps so far.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Digest {
    pub state: String,
    pub events: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub tick: u64,
    pub state: String,
    pub events: String,
}

/// A recording file.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    pub format: String,
    pub version: u32,
    pub app_version: String,
    pub platform: String,
    pub seed: u64,
    pub timestep_seconds: f64,
    pub vehicle: String,
    #[serde(default)]
    pub map: Option<RecordedMap>,
    #[serde(default)]
    pub obstacles: Vec<BoxObstacle>,
    /// Steps recorded.
    pub ticks: u64,
    /// The run went on after the recording reached its limit.
    pub truncated: bool,
    pub checkpoint_interval: u32,
    /// Ordered by tick.
    pub commands: Vec<RecordedCommand>,
    /// One every `checkpoint_interval` ticks.
    pub checkpoints: Vec<Checkpoint>,
    /// After the last step and the commands that followed it.
    pub end: Digest,
}

impl Recording {
    /// Reads and checks a recording file.
    pub fn parse(text: &str, limits: &RecordingLimits) -> Result<Self, ReplayError> {
        if text.len() > limits.max_bytes {
            return Err(ReplayError::Limit {
                what: "bytes in a recording",
                limit: limits.max_bytes,
            });
        }
        // Its own pass for the version, which decides how the rest is read.
        #[derive(Deserialize)]
        struct Header {
            format: String,
            version: u32,
        }
        let header: Header = serde_json::from_str(text).map_err(invalid_json)?;
        check_format(&header.format, header.version)?;
        let recording: Self = serde_json::from_str(text).map_err(invalid_json)?;
        recording.check(limits)?;
        Ok(recording)
    }

    /// Whether this build may replay it, and within bounds.
    pub fn check(&self, limits: &RecordingLimits) -> Result<(), ReplayError> {
        check_format(&self.format, self.version)?;
        if self.app_version != APP_VERSION || self.platform != platform() {
            return Err(ReplayError::Unsupported(format!(
                "it was made by another build or platform; this is version {APP_VERSION} on {}",
                platform()
            )));
        }
        let limit = |what, limit| Err(ReplayError::Limit { what, limit });
        let invalid = |reason: &str| Err(ReplayError::Invalid(reason.to_string()));
        if self.ticks > u64::from(limits.max_ticks) {
            return limit("ticks", limits.max_ticks as usize);
        }
        if self.commands.len() > limits.max_commands {
            return limit("commands", limits.max_commands);
        }
        if self.obstacles.len() > limits.max_obstacles {
            return limit("obstacles", limits.max_obstacles);
        }
        let map = self.map.iter().flat_map(|m| [&m.id, &m.version]);
        if map
            .chain([&self.vehicle])
            .any(|name| name.len() > MAX_NAME_BYTES)
        {
            return invalid("a name is too long");
        }
        self.check_commands(limits)?;
        self.check_digests()
    }

    /// Commands are checked as the world would take them: ids are handed out
    /// in order of spawning, and only a living vehicle can be removed or
    /// driven. That makes the count of living vehicles, and so the work of the
    /// replay, exact.
    fn check_commands(&self, limits: &RecordingLimits) -> Result<(), ReplayError> {
        let invalid = |reason: &str| Err(ReplayError::Invalid(reason.to_string()));
        let (mut previous, mut next_id) = (0, 1_u64);
        let mut alive = BTreeSet::new();
        let mut work = 0_u64;
        for command in &self.commands {
            let tick = command.tick();
            if tick < previous {
                return invalid("commands are not ordered by tick");
            }
            // Vehicles alive since the last command run for the steps between.
            work = work.saturating_add(
                alive.len() as u64 * (tick.min(self.ticks) - previous.min(self.ticks)),
            );
            previous = tick;
            match *command {
                RecordedCommand::Spawn { .. } => {
                    alive.insert(next_id);
                    next_id += 1;
                }
                RecordedCommand::Destroy { actor_id, .. } => {
                    if !alive.remove(&actor_id.0) {
                        return invalid("a command names a vehicle that is not there");
                    }
                }
                RecordedCommand::Input { .. } if tick >= self.ticks => {
                    return invalid("an input never applies");
                }
                RecordedCommand::Input { actor_id, .. } => {
                    if !alive.contains(&actor_id.0) {
                        return invalid("a command names a vehicle that is not there");
                    }
                }
            }
            if alive.len() > limits.max_actors {
                return Err(ReplayError::Limit {
                    what: "actors",
                    limit: limits.max_actors,
                });
            }
        }
        if previous > self.ticks {
            return invalid("a command lies beyond the last tick");
        }
        work = work.saturating_add(alive.len() as u64 * (self.ticks - previous));
        if work > limits.max_actor_ticks {
            return Err(ReplayError::Limit {
                what: "vehicle-steps in a replay",
                limit: usize::try_from(limits.max_actor_ticks).unwrap_or(usize::MAX),
            });
        }
        Ok(())
    }

    /// Every checkpoint must be there, so that none can be skipped.
    fn check_digests(&self) -> Result<(), ReplayError> {
        let invalid = |reason: &str| Err(ReplayError::Invalid(reason.to_string()));
        let interval = u64::from(self.checkpoint_interval);
        if !(1..=u64::from(MAX_INTERVAL)).contains(&interval) {
            return invalid("`checkpoint_interval` is out of range");
        }
        // The interval is the one that recordings are made with, so that a
        // file cannot pick one long enough to need no checkpoint at all.
        if interval != u64::from(CHECKPOINT_INTERVAL) {
            return invalid("`checkpoint_interval` is not the one of this build");
        }
        let expected = self.ticks / interval;
        let regular = self.checkpoints.len() as u64 == expected
            && (1..)
                .zip(&self.checkpoints)
                .all(|(n, checkpoint)| checkpoint.tick == n * interval);
        if !regular {
            return invalid("checkpoints are missing or out of place");
        }
        let hex = |text: &String| {
            text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        let digests = self
            .checkpoints
            .iter()
            .flat_map(|c| [&c.state, &c.events])
            .chain([&self.end.state, &self.end.events])
            .chain(self.map.iter().map(|m| &m.sha256));
        if !digests.into_iter().all(hex) {
            return invalid("a hash is not 64 lowercase hexadecimal digits");
        }
        Ok(())
    }
}

fn check_format(format: &str, version: u32) -> Result<(), ReplayError> {
    if format != FORMAT {
        return Err(ReplayError::Invalid("not a recording".to_string()));
    }
    if version != VERSION {
        return Err(ReplayError::Unsupported(format!(
            "format version {version} is not {VERSION}"
        )));
    }
    Ok(())
}

/// A parser's message can quote the file, so it is cut short.
fn invalid_json(error: serde_json::Error) -> ReplayError {
    let message = error.to_string();
    ReplayError::Invalid(message.chars().take(MAX_MESSAGE).collect())
}

/// The running hash of the events of every step.
#[derive(Debug, Clone, Default)]
pub(crate) struct Hasher(sha2::Sha256);

impl Hasher {
    pub fn step(&mut self, snapshot: &WorldSnapshot) {
        sha2::Digest::update(&mut self.0, json(&snapshot.events));
    }

    pub fn digest(&self, snapshot: &WorldSnapshot) -> Digest {
        Digest {
            state: hex(&<sha2::Sha256 as sha2::Digest>::digest(json(snapshot))),
            events: hex(&sha2::Digest::finalize(self.0.clone())),
        }
    }
}

/// Numbers are written with the shortest text that gives back the same bits, so
/// equal text means equal state.
fn json<T: Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).expect("world state always serializes")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
