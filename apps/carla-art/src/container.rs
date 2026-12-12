//! The `.carsymart` container: an uncompressed POSIX ustar archive, the same
//! family as the `.carsymmap` of `sim-assets` (that crate's reader accepts only
//! the five fixed names of a map package, so this one is separate).
//!
//! Deterministic: entries sorted by name, `MANIFEST.json` last, fixed mode,
//! owner and time, no extra headers. Nothing is compressed, so nothing expands,
//! and a name is never used as a path: the reader accepts only names made of
//! `[a-z0-9._-]` with at most one `textures/` or `meshes/` prefix.

use std::collections::BTreeMap;
use std::io::Read;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContainerError {
    #[error("the archive is damaged: {0}")]
    Damaged(&'static str),
    #[error("entry `{0}`: {1}")]
    Entry(String, &'static str),
    #[error("limit exceeded: {0}")]
    Limit(&'static str),
}

pub const MANIFEST: &str = "MANIFEST.json";
const BLOCK: usize = 512;

/// Bounds for reading an art package.
#[derive(Debug, Clone, Copy)]
pub struct ReadLimits {
    pub max_entries: usize,
    pub max_entry_bytes: usize,
    pub max_total_bytes: usize,
}

impl Default for ReadLimits {
    fn default() -> Self {
        Self {
            max_entries: 20_000,
            max_entry_bytes: 128 << 20,
            max_total_bytes: 2 << 30,
        }
    }
}

/// A valid entry name: one optional `textures/` or `meshes/` prefix, then
/// `[A-Za-z0-9._-]` not starting with a dot, at most 99 bytes.
pub fn valid_name(name: &str) -> bool {
    let leaf = name
        .strip_prefix("textures/")
        .or_else(|| name.strip_prefix("meshes/"))
        .unwrap_or(name);
    !leaf.is_empty()
        && name.len() < 100
        && !leaf.starts_with('.')
        && leaf.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'.' | b'_' | b'-')
                || b.is_ascii_uppercase()
        })
}

fn checksum(header: &[u8; BLOCK]) -> u64 {
    header
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                32
            } else {
                u64::from(b)
            }
        })
        .sum()
}

/// Where an entry's bytes come from.
#[derive(Debug, Clone)]
pub enum Source {
    Bytes(Vec<u8>),
    File(std::path::PathBuf),
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error(transparent)]
    Container(#[from] ContainerError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

fn header(name: &str, len: u64) -> [u8; BLOCK] {
    let mut header = [0u8; BLOCK];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{len:011o}\0").as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[156] = b'0';
    header[257..265].copy_from_slice(b"ustar\x0000");
    let sum = checksum(&header);
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    header
}

fn pad<W: std::io::Write>(out: &mut W, len: u64) -> std::io::Result<()> {
    let rest = (BLOCK as u64 - len % BLOCK as u64) % BLOCK as u64;
    out.write_all(&vec![0u8; rest as usize])
}

/// Streams the archive: `files` in name order, then `manifest` as the last entry.
pub fn write_to<W: std::io::Write>(
    out: &mut W,
    files: &BTreeMap<String, Source>,
    manifest: &[u8],
) -> Result<(), WriteError> {
    let manifest_source = Source::Bytes(manifest.to_vec());
    let all = files
        .iter()
        .map(|(n, s)| (n.as_str(), s))
        .chain(std::iter::once((MANIFEST, &manifest_source)));
    for (name, source) in all {
        if !valid_name(name) {
            return Err(ContainerError::Entry(name.to_string(), "is not a valid name").into());
        }
        let len = match source {
            Source::Bytes(bytes) => bytes.len() as u64,
            Source::File(path) => std::fs::metadata(path)?.len(),
        };
        out.write_all(&header(name, len))?;
        match source {
            Source::Bytes(bytes) => out.write_all(bytes)?,
            Source::File(path) => {
                let copied = std::io::copy(&mut std::fs::File::open(path)?.take(len), out)?;
                if copied != len {
                    return Err(
                        ContainerError::Entry(name.to_string(), "changed while writing").into(),
                    );
                }
            }
        }
        pad(out, len)?;
    }
    out.write_all(&[0u8; 2 * BLOCK])?;
    Ok(())
}

/// The archive in memory, from byte entries only.
pub fn write(
    files: &BTreeMap<String, Vec<u8>>,
    manifest: &[u8],
) -> Result<Vec<u8>, ContainerError> {
    let sources: BTreeMap<String, Source> = files
        .iter()
        .map(|(n, d)| (n.clone(), Source::Bytes(d.clone())))
        .collect();
    let mut out = Vec::new();
    match write_to(&mut out, &sources, manifest) {
        Ok(()) => Ok(out),
        Err(WriteError::Container(error)) => Err(error),
        Err(WriteError::Io(_)) => Err(ContainerError::Damaged("write failed")),
    }
}

fn octal(field: &[u8]) -> Option<u64> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    let text = std::str::from_utf8(&field[..end]).ok()?;
    u64::from_str_radix(text.trim(), 8).ok()
}

/// Reads an archive written by [`write`]: every entry by name, in order.
/// `MANIFEST.json` must be present and last.
pub fn read(bytes: &[u8], limits: &ReadLimits) -> Result<Vec<(String, Vec<u8>)>, ContainerError> {
    let damaged = ContainerError::Damaged;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut rest = bytes;
    let mut total = 0usize;
    loop {
        let (header, after) = rest
            .split_at_checked(BLOCK)
            .ok_or(damaged("it ends without the end-of-archive blocks"))?;
        if header.iter().all(|&b| b == 0) {
            if after.len() < BLOCK || after.iter().any(|&b| b != 0) {
                return Err(damaged("unexpected data at the end"));
            }
            break;
        }
        let header: &[u8; BLOCK] = header.try_into().map_err(|_| damaged("short header"))?;
        if &header[257..262] != b"ustar" {
            return Err(damaged("not a ustar archive"));
        }
        if octal(&header[148..156]) != Some(checksum(header)) {
            return Err(damaged("a header checksum is wrong"));
        }
        let end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&header[..end]).into_owned();
        if header[345..500].iter().any(|&b| b != 0) || !valid_name(&name) {
            return Err(ContainerError::Entry(name, "is not a valid name"));
        }
        if !matches!(header[156], b'0' | 0) {
            return Err(ContainerError::Entry(name, "is not a regular file"));
        }
        if octal(&header[100..108]).is_none_or(|mode| mode & 0o111 != 0) {
            return Err(ContainerError::Entry(name, "has a bad or executable mode"));
        }
        let size = octal(&header[124..136]).ok_or(damaged("a size is not octal"))?;
        let size = usize::try_from(size).map_err(|_| damaged("a size is out of range"))?;
        if size > limits.max_entry_bytes {
            return Err(ContainerError::Limit("an entry is too large"));
        }
        total = total.saturating_add(size);
        if total > limits.max_total_bytes || entries.len() >= limits.max_entries {
            return Err(ContainerError::Limit("too much data or too many entries"));
        }
        let padded = size
            .checked_next_multiple_of(BLOCK)
            .filter(|&p| p <= after.len())
            .ok_or(damaged("a file is truncated"))?;
        if entries.iter().any(|(n, _)| *n == name) {
            return Err(ContainerError::Entry(name, "appears twice"));
        }
        entries.push((name, after[..size].to_vec()));
        rest = &after[padded..];
    }
    if entries.last().is_none_or(|(n, _)| n != MANIFEST) {
        return Err(damaged("MANIFEST.json is missing or not last"));
    }
    Ok(entries)
}
