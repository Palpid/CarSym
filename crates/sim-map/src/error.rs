use crate::LaneId;

/// Why a map was rejected or a query refused.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MapError {
    #[error("map exceeds the {what} limit of {limit}")]
    TooLarge { what: &'static str, limit: usize },
    #[error("malformed XML: {0}")]
    Xml(String),
    #[error("not an OpenDRIVE document")]
    NotOpenDrive,
    /// Valid OpenDRIVE that this importer refuses rather than approximate.
    #[error("unsupported OpenDRIVE feature in {context}: {feature}")]
    Unsupported {
        feature: &'static str,
        context: String,
    },
    #[error("invalid OpenDRIVE in {context}: {reason}")]
    Invalid { context: String, reason: String },
    #[error("{context} refers to missing {target}")]
    DanglingReference { context: String, target: String },
    #[error("unknown drivable lane {0}")]
    UnknownLane(LaneId),
    #[error("s = {s} is outside lane {lane}")]
    OutOfRange { lane: LaneId, s: f64 },
    #[error("sample spacing must be a finite number of metres greater than zero, got {0}")]
    InvalidSpacing(f64),
}
