//! Reader of the editor geometry of a `SkeletalMesh` package (level of detail
//! 0), clean-room, from the bytes of the uncooked packages (`FileVersionUE4`
//! 518 and 522).
//!
//! Unlike a static mesh, the editor does not keep a mesh description in a
//! compressed bulk block: the geometry is serialised inline, after the tagged
//! properties of the `SkeletalMesh` export, as the editor's own LOD model:
//!
//! ```text
//! u16 strip flags | u32 (0) | bounds (origin, extent, radius: 7 x f32)
//! u32 material count, per material 48 bytes:
//!     i32 material import, FName slot (8), u32 shadow flag, FName imported slot (8),
//!     u32 uv-density-initialised, u32 override, 4 x f32 densities
//! reference skeleton: u32 bone count, per bone FName (8) + i32 parent + FString,
//!     u32 pose count, per pose 40 bytes (quat 4 x f32, translation 3 x f32, scale 3 x f32),
//!     u32 name-map count, 12 bytes each
//! u16 strip flags | u32 LOD count | per LOD: u16 strip flags | u32 section count |
//!     per section: u16 strip flags, u16 material index, u32 first index, u32 triangles,
//!     u32 recompute-tangents, u8 channel, u32 cast-shadow, u32 base vertex,
//!     u32 vertex count + vertices (124 bytes each), u32 (0), u32 bone-map count + u16 each,
//!     u32 vertex count, u32 max influences, u32 cloth-map count (0), i16, 16-byte guid, i32,
//!     u32 overlap-map count + (key, count, values) entries, 4 x i32 flags
//! u32 section-user-data count + records | u32 index count + u32 indices
//! ```
//!
//! A vertex is 124 bytes: position, tangent X, tangent Y, tangent Z with its
//! sign (normal), four UV sets, a colour, twelve `u16` bone slots and twelve `u8`
//! weights. Bone slots index the section's bone map, which indexes the skeleton.
//!
//! Everything is bounds-checked and counted before allocating; anything that
//! does not fit is a typed error, never a partial mesh. Skin weights are used
//! only to say which bone a triangle follows (the heaviest influence).

use crate::uasset::{Package, PackageError, PropertyReader, Value};

