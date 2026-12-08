//! The only way the application layer opens a file.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use crate::{ApiError, ErrorCode};

/// Which files a caller may name in a request.
#[derive(Debug, Clone)]
pub enum FileAccess {
    /// No file at all; only inline content.
    Disabled,
    /// Any file the process can read, for a user at their own shell.
    Unrestricted,
    /// Only regular files inside one directory.
    Root(RootDir),
}

/// A canonical directory, built by [`FileAccess::root`].
#[derive(Debug, Clone)]
pub struct RootDir(PathBuf);

impl FileAccess {
    pub fn root(directory: &Path) -> Result<Self, ApiError> {
        let root = directory
            .canonicalize()
            .map_err(|error| io_error(&directory.display().to_string(), &error))?;
        if !root.is_dir() {
            return Err(ApiError::new(
                ErrorCode::PathNotAllowed,
                format!("{} is not a directory", directory.display()),
            ));
        }
        Ok(Self::Root(RootDir(root)))
    }

    /// Reads at most `max_bytes` of UTF-8 from `path`, which is relative to the
    /// directory of `sibling` when one is given.
    pub(crate) fn read(
        &self,
        path: &str,
        sibling: Option<&str>,
        max_bytes: usize,
    ) -> Result<String, ApiError> {
        let directory = sibling
            .and_then(|s| Path::new(s).parent())
            .unwrap_or(Path::new(""));
        let resolved = match self {
            Self::Disabled => {
                return Err(ApiError::new(
                    ErrorCode::FileAccessDisabled,
                    "this server was started without a file root",
                )
                .with_hint("send the content inline, or configure a root directory"));
            }
            Self::Unrestricted => directory.join(path),
            Self::Root(RootDir(root)) => confine(root, directory, path)?,
        };
        let file = File::open(resolved).map_err(|error| io_error(path, &error))?;
        let mut bytes = Vec::new();
        file.take(max_bytes as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| io_error(path, &error))?;
        if bytes.len() > max_bytes {
            return Err(ApiError::limit("bytes in a file", max_bytes));
        }
        String::from_utf8(bytes).map_err(|_| {
            ApiError::new(
                ErrorCode::InvalidArgument,
                format!("{path} is not UTF-8 text"),
            )
        })
    }
}

/// The canonical file named by `path` inside `root`, or a refusal. Messages
/// quote only what the caller sent.
fn confine(root: &Path, directory: &Path, path: &str) -> Result<PathBuf, ApiError> {
    let refuse = |why: &str| {
        ApiError::new(ErrorCode::PathNotAllowed, format!("`{path}` {why}"))
            .with_hint("name a file by a path relative to the configured root")
    };
    if path.is_empty() || !Path::new(path).is_relative() {
        return Err(refuse("is not a relative path"));
    }
    // Refuse climbing out before touching the file system.
    let mut relative = PathBuf::new();
    for component in directory.join(path).components() {
        match component {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => {}
            Component::ParentDir if relative.pop() => {}
            _ => return Err(refuse("leaves the root directory")),
        }
    }
    // Resolving symlinks and checking again catches links that point outside.
    let resolved = root
        .join(relative)
        .canonicalize()
        .map_err(|error| io_error(path, &error))?;
    if !resolved.starts_with(root) {
        return Err(refuse("leaves the root directory"));
    }
    // Opening a pipe or a device could block or never end.
    if !resolved.is_file() {
        return Err(refuse("is not a regular file"));
    }
    Ok(resolved)
}

fn io_error(path: &str, error: &std::io::Error) -> ApiError {
    let code = match error.kind() {
        ErrorKind::NotFound => ErrorCode::FileNotFound,
        _ => ErrorCode::IoError,
    };
    ApiError::new(code, format!("cannot read `{path}`: {}", error.kind()))
}
