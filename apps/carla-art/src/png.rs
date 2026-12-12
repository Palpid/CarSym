//! PNG structure checks: the signature, every chunk and its CRC-32 up to `IEND`.
//! Pixels are never decoded; the editor source of a texture is stored as a
//! complete PNG file, so the converter only has to find its exact bounds.

pub const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PngInfo {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub colour_type: u8,
    /// Length in bytes of the whole file, signature to the end of `IEND`.
    pub length: usize,
}

fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    table
}

/// Checks the PNG that starts at `data[0]`. `None` when it is not a complete,
/// well-formed PNG (bad signature, header, chunk length, CRC or no `IEND`).
pub fn check(data: &[u8]) -> Option<PngInfo> {
    if data.get(..8)? != SIGNATURE {
        return None;
    }
    let table = crc_table();
    let mut pos = 8usize;
    let mut header: Option<(u32, u32, u8, u8)> = None;
    let mut first = true;
    loop {
        let head = data.get(pos..pos.checked_add(8)?)?;
        let length =
            usize::try_from(u32::from_be_bytes([head[0], head[1], head[2], head[3]])).ok()?;
        if length > 0x7fff_ffff {
            return None;
        }
        let kind = &head[4..8];
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            return None;
        }
        let body_end = pos.checked_add(8)?.checked_add(length)?;
        let body = data.get(pos + 8..body_end)?;
        let stored = data.get(body_end..body_end.checked_add(4)?)?;
        let mut crc = !0u32;
        for &byte in kind.iter().chain(body) {
            crc = table[usize::from((crc as u8) ^ byte)] ^ (crc >> 8);
        }
        if !crc != u32::from_be_bytes([stored[0], stored[1], stored[2], stored[3]]) {
            return None;
        }
        if first {
            if kind != b"IHDR" || length != 13 {
                return None;
            }
            let width = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
            let height = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
            if width == 0 || height == 0 {
                return None;
            }
            header = Some((width, height, body[8], body[9]));
            first = false;
        }
        pos = body_end + 4;
        if kind == b"IEND" {
            let (width, height, bit_depth, colour_type) = header?;
            return Some(PngInfo {
                width,
                height,
                bit_depth,
                colour_type,
                length: pos,
            });
        }
    }
}

/// Every complete PNG embedded in `data`, as `(offset, info)`, in file order.
/// A PNG found inside another one is not reported twice.
pub fn find_all(data: &[u8]) -> Vec<(usize, PngInfo)> {
    let mut found = Vec::new();
    let mut from = 0usize;
    while let Some(at) = data
        .get(from..)
        .and_then(|rest| rest.windows(8).position(|w| w == SIGNATURE))
    {
        let offset = from + at;
        if let Some(info) = check(&data[offset..]) {
            from = offset + info.length;
            found.push((offset, info));
        } else {
            from = offset + 1;
        }
    }
    found
}
