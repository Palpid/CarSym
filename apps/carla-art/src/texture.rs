//! The editor source of a texture. A `Texture2D` of the CARLA content is an
//! uncooked package: no mip chain, but the source image as a complete PNG file
//! in the bulk data after the exports, either raw or in Unreal's zlib chunk
//! container. Only that PNG is read; nothing is decoded or re-encoded.

use crate::inflate::{InflateError, inflate_zlib};
use crate::png::{self, PngInfo};
use crate::uasset::{PACKAGE_TAG, Package, PackageError, PropertyReader};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TextureError {
    #[error("the package has no Texture2D export")]
    NotATexture,
    #[error("the texture source is not a PNG (raw or unsupported source format)")]
    SourceNotPng,
    #[error("no complete PNG of the declared size was found in the bulk data")]
    NoPng,
    #[error("bad bulk data: {0}")]
    Bulk(&'static str),
    #[error("inflate: {0}")]
    Inflate(#[from] InflateError),
    #[error("package: {0}")]
    Package(#[from] PackageError),
    #[error("the PNG is {0} bytes, above the limit")]
    TooLarge(usize),
}

/// A found source image: its PNG bytes and what the PNG header says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceImage {
    pub png: Vec<u8>,
    pub info: PngInfo,
}

fn le64(data: &[u8], at: usize) -> Option<i64> {
    let b = data.get(at..at.checked_add(8)?)?;
    Some(i64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

/// Unreal's compressed bulk container: tag, chunk size, totals, a table of
/// `(compressed, uncompressed)` sizes and the zlib chunks.
fn unchunk(region: &[u8], limit: usize) -> Result<Vec<u8>, TextureError> {
    unchunk_prefix(region, limit).map(|(bytes, _)| bytes)
}

/// Like [`unchunk`], and also returns how many bytes of `region` the container
/// took (header, table and chunks), so a second container can follow it.
pub(crate) fn unchunk_prefix(
    region: &[u8],
    limit: usize,
) -> Result<(Vec<u8>, usize), TextureError> {
    let bad = TextureError::Bulk;
    let chunk_size = le64(region, 8).ok_or(bad("short header"))?;
    let total_compressed = le64(region, 16).ok_or(bad("short header"))?;
    let total = le64(region, 24).ok_or(bad("short header"))?;
    let (chunk_size, total_compressed, total) = (
        usize::try_from(chunk_size).map_err(|_| bad("chunk size"))?,
        usize::try_from(total_compressed).map_err(|_| bad("compressed size"))?,
        usize::try_from(total).map_err(|_| bad("uncompressed size"))?,
    );
    if chunk_size == 0 || total == 0 {
        return Err(bad("empty chunk"));
    }
    if total > limit {
        return Err(TextureError::TooLarge(total));
    }
    let chunks = total.div_ceil(chunk_size);
    if chunks > 1 << 16 {
        return Err(bad("too many chunks"));
    }
    let table = 32usize;
    let mut cursor = table
        .checked_add(chunks * 16)
        .ok_or(bad("table overflow"))?;
    let mut out = Vec::with_capacity(total);
    let mut seen_compressed = 0usize;
    for chunk in 0..chunks {
        let compressed = usize::try_from(le64(region, table + chunk * 16).ok_or(bad("table"))?)
            .map_err(|_| bad("chunk size"))?;
        let uncompressed =
            usize::try_from(le64(region, table + chunk * 16 + 8).ok_or(bad("table"))?)
                .map_err(|_| bad("chunk size"))?;
        let body = region
            .get(cursor..cursor.checked_add(compressed).ok_or(bad("chunk"))?)
            .ok_or(bad("chunk past the end"))?;
        let (inflated, _) = inflate_zlib(body, uncompressed)?;
        if inflated.len() != uncompressed {
            return Err(bad("chunk length differs from the table"));
        }
        out.extend_from_slice(&inflated);
        cursor += compressed;
        seen_compressed += compressed;
    }
    if out.len() != total || seen_compressed != total_compressed {
        return Err(bad("totals differ from the table"));
    }
    Ok((out, cursor))
}

/// The source PNG of a texture package (`data` is the whole file).
pub fn source_png(
    package: &Package,
    data: &[u8],
    limit: usize,
) -> Result<SourceImage, TextureError> {
    let export = package
        .exports
        .iter()
        .find(|e| package.export_class(e) == Some("Texture2D"))
        .ok_or(TextureError::NotATexture)?;
    let end = export
        .serial_offset
        .checked_add(export.serial_size)
        .filter(|&e| e <= data.len())
        .ok_or(PackageError::Table("export range"))?;
    let (props, _) = PropertyReader::new(package, data).read(export.serial_offset, end)?;
    let source = props.structure("Source");
    // The flag is omitted when false: only an explicit true means a PNG source.
    if source.and_then(|s| s.boolean("bPNGCompressed")) != Some(true) {
        return Err(TextureError::SourceNotPng);
    }
    let want = source.and_then(|s| Some((s.int("SizeX")?, s.int("SizeY")?)));
    let region = data
        .get(package.exports_end()..)
        .ok_or(PackageError::Table("bulk data"))?;
    let matches = |info: &PngInfo| {
        want.is_none_or(|(x, y)| i64::from(info.width) == x && i64::from(info.height) == y)
    };
    let tag = PACKAGE_TAG.to_le_bytes();
    if region.starts_with(&tag) && region.get(4..8) == Some(&[0, 0, 0, 0]) {
        let inflated = unchunk(region, limit)?;
        let info = png::check(&inflated).ok_or(TextureError::NoPng)?;
        if !matches(&info) {
            return Err(TextureError::NoPng);
        }
        let mut png = inflated;
        png.truncate(info.length);
        return Ok(SourceImage { png, info });
    }
    for (offset, info) in png::find_all(region) {
        if matches(&info) {
            if info.length > limit {
                return Err(TextureError::TooLarge(info.length));
            }
            return Ok(SourceImage {
                png: region[offset..offset + info.length].to_vec(),
                info,
            });
        }
    }
    Err(TextureError::NoPng)
}
