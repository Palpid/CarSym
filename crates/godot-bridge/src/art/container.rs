//! Reader of the `.carsymart` container: an uncompressed POSIX ustar archive
//! (`docs/ART_PACKAGE.md`, "Container"). Only the index is kept in memory; the
//! bytes of an entry are read on demand, so a 700 MB package costs a few
//! hundred kilobytes until something is asked for.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};

use super::error::ArtError;

pub const MANIFEST: &str = "MANIFEST.json";
const BLOCK: u64 = 512;

/// Bounds for reading a package (the same numbers as the writer's reader).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 20_000,
            max_entry_bytes: 128 << 20,
            max_total_bytes: 2 << 30,
        }
    }
}

/// Where the bytes of one entry are in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub offset: u64,
    pub size: u64,
}

/// A valid entry name: one optional `textures/` or `meshes/` prefix, then
/// `[A-Za-z0-9._-]` not starting with a dot, fewer than 100 bytes. A name is
/// never used as a file-system path.
pub fn valid_name(name: &str) -> bool {
    let leaf = name
        .strip_prefix("textures/")
        .or_else(|| name.strip_prefix("meshes/"))
        .unwrap_or(name);
    !leaf.is_empty()
        && name.len() < 100
        && !leaf.starts_with('.')
        && leaf
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn checksum(header: &[u8]) -> u64 {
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

fn octal(field: &[u8]) -> Option<u64> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    let text = std::str::from_utf8(&field[..end]).ok()?;
    u64::from_str_radix(text.trim(), 8).ok()
}

pub struct Container<R> {
    reader: R,
    entries: BTreeMap<String, Entry>,
    limits: Limits,
}

impl<R: Read + Seek> Container<R> {
    /// Scans the headers; reads no entry data.
    pub fn open(mut reader: R, limits: Limits) -> Result<Self, ArtError> {
        let length = reader.seek(SeekFrom::End(0))?;
        let mut position = 0u64;
        let mut total = 0u64;
        let mut entries = BTreeMap::new();
        let mut header = [0u8; BLOCK as usize];
        loop {
            if position + BLOCK > length {
                return Err(ArtError::Container(
                    "it ends without the end-of-archive blocks",
                ));
            }
            reader.seek(SeekFrom::Start(position))?;
            reader.read_exact(&mut header)?;
            position += BLOCK;
            if header.iter().all(|&b| b == 0) {
                // The second zero block, and nothing after it.
                if length != position + BLOCK {
                    return Err(ArtError::Container("unexpected data at the end"));
                }
                reader.read_exact(&mut header)?;
                if header.iter().any(|&b| b != 0) {
                    return Err(ArtError::Container("unexpected data at the end"));
                }
                break;
            }
            if &header[257..262] != b"ustar" {
                return Err(ArtError::Container("not a ustar archive"));
            }
            if octal(&header[148..156]) != Some(checksum(&header)) {
                return Err(ArtError::Container("a header checksum is wrong"));
            }
            let end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
            let name = String::from_utf8_lossy(&header[..end]).into_owned();
            let bad = |reason| ArtError::Entry {
                name: name.clone(),
                reason,
            };
            if header[345..500].iter().any(|&b| b != 0) || !valid_name(&name) {
                return Err(bad("is not a valid name"));
            }
            if !matches!(header[156], b'0' | 0) {
                return Err(bad("is not a regular file"));
            }
            let size = octal(&header[124..136]).ok_or_else(|| bad("has a bad size"))?;
            if size > limits.max_entry_bytes {
                return Err(ArtError::Limit("an entry is too large"));
            }
            total = total.saturating_add(size);
            if total > limits.max_total_bytes {
                return Err(ArtError::Limit("the package is too large"));
            }
            if entries.len() >= limits.max_entries {
                return Err(ArtError::Limit("too many entries"));
            }
            let padded = size.div_ceil(BLOCK) * BLOCK;
            if position
                .checked_add(padded)
                .is_none_or(|end| end + 2 * BLOCK > length)
            {
                return Err(ArtError::Container("an entry is cut short"));
            }
            if entries
                .insert(
                    name.clone(),
                    Entry {
                        offset: position,
                        size,
                    },
                )
                .is_some()
            {
                return Err(bad("appears twice"));
            }
            position += padded;
        }
        if !entries.contains_key(MANIFEST) {
            return Err(ArtError::Missing(MANIFEST.to_string()));
        }
        Ok(Self {
            reader,
            entries,
            limits,
        })
    }

    pub fn entry(&self, name: &str) -> Option<Entry> {
        self.entries.get(name).copied()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes of one entry (bounded by `max_entry_bytes`, already checked).
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, ArtError> {
        let entry = self
            .entry(name)
            .ok_or_else(|| ArtError::Missing(name.to_string()))?;
        debug_assert!(entry.size <= self.limits.max_entry_bytes);
        self.reader.seek(SeekFrom::Start(entry.offset))?;
        let mut bytes = vec![0u8; entry.size as usize];
        self.reader.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}
