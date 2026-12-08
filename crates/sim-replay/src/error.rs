/// Why a recording was refused or could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplayError {
    #[error("invalid recording: {0}")]
    Invalid(String),
    /// A recording of another format version, build or platform.
    #[error("unsupported recording: {0}")]
    Unsupported(String),
    #[error("the recording exceeds the limit of {limit} {what}")]
    Limit { what: &'static str, limit: usize },
}
