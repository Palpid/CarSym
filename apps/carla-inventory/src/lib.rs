//! Streams a CARLA content tarball (`.tar.gz`) once and builds a deterministic
//! inventory: path, size, SHA-256, extension, category and third-party hints
//! for every regular file.
//!
//! The tarball is never extracted: each entry is hashed while it is read and
//! discarded. The hints are path heuristics for a human reviewer, never legal
//! findings. Offline tool, no network code.

mod classify;
mod summary;
mod tar;

use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

use serde::Serialize;
use sha2::{Digest, Sha256};

pub use classify::{category_of, hints_of, kind_of};
pub use summary::summary_markdown;
pub use tar::{TarEntry, TarEntryKind, TarError, TarReader};

/// Format version of `inventory.json`.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum InventoryError {
    #[error("cannot read the archive: {0}")]
    Io(#[from] io::Error),
    #[error("bad tar archive: {0}")]
    Tar(#[from] TarError),
    #[error("cannot write the inventory: {0}")]
    Json(#[from] serde_json::Error),
    #[error("gzip failed: {0}")]
    Gzip(String),
}

/// One regular file of the tarball.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileRecord {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    /// Lower-case extension without the dot, or an empty string.
    pub extension: String,
    /// Domain derived from the directory (maps, vehicles, buildings, ...).
    pub category: &'static str,
    /// Asset class derived from the file name and extension (static_mesh,
    /// texture, material, blueprint, ...).
    pub kind: &'static str,
    /// Sorted third-party hints; heuristics only.
    pub hints: Vec<&'static str>,
}

/// The whole inventory plus facts about the compressed stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Inventory {
    pub schema_version: u32,
    pub tarball_sha256: String,
    pub tarball_size: u64,
    /// Directories, links and other non-regular entries (not listed in `files`).
    pub other_entries: u64,
    /// Sorted by path.
    pub files: Vec<FileRecord>,
}

pub fn sha256_hex(digest: impl AsRef<[u8]>) -> String {
    use std::fmt::Write as _;
    digest
        .as_ref()
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Inventories an uncompressed tar stream, hashing every regular file while it is
/// read. Memory is bounded by the number of entries, not their size.
pub fn inventory_tar<R: Read>(source: R) -> Result<(Vec<FileRecord>, u64), InventoryError> {
    inventory_entries(&mut TarReader::new(source))
}

fn inventory_entries<R: Read>(
    reader: &mut TarReader<R>,
) -> Result<(Vec<FileRecord>, u64), InventoryError> {
    let mut files = Vec::new();
    let mut other_entries = 0u64;
    let mut buffer = vec![0u8; 1 << 20];
    while let Some(entry) = reader.next_entry()? {
        if entry.kind != TarEntryKind::File {
            other_entries += 1;
            reader.skip_data()?;
            continue;
        }
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        loop {
            let n = reader.read_data(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            size += n as u64;
        }
        let path = entry.path;
        files.push(FileRecord {
            extension: extension_of(&path),
            category: category_of(&path),
            kind: kind_of(&path),
            hints: hints_of(&path),
            sha256: sha256_hex(hasher.finalize()),
            size,
            path,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((files, other_entries))
}

/// Reads a `.tar.gz` stream once: the compressed bytes are hashed and fed to
/// `gzip -dc` (the system `gzip`; this tool is Linux only), and `visit` gets the
/// tar reader over its output. Returns what `visit` returned, the SHA-256 and the
/// size of the compressed stream. Nothing is written to disk by this function.
pub fn with_tar_gz<R, T, F>(mut source: R, visit: F) -> Result<(T, String, u64), InventoryError>
where
    R: Read + Send,
    T: Send,
    F: FnOnce(&mut TarReader<&mut std::process::ChildStdout>) -> T + Send,
{
    let mut child = Command::new("gzip")
        .arg("-dc")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let (feeder, parsed, errors) = std::thread::scope(|scope| {
        let feeder = scope.spawn(move || -> io::Result<(String, u64)> {
            let mut hasher = Sha256::new();
            let mut total = 0u64;
            let mut buffer = vec![0u8; 1 << 20];
            loop {
                let n = source.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buffer[..n]);
                total += n as u64;
                // gzip may exit early on a corrupt stream; keep hashing what is left.
                if stdin.write_all(&buffer[..n]).is_err() {
                    io::copy(&mut source, &mut io::sink())?;
                    break;
                }
            }
            drop(stdin);
            Ok((sha256_hex(hasher.finalize()), total))
        });
        let errors = scope.spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        let mut stdout = stdout;
        let parsed = visit(&mut TarReader::new(&mut stdout));
        // Drain what the tar reader left (padding after the end marker) so gzip can finish.
        let _ = io::copy(&mut stdout, &mut io::sink());
        (
            feeder.join().expect("feeder thread"),
            parsed,
            errors.join().expect("stderr thread"),
        )
    });
    let status = child.wait()?;
    let (tarball_sha256, tarball_size) = feeder?;
    if !status.success() {
        return Err(InventoryError::Gzip(format!("{status}: {}", errors.trim())));
    }
    Ok((parsed, tarball_sha256, tarball_size))
}

/// Inventories a `.tar.gz` stream once (see [`with_tar_gz`]).
// The closure is needed: a function item would fix the lifetime of the reader.
#[allow(clippy::redundant_closure)]
pub fn inventory<R: Read + Send>(source: R) -> Result<Inventory, InventoryError> {
    let (parsed, tarball_sha256, tarball_size) =
        with_tar_gz(source, |reader| inventory_entries(reader))?;
    let (files, other_entries) = parsed?;
    Ok(Inventory {
        schema_version: SCHEMA_VERSION,
        tarball_sha256,
        tarball_size,
        other_entries,
        files,
    })
}

fn extension_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

impl Inventory {
    /// Deterministic JSON: one file record per line, files sorted by path.
    pub fn write_json<W: Write>(&self, mut out: W) -> Result<(), InventoryError> {
        writeln!(out, "{{")?;
        writeln!(out, "  \"schema_version\": {},", self.schema_version)?;
        writeln!(out, "  \"tarball_sha256\": \"{}\",", self.tarball_sha256)?;
        writeln!(out, "  \"tarball_size\": {},", self.tarball_size)?;
        writeln!(out, "  \"other_entries\": {},", self.other_entries)?;
        writeln!(out, "  \"files\": [")?;
        for (index, file) in self.files.iter().enumerate() {
            let comma = if index + 1 == self.files.len() {
                ""
            } else {
                ","
            };
            writeln!(out, "    {}{comma}", serde_json::to_string(file)?)?;
        }
        writeln!(out, "  ]\n}}")?;
        Ok(())
    }
}