pub const MAX_BONES: usize = 1024;
pub const MAX_SECTIONS: usize = 1024;
pub const MAX_VERTICES: usize = 1 << 22;
pub const MAX_INDICES: usize = 3 << 22;
const MAX_MATERIALS: usize = 1024;
const MAX_NAME: usize = 1 << 10;
const BONE_SLOTS: usize = 12;
/// Vertex sizes that were seen or are plausible; the right one is the one after
/// which the section trailer fits.
const STRIDES: [usize; 2] = [124, 112];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkelError {
    #[error("the package is not a skeletal mesh")]
    NotASkeletalMesh,
    #[error("the geometry ends too early")]
    Truncated,
    #[error("a count is above the limit: {0}")]
    Limit(&'static str),
    #[error("an unknown layout: {0}")]
    Unsupported(&'static str),
    #[error("inconsistent data: {0}")]
    Inconsistent(&'static str),
    #[error("{0}")]
    Package(#[from] PackageError),
}

/// A bone of the reference skeleton, in the editor frame (centimetres).
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: i32,
    /// Quaternion x, y, z, w of the bone relative to its parent.
    pub rotation: [f32; 4],
    pub translation: [f32; 3],
}

/// One slot of the mesh: the package of the material (when it is an import)
/// and the slot name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkelMaterial {
    pub material: Option<String>,
    pub slot_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// The skeleton bone with the largest weight.
    pub bone: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub material_index: u16,
    pub triangles: u32,
    pub first_index: u32,
    pub base_vertex: u32,
    pub vertex_count: u32,
}

/// Level of detail 0 of a skeletal mesh, in the editor frame (centimetres, Z up,
/// left-handed).
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletalLod {
    pub materials: Vec<SkelMaterial>,
    pub bones: Vec<Bone>,
    pub sections: Vec<Section>,
    pub vertices: Vec<Vertex>,
    /// Triangle corners: indices into `vertices`.
    pub indices: Vec<u32>,
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], SkelError> {
        let end = self.pos.checked_add(n).ok_or(SkelError::Truncated)?;
        let slice = self.data.get(self.pos..end).ok_or(SkelError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn u16(&mut self) -> Result<u16, SkelError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, SkelError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i32(&mut self) -> Result<i32, SkelError> {
        Ok(self.u32()? as i32)
    }

    fn count(&mut self, limit: usize, what: &'static str) -> Result<usize, SkelError> {
        usize::try_from(self.u32()?)
            .ok()
            .filter(|&n| n <= limit)
            .ok_or(SkelError::Limit(what))
    }

    fn string(&mut self) -> Result<String, SkelError> {
        let n = self.i32()?;
        if n == 0 {
            return Ok(String::new());
        }
        let length = usize::try_from(n.unsigned_abs()).map_err(|_| SkelError::Limit("name"))?;
        if length > MAX_NAME {
            return Err(SkelError::Limit("name"));
        }
        if n > 0 {
            let text = self
                .take(length)?
                .strip_suffix(&[0])
                .ok_or(SkelError::Inconsistent("string"))?;
            Ok(text.iter().map(|&b| char::from(b)).collect())
        } else {
            let bytes = self.take(length * 2)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let units = units
                .strip_suffix(&[0])
                .ok_or(SkelError::Inconsistent("string"))?;
            Ok(String::from_utf16_lossy(units))
        }
    }
}

fn le_f32(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))
}

fn le_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

/// The slot names (as the package's name table gives them) of the 48-byte
/// material records. The record size is checked by what follows.
fn materials(
    cur: &mut Cursor,
    package: &Package,
    data: &[u8],
) -> Result<Vec<SkelMaterial>, SkelError> {
    let count = cur.count(MAX_MATERIALS, "materials")?;
    let start = cur.pos;
    for stride in [48usize, 44, 40, 52] {
        cur.pos = start;
        let Ok(block) = cur.take(count * stride) else {
            continue;
        };
        // What follows is the bone count.
        let mut probe = Cursor { data, pos: cur.pos };
        let Ok(bones) = probe.u32() else {
            continue;
        };
        if bones == 0 || bones as usize > MAX_BONES {
            continue;
        }
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let at = i * stride;
            let object =
                i32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
            let name_index =
                u32::from_le_bytes([block[at + 4], block[at + 5], block[at + 6], block[at + 7]])
                    as usize;
            let slot_name = package.names.get(name_index).cloned().unwrap_or_default();
            let material = package.import_package(object).map(str::to_string);
            out.push(SkelMaterial {
                material,
                slot_name,
            });
        }
        return Ok(out);
    }
    Err(SkelError::Unsupported("material record size"))
}

fn skeleton(cur: &mut Cursor) -> Result<Vec<Bone>, SkelError> {
    let count = cur.count(MAX_BONES, "bones")?;
    if count == 0 {
        return Err(SkelError::Inconsistent("no bones"));
    }
    let mut bones = Vec::with_capacity(count);
    for _ in 0..count {
        cur.take(8)?; // the name as an index into the name table
        let parent = cur.i32()?;
        let name = cur.string()?;
        bones.push(Bone {
            name,
            parent,
            rotation: [0.0, 0.0, 0.0, 1.0],
            translation: [0.0; 3],
        });
    }
    if cur.count(MAX_BONES, "pose")? != count {
        return Err(SkelError::Inconsistent("pose count"));
    }
    for bone in &mut bones {
        let raw = cur.take(40)?;
        bone.rotation = std::array::from_fn(|k| le_f32(raw, k * 4));
        bone.translation = std::array::from_fn(|k| le_f32(raw, 16 + k * 4));
        if bone
            .rotation
            .iter()
            .chain(&bone.translation)
            .any(|v| !v.is_finite())
        {
            return Err(SkelError::Inconsistent("non-finite bone"));
        }
    }
    let names = cur.count(MAX_BONES, "bone name map")?;
    cur.take(names * 12)?;
    for (i, bone) in bones.iter().enumerate() {
        if usize::try_from(bone.parent).is_ok_and(|p| p >= i) || bone.parent < -1 {
            return Err(SkelError::Inconsistent("bone parent"));
        }
    }
    Ok(bones)
}

