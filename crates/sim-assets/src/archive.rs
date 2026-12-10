//! The container: an uncompressed POSIX ustar archive holding exactly the files
//! of [`FILES`], as regular, non-executable entries at the top level.
//!
//! There is no compression, so nothing expands, and no name is ever used as a
//! path: an entry is accepted only if its name is one of the expected ones.

use crate::AssetError;

pub(crate) const FILES: [&str; 3] = ["manifest.json", "map.xodr", "LICENSES"];

const BLOCK: usize = 512;
const NAME: std::ops::Range<usize> = 0..100;
const MODE: std::ops::Range<usize> = 100..108;
const SIZE: std::ops::Range<usize> = 124..136;
const CHECKSUM: std::ops::Range<usize> = 148..156;
const TYPE: usize = 156;
const MAGIC: std::ops::Range<usize> = 257..262;
const PREFIX: std::ops::Range<usize> = 345..500;

/// The contents of [`FILES`], in that order.
pub(crate) fn write(contents: [&[u8]; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in FILES.iter().zip(contents) {
        let mut header = [0u8; BLOCK];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[MODE].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        header[SIZE].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[TYPE] = b'0';
        header[257..265].copy_from_slice(b"ustar\x0000");
        let sum = checksum(&header);
        header[CHECKSUM].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&header);
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(BLOCK), 0);
    }
    out.resize(out.len() + 2 * BLOCK, 0);
    out
}

/// The contents of [`FILES`], in that order, borrowed from `bytes`.
pub(crate) fn read(bytes: &[u8]) -> Result<[&[u8]; 3], AssetError> {
    let damaged = |what: &str| AssetError::Archive(what.to_string());
    let mut found: [Option<&[u8]>; 3] = [None; 3];
    let mut rest = bytes;
    loop {
        let (header, after) = rest
            .split_at_checked(BLOCK)
            .ok_or_else(|| damaged("it ends without the end-of-archive blocks"))?;
        if header.iter().all(|&b| b == 0) {
            // The second end block and any record padding.
            if after.len() < BLOCK || after.iter().any(|&b| b != 0) {
                return Err(damaged("unexpected data at the end"));
            }
            break;
        }
        if &header[MAGIC] != b"ustar" {
            return Err(damaged("not a ustar archive"));
        }
        if octal(&header[CHECKSUM]) != Some(checksum(header)) {
            return Err(damaged("a header checksum is wrong"));
        }
        let name = text(&header[NAME]);
        let refuse = |reason| AssetError::Entry {
            name: name.clone(),
            reason,
        };
        if header[PREFIX].iter().any(|&b| b != 0) || name.contains(['/', '\\']) {
            return Err(refuse("is a path; entries are plain file names"));
        }
        if name.starts_with('.') {
            return Err(refuse("is a hidden or relative name"));
        }
        if !matches!(header[TYPE], b'0' | 0) {
            return Err(refuse("is not a regular file"));
        }
        let mode = octal(&header[MODE]).ok_or_else(|| damaged("a file mode is not octal"))?;
        if mode & 0o111 != 0 {
            return Err(refuse("is executable"));
        }
        let index = FILES
            .iter()
            .position(|&file| file == name)
            .ok_or_else(|| refuse("is not part of a map package"))?;
        let size = octal(&header[SIZE]).ok_or_else(|| damaged("a size is not octal"))?;
        let size = usize::try_from(size).map_err(|_| damaged("a size is out of range"))?;
        let padded = size
            .checked_next_multiple_of(BLOCK)
            .filter(|&padded| padded <= after.len())
            .ok_or_else(|| damaged("a file is truncated"))?;
        if found[index].replace(&after[..size]).is_some() {
            return Err(refuse("appears twice"));
        }
        rest = &after[padded..];
    }
    let mut contents: [&[u8]; 3] = [&[]; 3];
    for ((slot, content), name) in contents.iter_mut().zip(found).zip(FILES) {
        *slot = content.ok_or(AssetError::Entry {
            name: name.to_string(),
            reason: "is missing",
        })?;
    }
    Ok(contents)
}

/// The sum of the header with its checksum field read as spaces.
fn checksum(header: &[u8]) -> u64 {
    header
        .iter()
        .enumerate()
        .map(|(index, &byte)| {
            if CHECKSUM.contains(&index) {
                u64::from(b' ')
            } else {
                u64::from(byte)
            }
        })
        .sum()
}

fn octal(field: &[u8]) -> Option<u64> {
    let digits = text(field);
    u64::from_str_radix(digits.trim(), 8).ok()
}

/// Up to the first NUL.
fn text(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}
