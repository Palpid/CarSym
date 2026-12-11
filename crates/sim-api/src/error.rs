use schemars::JsonSchema;
use serde::Serialize;
use sim_assets::AssetError;
use sim_core::SimError;
use sim_map::MapError;
use sim_physics::PhysicsError;
use sim_replay::ReplayError;
use sim_traffic::TrafficError;

/// Machine-readable reason for a refusal. The serialized names are part of the
/// contract and do not change within an API version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The request is not valid JSON or does not match the operation's schema.
    InvalidRequest,
    UnsupportedVersion,
    UnknownOperation,
    /// A value is well formed but out of range.
    InvalidArgument,
    UnknownSession,
    UnknownActor,
    UnknownLane,
    /// The input is for a tick the world has already passed.
    StaleInput,
    LimitExceeded,
    /// The request ran out of time; `completed_ticks` says how far it got.
    DeadlineExceeded,
    /// The vehicle would not fit at the requested spawn pose.
    InvalidSpawn,
    InvalidMap,
    /// Valid OpenDRIVE using a feature the importer does not implement.
    UnsupportedMap,
    InvalidScenario,
    /// A recording is damaged or inconsistent.
    InvalidRecording,
    /// A recording of another format version, build or platform.
    UnsupportedRecording,
    /// The installed map is not the one the recording was made on.
    RecordingMismatch,
    /// A map package is damaged, unsafe or inconsistent.
    InvalidPackage,
    /// A package of another format or application version.
    UnsupportedPackage,
    /// No included or installed map has the id.
    UnknownMap,
    UnstableTimestep,
    FileNotFound,
    PathNotAllowed,
    FileAccessDisabled,
    IoError,
    Internal,
}

/// A refused request. Session state is unchanged unless the operation says
/// otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    /// What the caller can do about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Only for `deadline_exceeded`: the steps that were run and, in a session,
    /// stay applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_ticks: Option<u32>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            completed_ticks: None,
        }
    }

    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub(crate) fn deadline(millis: u64, completed_ticks: u32) -> Self {
        Self {
            completed_ticks: Some(completed_ticks),
            ..Self::new(
                ErrorCode::DeadlineExceeded,
                format!("the request ran over {millis} ms after {completed_ticks} completed ticks"),
            )
            .with_hint("ask for fewer ticks at a time; completed ticks stay applied")
        }
    }

    pub(crate) fn limit(what: &str, limit: usize) -> Self {
        Self::new(
            ErrorCode::LimitExceeded,
            format!("the request exceeds the limit of {limit} {what}"),
        )
        .with_hint("get_capabilities reports the limits")
    }
}

impl From<SimError> for ApiError {
    fn from(error: SimError) -> Self {
        let code = match error {
            SimError::InvalidTimestep(_)
            | SimError::InvalidPose
            | SimError::InvalidInput { .. } => ErrorCode::InvalidArgument,
            SimError::UnknownEntity(_) => ErrorCode::UnknownActor,
            SimError::SpawnBelowGround { .. }
            | SimError::SpawnUnsupported { .. }
            | SimError::SpawnOverlaps { .. } => ErrorCode::InvalidSpawn,
            SimError::StaleInput { .. } => ErrorCode::StaleInput,
            SimError::InputQueueFull { .. } | SimError::EventQueueFull { .. } => {
                ErrorCode::LimitExceeded
            }
        };
        Self::new(code, error.to_string())
    }
}

impl From<PhysicsError> for ApiError {
    fn from(error: PhysicsError) -> Self {
        let api = Self::new(ErrorCode::InvalidArgument, error.to_string());
        match error {
            PhysicsError::UnstableTimestep { .. } => Self {
                code: ErrorCode::UnstableTimestep,
                ..api
            }
            .with_hint("use a shorter timestep_seconds; the default is 1/60"),
            PhysicsError::InvalidSpec { .. }
            | PhysicsError::InvalidObstacle { .. }
            | PhysicsError::InvalidSurface { .. }
            | PhysicsError::InvalidProp { .. } => api,
            PhysicsError::TooManyProps { .. } => Self {
                code: ErrorCode::LimitExceeded,
                ..api
            },
        }
    }
}

impl From<MapError> for ApiError {
    fn from(error: MapError) -> Self {
        let code = match error {
            MapError::TooLarge { .. } => ErrorCode::LimitExceeded,
            MapError::Unsupported { .. } => ErrorCode::UnsupportedMap,
            MapError::UnknownLane(_) => ErrorCode::UnknownLane,
            MapError::OutOfRange { .. } | MapError::InvalidSpacing(_) => ErrorCode::InvalidArgument,
            MapError::Xml(_)
            | MapError::NotOpenDrive
            | MapError::Invalid { .. }
            | MapError::DanglingReference { .. } => ErrorCode::InvalidMap,
        };
        Self::new(code, error.to_string())
    }
}

impl From<ReplayError> for ApiError {
    fn from(error: ReplayError) -> Self {
        let code = match error {
            ReplayError::Invalid(_) => ErrorCode::InvalidRecording,
            ReplayError::Unsupported(_) => ErrorCode::UnsupportedRecording,
            ReplayError::Limit { .. } => ErrorCode::LimitExceeded,
        };
        Self::new(code, error.to_string())
    }
}

impl From<AssetError> for ApiError {
    fn from(error: AssetError) -> Self {
        let code = match &error {
            AssetError::Archive(_)
            | AssetError::Entry { .. }
            | AssetError::Manifest(_)
            | AssetError::Catalogue(_)
            | AssetError::Hash { .. } => ErrorCode::InvalidPackage,
            AssetError::Unsupported(_) => ErrorCode::UnsupportedPackage,
            AssetError::Limit { .. } => ErrorCode::LimitExceeded,
            AssetError::Map(map) => return map.clone().into(),
            AssetError::NotFound(_) => ErrorCode::UnknownMap,
            AssetError::Reserved(_) => ErrorCode::InvalidArgument,
            AssetError::NoDataDirectory | AssetError::Io { .. } => ErrorCode::IoError,
        };
        let api = Self::new(code, error.to_string());
        match code {
            ErrorCode::UnknownMap => api.with_hint("list_maps lists the maps"),
            _ => api,
        }
    }
}

impl From<TrafficError> for ApiError {
    fn from(error: TrafficError) -> Self {
        let code = match &error {
            TrafficError::Map(map) => return map.clone().into(),
            TrafficError::TooMany { .. } => ErrorCode::LimitExceeded,
            TrafficError::UnknownLane(_) => ErrorCode::UnknownLane,
            TrafficError::InvalidTimestep
            | TrafficError::NoRoads
            | TrafficError::NoRoom { .. }
            | TrafficError::InvalidParameter(_)
            | TrafficError::InvalidPosition
            | TrafficError::Overlap
            | TrafficError::UnknownJunction(_)
            | TrafficError::NoJunctions
            | TrafficError::InvalidDemand(_) => ErrorCode::InvalidArgument,
        };
        Self::new(code, error.to_string())
    }
}