/// Reads one section header and its vertices, returning the index of the bone
/// map's skeleton bones. The vertex size is found by what follows the array.
fn section(
    cur: &mut Cursor,
    bone_count: usize,
    vertices: &mut Vec<Vertex>,
) -> Result<Section, SkelError> {
    cur.take(2)?;
    let material_index = cur.u16()?;
    let first_index = cur.u32()?;
    let triangles = cur.u32()?;
    cur.u32()?; // recompute tangents
    cur.take(1)?;
    cur.u32()?; // cast shadow
    let base_vertex = cur.u32()?;
    let count = cur.count(MAX_VERTICES, "section vertices")?;
    let start = cur.pos;
    for stride in STRIDES {
        cur.pos = start;
        let Some(block_len) = count.checked_mul(stride) else {
            return Err(SkelError::Limit("section vertices"));
        };
        let Ok(block) = cur.take(block_len) else {
            continue;
        };
        let at = cur.pos;
        let mut trailer = Cursor {
            data: cur.data,
            pos: at,
        };
        // A zero word, the bone map, the vertex count and the influence limit.
        let fits = (|| -> Result<Option<Vec<u16>>, SkelError> {
            if trailer.u32()? != 0 {
                return Ok(None);
            }
            let n = trailer.count(bone_count.max(1), "bone map")?;
            let map: Vec<u16> = (0..n).map(|_| trailer.u16()).collect::<Result<_, _>>()?;
            if trailer.u32()? as usize != count || trailer.u32()? > BONE_SLOTS as u32 {
                return Ok(None);
            }
            Ok(Some(map))
        })();
        let Ok(Some(bone_map)) = fits else {
            continue;
        };
        if bone_map.iter().any(|&b| usize::from(b) >= bone_count) {
            return Err(SkelError::Inconsistent("bone map entry"));
        }
        // The rest of the section: cloth map, clothing, overlaps and flags.
        cur.pos = trailer.pos;
        let cloth = cur.count(1 << 20, "cloth map")?;
        cur.take(cloth.checked_mul(64).ok_or(SkelError::Limit("cloth map"))?)?;
        cur.take(2 + 16 + 4)?;
        let overlaps = cur.count(MAX_VERTICES, "overlaps")?;
        for _ in 0..overlaps {
            cur.u32()?;
            let n = cur.count(MAX_VERTICES, "overlap list")?;
            cur.take(n.checked_mul(4).ok_or(SkelError::Limit("overlap list"))?)?;
        }
        cur.take(16)?;
        // Decode the vertices now that the block is known to be right.
        for i in 0..count {
            let v = &block[i * stride..(i + 1) * stride];
            let position = [le_f32(v, 0), le_f32(v, 4), le_f32(v, 8)];
            let normal = [le_f32(v, 36), le_f32(v, 40), le_f32(v, 44)];
            let uv = [le_f32(v, 52), le_f32(v, 56)];
            if position
                .iter()
                .chain(&normal)
                .chain(&uv)
                .any(|f| !f.is_finite())
            {
                return Err(SkelError::Inconsistent("non-finite vertex"));
            }
            let slots = (stride - 88) / 3;
            let (mut best, mut weight) = (0usize, 0u8);
            for k in 0..slots {
                let w = v[88 + slots * 2 + k];
                if w > weight {
                    best = k;
                    weight = w;
                }
            }
            let local = usize::from(le_u16(v, 88 + best * 2));
            let bone = *bone_map
                .get(local)
                .ok_or(SkelError::Inconsistent("bone slot"))?;
            vertices.push(Vertex {
                position,
                normal,
                uv,
                bone,
            });
        }
        return Ok(Section {
            material_index,
            triangles,
            first_index,
            base_vertex,
            vertex_count: count as u32,
        });
    }
    Err(SkelError::Unsupported("vertex or section layout"))
}

