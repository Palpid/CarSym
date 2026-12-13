//! Typed errors of the art-package reader. Nothing here panics on bad input.

#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    #[error("cannot read the package: {0}")]
    Io(#[from] std::io::Error),
    #[error("the archive is damaged: {0}")]
    Container(&'static str),
    #[error("entry `{name}`: {reason}")]
    Entry { name: String, reason: &'static str },
    #[error("limit exceeded: {0}")]
    Limit(&'static str),
    #[error("`{0}` is not in the package")]
    Missing(String),
    #[error("`{0}` does not match the hash in MANIFEST.json")]
    Hash(String),
    #[error(
        "package format version {found} is not supported (this reader reads version {expected}); extract the package again"
    )]
    Version { found: i64, expected: i64 },
    #[error("`{entry}` is not valid: {message}")]
    Json { entry: String, message: String },
    #[error("mesh `{id}`: {reason}")]
    Blob { id: String, reason: &'static str },
    #[error("the package is inconsistent: {0}")]
    Inconsistent(String),
    #[error("unknown {kind} `{id}`")]
    Unknown { kind: &'static str, id: String },
}
