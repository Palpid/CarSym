use sim_map::MapError;

/// Why a package was refused or a map could not be provided.
#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    /// Not a readable archive: damaged, truncated or of another format.
    #[error("not a map package: {0}")]
    Archive(String),
    /// A file that a package may not hold, or lacks.
    #[error("package entry `{name}` {reason}")]
    Entry { name: String, reason: &'static str },
    #[error("invalid manifest: {0}")]
    Manifest(String),
    #[error("invalid vehicle catalogue: {0}")]
    Catalogue(String),
    /// A package for another version of the format or of the application.
    #[error("unsupported package: {0}")]
    Unsupported(String),
    #[error("`{path}` does not match its size and SHA-256 in the manifest")]
    Hash { path: String },
    #[error("the package exceeds the limit of {limit} {what}")]
    Limit { what: &'static str, limit: usize },
    #[error(transparent)]
    Map(#[from] MapError),
    #[error("no map `{0}` is installed")]
    NotFound(String),
    #[error("`{0}` is an included map and cannot be replaced")]
    Reserved(String),
    #[error("there is no user data directory to install maps in")]
    NoDataDirectory,
    /// The message does not name directories of this machine.
    #[error("cannot {action}: {kind}")]
    Io {
        action: &'static str,
        kind: std::io::ErrorKind,
    },
}