/// Reads level of detail 0 of the skeletal mesh export of a package.
pub fn read_skeletal(package: &Package, data: &[u8]) -> Result<SkeletalLod, SkelError> {
    let export = package
        .exports
        .iter()
        .find(|e| package.export_class(e) == Some("SkeletalMesh"))
        .ok_or(SkelError::NotASkeletalMesh)?;
    let end = export
        .serial_offset
        .checked_add(export.serial_size)
        .filter(|&e| e <= data.len())
        .ok_or(PackageError::Table("export range"))?;
    let (_, after) = PropertyReader::new(package, data).read(export.serial_offset, end)?;
    let body = data.get(..end).ok_or(SkelError::Truncated)?;
    let mut cur = Cursor {
        data: body,
        pos: after,
    };
    cur.take(6)?; // strip flags and a zero word
    cur.take(28)?; // bounds
    let materials = materials(&mut cur, package, body)?;
    let bones = skeleton(&mut cur)?;
    cur.take(2)?;
    let lods = cur.count(16, "levels of detail")?;
    if lods == 0 {
        return Err(SkelError::Inconsistent("no level of detail"));
    }
    cur.take(2)?;
    let section_count = cur.count(MAX_SECTIONS, "sections")?;
    let mut sections = Vec::with_capacity(section_count);
    let mut vertices: Vec<Vertex> = Vec::new();
    for _ in 0..section_count {
        let s = section(&mut cur, bones.len(), &mut vertices)?;
        if vertices.len() > MAX_VERTICES {
            return Err(SkelError::Limit("vertices"));
        }
        sections.push(s);
    }
    let triangles: u64 = sections.iter().map(|s| u64::from(s.triangles)).sum();
    let expected = triangles * 3;
    if expected == 0 || expected > MAX_INDICES as u64 {
        return Err(SkelError::Inconsistent("triangle total"));
    }
    // The index buffer follows a small table whose records are not needed: it
    // is the u32 equal to three times the triangle total, followed by indices
    // that all name a vertex.
    let needle = (expected as u32).to_le_bytes();
    let window_end = (cur.pos + (1 << 16)).min(body.len());
    let mut found = None;
    let mut at = cur.pos;
    while at + 4 <= window_end {
        if body[at..at + 4] == needle {
            let bytes = expected as usize * 4;
            if let Some(raw) = body.get(at + 4..at + 4 + bytes)
                && raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|c| (u32::from_le_bytes(*c) as usize) < vertices.len())
            {
                found = Some(raw);
                break;
            }
        }
        at += 1;
    }
    let raw = found.ok_or(SkelError::Inconsistent("index buffer not found"))?;
    let indices: Vec<u32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    // Every section reads its own range of the buffer and its own vertices.
    let mut next_vertex = 0u32;
    for s in &sections {
        if s.base_vertex != next_vertex {
            return Err(SkelError::Inconsistent("section vertex base"));
        }
        next_vertex += s.vertex_count;
        let (lo, hi) = (
            s.first_index as usize,
            s.first_index as usize + s.triangles as usize * 3,
        );
        let range = indices
            .get(lo..hi)
            .ok_or(SkelError::Inconsistent("section index range"))?;
        if range
            .iter()
            .any(|&i| i < s.base_vertex || i >= s.base_vertex + s.vertex_count)
        {
            return Err(SkelError::Inconsistent("index outside its section"));
        }
        if usize::from(s.material_index) >= materials.len() {
            return Err(SkelError::Inconsistent("material index"));
        }
    }
    Ok(SkeletalLod {
        materials,
        bones,
        sections,
        vertices,
        indices,
    })
}

/// The `Skeleton`, physics asset and bone names are not read; this only says
/// whether a package holds a skeletal mesh.
pub fn is_skeletal(package: &Package) -> bool {
    package
        .exports
        .iter()
        .any(|e| package.export_class(e) == Some("SkeletalMesh"))
}

/// The package a `SkeletalMeshComponent` of a Blueprint names, by property.
pub fn component_mesh_package(package: &Package, value: &Value) -> Option<String> {
    let Value::Object(index) = value else {
        return None;
    };
    let import = package.import(*index)?;
    let owner = package.import_package(*index)?;
    Some(format!("{owner}.{}", import.name))
}
