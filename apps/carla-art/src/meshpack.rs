//! The compact per-mesh blob of the art package (`meshes/gNNNN.msh`, format
//! `CSM1`, see `docs/ART_PACKAGE.md`, "Mesh blobs").
//!
//! A blob is one level of detail in the project frame (metres, Z up,
//! right-handed, counter-clockwise front faces): render vertices (position,
//! normal, UV0), triangle indices grouped by material slot, and one range per
//! slot that is used. Encoding is deterministic: the same [`MeshLod`] always
//! gives the same bytes. Decoding is strict and bounds-checked: any damage is a
//! typed [`PackError`], never a panic.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::mesh::{MeshLod, to_frame, to_metres};

pub const MAGIC: [u8; 4] = *b"CSM1";
/// Bytes of the fixed header.
const HEADER: usize = 40;
/// Bytes of one range record.
const RANGE: usize = 12;
/// Largest vertex or index count of one blob.
pub const MAX_COUNT: usize = 1 << 24;
/// Largest number of ranges (one per used slot).
pub const MAX_RANGES: usize = 1 << 12;
/// A mesh whose box is larger than this on any axis, or that lies further than
/// this from the origin, fails the sanity gate (metres; Town05 is under 1 km).
pub const MAX_EXTENT_M: f32 = 100_000.0;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PackError {
    #[error("the mesh blob is damaged: {0}")]
    Damaged(&'static str),
    #[error("a count is above the limit: {0}")]
    Limit(&'static str),
    #[error("cannot encode the mesh: {0}")]
    Encode(&'static str),
}

/// The triangles of one material slot: `index_count` indices from `first_index`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub slot: u32,
    pub first_index: u32,
    pub index_count: u32,
}

/// A decoded blob. Normals are the dequantised values (unit length to within
/// 1e-4, or zero for a degenerate triangle).
#[derive(Debug, Clone, PartialEq)]
pub struct PackedMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Option<Vec<[f32; 3]>>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub indices: Vec<u32>,
    pub ranges: Vec<Range>,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
}

fn quantise(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn dequantise(q: i16) -> f32 {
    f32::from(q) / 32767.0
}

/// A render vertex as a hash key: bit patterns, so equal values merge exactly.
#[derive(Hash, PartialEq, Eq)]
struct Key {
    vertex: u32,
    normal: [i16; 3],
    uv: [u32; 2],
}

/// What [`encode`] reports about the mesh it wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub vertices: usize,
    pub triangles: usize,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
}

/// Encodes level of detail `lod` (UV0 and the normals when present; other UV
/// sets are not carried). Triangles keep their winding and their relative order
/// but are grouped by material slot, so a slot is one contiguous index range.
pub fn encode(lod: &MeshLod) -> Result<Encoded, PackError> {
    let slot_count = lod.group_names.len();
    if slot_count > MAX_RANGES {
        return Err(PackError::Limit("slots"));
    }
    if lod.triangles.is_empty() {
        return Err(PackError::Encode("the mesh has no triangles"));
    }
    if lod.triangles.len() * 3 > MAX_COUNT || lod.triangle_group.len() != lod.triangles.len() {
        return Err(PackError::Limit("triangles"));
    }
    let uv0 = lod.uv_sets.first();
    let instances = lod.instance_vertex.len();
    if uv0.is_some_and(|s| s.len() != instances)
        || lod.normals.as_ref().is_some_and(|n| n.len() != instances)
    {
        return Err(PackError::Encode("an attribute does not match the corners"));
    }
    let mut order: Vec<usize> = (0..lod.triangles.len()).collect();
    order.sort_by_key(|&t| lod.triangle_group[t]); // stable
    let mut lookup: HashMap<Key, u32> = HashMap::new();
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[i16; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(order.len() * 3);
    let mut ranges: Vec<Range> = Vec::new();
    for &t in &order {
        let slot = lod.triangle_group[t];
        if slot as usize >= slot_count {
            return Err(PackError::Encode(
                "a triangle names a slot that does not exist",
            ));
        }
        if ranges.last().is_none_or(|r| r.slot != slot) {
            ranges.push(Range {
                slot,
                first_index: indices.len() as u32,
                index_count: 0,
            });
        }
        for &corner in &lod.triangles[t] {
            let corner = corner as usize;
            let vertex = *lod
                .instance_vertex
                .get(corner)
                .ok_or(PackError::Encode("corner out of range"))?;
            let normal = match &lod.normals {
                Some(n) => {
                    let n = to_frame(n[corner]);
                    if n.iter().any(|c| !c.is_finite()) {
                        return Err(PackError::Encode("a normal is not finite"));
                    }
                    [quantise(n[0]), quantise(n[1]), quantise(n[2])]
                }
                None => [0; 3],
            };
            let uv = match uv0 {
                Some(set) => {
                    let uv = set[corner];
                    if uv.iter().any(|c| !c.is_finite()) {
                        return Err(PackError::Encode("a UV is not finite"));
                    }
                    uv
                }
                None => [0.0; 2],
            };
            let key = Key {
                vertex,
                normal,
                uv: [uv[0].to_bits(), uv[1].to_bits()],
            };
            let next = positions.len() as u32;
            let index = *lookup.entry(key).or_insert_with(|| {
                let p = lod.positions[vertex as usize];
                positions.push(to_metres(p));
                normals.push(normal);
                uvs.push(uv);
                next
            });
            indices.push(index);
        }
        if let Some(r) = ranges.last_mut() {
            r.index_count += 3;
        }
    }
    if positions.len() > MAX_COUNT {
        return Err(PackError::Limit("vertices"));
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in &positions {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let wide = positions.len() > 0x1_0000;
    let flags = u8::from(lod.normals.is_some()) | (u8::from(uv0.is_some()) << 1);
    let mut out = Vec::with_capacity(
        HEADER
            + ranges.len() * RANGE
            + positions.len() * 26
            + indices.len() * if wide { 4 } else { 2 }
            + 8,
    );
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(positions.len() as u32).to_le_bytes());
    out.extend_from_slice(&(indices.len() as u32).to_le_bytes());
    out.push(if wide { 4 } else { 2 });
    out.push(flags);
    out.extend_from_slice(&(ranges.len() as u16).to_le_bytes());
    for v in min.iter().chain(max.iter()) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for r in &ranges {
        out.extend_from_slice(&r.slot.to_le_bytes());
        out.extend_from_slice(&r.first_index.to_le_bytes());
        out.extend_from_slice(&r.index_count.to_le_bytes());
    }
    for p in &positions {
        for c in p {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    if flags & 2 != 0 {
        for uv in &uvs {
            for c in uv {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
    }
    if flags & 1 != 0 {
        for n in &normals {
            for c in n {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    for &i in &indices {
        if wide {
            out.extend_from_slice(&i.to_le_bytes());
        } else {
            out.extend_from_slice(&(i as u16).to_le_bytes());
        }
    }
    Ok(Encoded {
        bytes: out,
        vertices: positions.len(),
        triangles: indices.len() / 3,
        bbox_min: min,
        bbox_max: max,
    })
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], PackError> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(PackError::Damaged("length overflow"))?;
        let s = self
            .data
            .get(self.pos..end)
            .ok_or(PackError::Damaged("it ends too early"))?;
        self.pos = end;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, PackError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Result<f32, PackError> {
        Ok(f32::from_bits(self.u32()?))
    }
}

impl PackedMesh {
    /// Reads a blob. Structure only: the checks of the sanity gate are in
    /// [`PackedMesh::sanity`].
    pub fn decode(data: &[u8]) -> Result<Self, PackError> {
        let mut r = Reader { data, pos: 0 };
        if r.take(4)? != MAGIC {
            return Err(PackError::Damaged("bad magic"));
        }
        let vertices = r.u32()? as usize;
        let index_count = r.u32()? as usize;
        let head = r.take(4)?;
        let (width, flags, range_count) = (
            usize::from(head[0]),
            head[1],
            usize::from(u16::from_le_bytes([head[2], head[3]])),
        );
        if vertices > MAX_COUNT || index_count > MAX_COUNT {
            return Err(PackError::Limit("count"));
        }
        if range_count > MAX_RANGES {
            return Err(PackError::Limit("ranges"));
        }
        if !matches!(width, 2 | 4) || (width == 2) != (vertices <= 0x1_0000) {
            return Err(PackError::Damaged("bad index width"));
        }
        if flags & !3 != 0 {
            return Err(PackError::Damaged("unknown flags"));
        }
        let mut bbox_min = [0.0; 3];
        let mut bbox_max = [0.0; 3];
        for v in bbox_min.iter_mut().chain(bbox_max.iter_mut()) {
            *v = r.f32()?;
        }
        let mut ranges = Vec::with_capacity(range_count);
        for _ in 0..range_count {
            ranges.push(Range {
                slot: r.u32()?,
                first_index: r.u32()?,
                index_count: r.u32()?,
            });
        }
        let mut positions = Vec::with_capacity(vertices);
        for _ in 0..vertices {
            positions.push([r.f32()?, r.f32()?, r.f32()?]);
        }
        let uvs = if flags & 2 != 0 {
            let mut uvs = Vec::with_capacity(vertices);
            for _ in 0..vertices {
                uvs.push([r.f32()?, r.f32()?]);
            }
            Some(uvs)
        } else {
            None
        };
        let normals = if flags & 1 != 0 {
            let raw = r.take(vertices * 6)?;
            let q = |i: usize| dequantise(i16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]));
            let normals = (0..vertices)
                .map(|v| [q(v * 3), q(v * 3 + 1), q(v * 3 + 2)])
                .collect();
            let pad = (4 - r.pos % 4) % 4;
            if r.take(pad)?.iter().any(|&b| b != 0) {
                return Err(PackError::Damaged("padding is not zero"));
            }
            Some(normals)
        } else {
            None
        };
        let raw = r.take(
            index_count
                .checked_mul(width)
                .ok_or(PackError::Damaged("length overflow"))?,
        )?;
        let indices: Vec<u32> = if width == 2 {
            raw.as_chunks::<2>()
                .0
                .iter()
                .map(|c| u32::from(u16::from_le_bytes(*c)))
                .collect()
        } else {
            raw.as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c))
                .collect()
        };
        if r.pos != data.len() {
            return Err(PackError::Damaged("trailing bytes"));
        }
        let mut next = 0u64;
        for range in &ranges {
            if u64::from(range.first_index) != next {
                return Err(PackError::Damaged("ranges are not contiguous"));
            }
            next += u64::from(range.index_count);
        }
        if next != index_count as u64 || !index_count.is_multiple_of(3) {
            return Err(PackError::Damaged("ranges do not cover the indices"));
        }
        Ok(Self {
            positions,
            normals,
            uvs,
            indices,
            ranges,
            bbox_min,
            bbox_max,
        })
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// The per-mesh sanity gate; the error is a stable reason code.
    /// `slot_count` is the length of the mesh's slot table.
    pub fn sanity(&self, slot_count: usize) -> Result<(), &'static str> {
        if self.indices.is_empty() || self.positions.is_empty() {
            return Err("empty");
        }
        if self
            .indices
            .iter()
            .any(|&i| i as usize >= self.positions.len())
        {
            return Err("index_out_of_range");
        }
        if self.ranges.iter().any(|r| r.slot as usize >= slot_count) {
            return Err("slot_out_of_range");
        }
        let finite = self.positions.iter().flatten().all(|c| c.is_finite())
            && self
                .normals
                .iter()
                .flatten()
                .flatten()
                .all(|c| c.is_finite())
            && self.uvs.iter().flatten().flatten().all(|c| c.is_finite());
        if !finite {
            return Err("non_finite");
        }
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in &self.positions {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        if min != self.bbox_min || max != self.bbox_max {
            return Err("bbox_mismatch");
        }
        for k in 0..3 {
            if max[k] - min[k] > MAX_EXTENT_M
                || min[k].abs() > MAX_EXTENT_M
                || max[k].abs() > MAX_EXTENT_M
            {
                return Err("bbox_too_large");
            }
        }
        Ok(())
    }

    /// A Wavefront OBJ of the mesh (dev helper): one `usemtl` per range, named
    /// by the given material ids, `vt` flipped to the OBJ origin (bottom left).
    pub fn to_obj(&self, slot_materials: &[Option<String>]) -> String {
        let mut out = String::from("# exported from a carsymart package (pending verification)\n");
        for p in &self.positions {
            let _ = writeln!(out, "v {:.5} {:.5} {:.5}", p[0], p[1], p[2]);
        }
        if let Some(uvs) = &self.uvs {
            for uv in uvs {
                let _ = writeln!(out, "vt {:.5} {:.5}", uv[0], 1.0 - uv[1]);
            }
        }
        if let Some(normals) = &self.normals {
            for n in normals {
                let _ = writeln!(out, "vn {:.5} {:.5} {:.5}", n[0], n[1], n[2]);
            }
        }
        for range in &self.ranges {
            let material = slot_materials
                .get(range.slot as usize)
                .and_then(|m| m.as_deref())
                .unwrap_or("none");
            let _ = writeln!(out, "usemtl {material}");
            let first = range.first_index as usize;
            let end = first + range.index_count as usize;
            for tri in self
                .indices
                .get(first..end)
                .unwrap_or(&[])
                .as_chunks::<3>()
                .0
            {
                let f = |i: u32| {
                    let n = i + 1;
                    match (self.uvs.is_some(), self.normals.is_some()) {
                        (true, true) => format!("{n}/{n}/{n}"),
                        (true, false) => format!("{n}/{n}"),
                        (false, true) => format!("{n}//{n}"),
                        (false, false) => n.to_string(),
                    }
                };
                let _ = writeln!(out, "f {} {} {}", f(tri[0]), f(tri[1]), f(tri[2]));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::fixture::tetra;

    fn lod() -> MeshLod {
        MeshLod::parse(&tetra()).unwrap()
    }

    #[test]
    fn a_tetrahedron_round_trips_in_the_project_frame() {
        let encoded = encode(&lod()).unwrap();
        let mesh = PackedMesh::decode(&encoded.bytes).unwrap();
        // Flat shading: every triangle owns its corners, so 12 render vertices.
        assert_eq!((encoded.vertices, encoded.triangles), (12, 4));
        assert_eq!(mesh.positions.len(), 12);
        assert_eq!(mesh.triangle_count(), 4);
        assert_eq!(mesh.bbox_min, [0.0, -1.0, 0.0]);
        assert_eq!(mesh.bbox_max, [1.0, 0.0, 1.0]);
        // Two slots of two triangles each, in order.
        assert_eq!(
            mesh.ranges,
            [
                Range {
                    slot: 0,
                    first_index: 0,
                    index_count: 6
                },
                Range {
                    slot: 1,
                    first_index: 6,
                    index_count: 6
                }
            ]
        );
        let n = mesh.normals.as_ref().unwrap()[0];
        assert!(n[0].abs() < 1e-6 && n[1].abs() < 1e-6 && (n[2] - 1.0).abs() < 1e-4);
        assert_eq!(mesh.uvs.as_ref().unwrap().len(), 12);
        assert_eq!(mesh.sanity(2), Ok(()));
        assert_eq!(mesh.sanity(1), Err("slot_out_of_range"));
    }

    #[test]
    fn encoding_is_deterministic_and_keeps_the_winding() {
        let a = encode(&lod()).unwrap();
        assert_eq!(a, encode(&lod()).unwrap());
        // The signed volume stays positive: faces are still outward.
        let m = PackedMesh::decode(&a.bytes).unwrap();
        let mut volume = 0.0f64;
        for t in m.indices.as_chunks::<3>().0 {
            let p = |i: u32| m.positions[i as usize].map(f64::from);
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cr = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            volume += (a[0] * cr[0] + a[1] * cr[1] + a[2] * cr[2]) / 6.0;
        }
        assert!((volume - 1.0 / 6.0).abs() < 1e-6, "{volume}");
    }

    #[test]
    fn shared_corners_are_merged() {
        let mut l = lod();
        // Make every corner of vertex 0 identical: they merge into one render vertex.
        l.normals.as_mut().unwrap().fill([0.0, 0.0, 1.0]);
        l.uv_sets[0].fill([0.25, 0.5]);
        let encoded = encode(&l).unwrap();
        assert_eq!(encoded.vertices, 4);
        assert_eq!(encoded.triangles, 4);
    }

    #[test]
    fn a_mesh_without_triangles_or_with_a_bad_slot_is_a_typed_error() {
        let mut l = lod();
        l.triangle_group[0] = 9;
        assert!(matches!(encode(&l), Err(PackError::Encode(_))));
        let mut l = lod();
        l.triangles.clear();
        l.triangle_group.clear();
        assert!(matches!(encode(&l), Err(PackError::Encode(_))));
        let mut l = lod();
        l.uv_sets[0][0] = [f32::NAN, 0.0];
        assert!(matches!(encode(&l), Err(PackError::Encode(_))));
    }

    #[test]
    fn every_truncation_is_a_typed_error() {
        let full = encode(&lod()).unwrap().bytes;
        for end in 0..full.len() {
            assert!(PackedMesh::decode(&full[..end]).is_err(), "cut at {end}");
        }
        let mut longer = full.clone();
        longer.push(0);
        assert!(PackedMesh::decode(&longer).is_err());
    }

    #[test]
    fn every_single_byte_corruption_ends_without_panic() {
        let full = encode(&lod()).unwrap().bytes;
        for at in 0..full.len() {
            for value in [0u8, 0x7f, 0xff] {
                let mut bad = full.clone();
                bad[at] = value;
                if let Ok(mesh) = PackedMesh::decode(&bad) {
                    let _ = mesh.sanity(2);
                    let _ = mesh.to_obj(&[]);
                }
            }
        }
    }

    #[test]
    fn the_sanity_gate_names_each_failure() {
        let good = PackedMesh::decode(&encode(&lod()).unwrap().bytes).unwrap();
        let mut m = good.clone();
        m.indices[0] = 99;
        assert_eq!(m.sanity(2), Err("index_out_of_range"));
        let mut m = good.clone();
        m.positions[0][0] = f32::NAN;
        assert_eq!(m.sanity(2), Err("non_finite"));
        let mut m = good.clone();
        m.positions[0][0] = 5.0;
        assert_eq!(m.sanity(2), Err("bbox_mismatch"));
        let mut m = good.clone();
        m.positions[0][0] = 1.0e7;
        m.bbox_max[0] = 1.0e7;
        assert_eq!(m.sanity(2), Err("bbox_too_large"));
        let mut m = good;
        m.indices.clear();
        m.ranges.clear();
        assert_eq!(m.sanity(2), Err("empty"));
    }

    #[test]
    fn gaps_between_ranges_are_refused() {
        let mut bytes = encode(&lod()).unwrap().bytes;
        // The second range starts at index 6; move it to 3.
        let second = HEADER + RANGE + 4;
        bytes[second..second + 4].copy_from_slice(&3u32.to_le_bytes());
        assert!(matches!(
            PackedMesh::decode(&bytes),
            Err(PackError::Damaged(_))
        ));
    }

    #[test]
    fn the_obj_has_a_material_per_range() {
        let m = PackedMesh::decode(&encode(&lod()).unwrap().bytes).unwrap();
        let obj = m.to_obj(&[Some("m0001".into()), None]);
        assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 12);
        assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), 4);
        assert!(obj.contains("usemtl m0001") && obj.contains("usemtl none"));
    }
}
