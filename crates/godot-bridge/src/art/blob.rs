//! Reader of the `CSM1` mesh blobs (`docs/ART_PACKAGE.md`, "Mesh blobs") and
//! their conversion to what Godot draws.

const MAGIC: [u8; 4] = *b"CSM1";
const HEADER: usize = 40;
const RANGE: usize = 12;
const MAX_VERTICES: usize = 4_194_304;
const MAX_INDICES: usize = 12_582_912;
const MAX_RANGES: usize = 4096;

/// A run of indices that share one material slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub slot: u32,
    pub first: u32,
    pub count: u32,
}

/// A mesh as stored: project frame (metres, Z up, counter-clockwise faces).
#[derive(Debug, Clone, PartialEq)]
pub struct MeshBlob {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub normals: Option<Vec<[f32; 3]>>,
    pub indices: Vec<u32>,
    pub ranges: Vec<Range>,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
}

/// One surface ready for `ArrayMesh.add_surface_from_arrays`: Godot frame
/// (Y up), clockwise front faces, vertices of this range only.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub slot: u32,
    pub positions: Vec<[f32; 3]>,
    pub normals: Option<Vec<[f32; 3]>>,
    pub uvs: Option<Vec<[f32; 2]>>,
    /// Tangent and sign of the binormal (Godot's `ARRAY_TANGENT`), when the
    /// mesh has normals and UVs. See [`MeshBlob::surfaces`].
    pub tangents: Option<Vec<[f32; 4]>>,
    pub indices: Vec<i32>,
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], &'static str> {
        let end = self.pos.checked_add(n).ok_or("length overflow")?;
        let bytes = self.data.get(self.pos..end).ok_or("it ends too early")?;
        self.pos = end;
        Ok(bytes)
    }
    fn u32(&mut self) -> Result<u32, &'static str> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Result<f32, &'static str> {
        let value = f32::from_bits(self.u32()?);
        if value.is_finite() {
            Ok(value)
        } else {
            Err("a number is not finite")
        }
    }
}

/// `value / 32767`, with the one invalid code (-32768) read as -1.
fn dequantise(value: i16) -> f32 {
    (f32::from(value) / 32767.0).max(-1.0)
}

fn normalised(n: [f32; 3]) -> [f32; 3] {
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length > 1e-6 {
        [n[0] / length, n[1] / length, n[2] / length]
    } else {
        // A degenerate triangle stores zero; any unit vector will do.
        [0.0, 0.0, 1.0]
    }
}

/// Reads a blob with its exact length. Every count is checked against the
/// bytes that are there before anything is allocated.
pub fn decode(data: &[u8]) -> Result<MeshBlob, &'static str> {
    let mut r = Cursor { data, pos: 0 };
    if r.take(4)? != MAGIC {
        return Err("bad magic");
    }
    let vertices = r.u32()? as usize;
    let index_count = r.u32()? as usize;
    let head = r.take(4)?;
    let (width, flags, range_count) = (
        usize::from(head[0]),
        head[1],
        usize::from(u16::from_le_bytes([head[2], head[3]])),
    );
    if vertices > MAX_VERTICES || index_count > MAX_INDICES {
        return Err("a count is above the limit");
    }
    if range_count > MAX_RANGES {
        return Err("too many ranges");
    }
    if !matches!(width, 2 | 4) || (width == 2) != (vertices <= 0x1_0000) {
        return Err("bad index width");
    }
    if flags & !3 != 0 {
        return Err("unknown flags");
    }
    if !index_count.is_multiple_of(3) {
        return Err("the index count is not a multiple of 3");
    }
    // Everything after the ranges has a size that is now known: refuse early.
    let minimal = HEADER
        + range_count * RANGE
        + vertices * 12
        + if flags & 2 != 0 { vertices * 8 } else { 0 }
        + if flags & 1 != 0 { vertices * 6 } else { 0 }
        + index_count * width;
    if data.len() < minimal {
        return Err("it ends too early");
    }
    let mut bbox_min = [0.0; 3];
    let mut bbox_max = [0.0; 3];
    for v in bbox_min.iter_mut().chain(bbox_max.iter_mut()) {
        *v = r.f32()?;
    }
    let mut ranges = Vec::with_capacity(range_count);
    let mut next = 0u32;
    for _ in 0..range_count {
        let range = Range {
            slot: r.u32()?,
            first: r.u32()?,
            count: r.u32()?,
        };
        if range.first != next || !range.count.is_multiple_of(3) {
            return Err("the ranges are not contiguous triangles");
        }
        next = range
            .first
            .checked_add(range.count)
            .ok_or("range overflow")?;
        ranges.push(range);
    }
    if next as usize != index_count {
        return Err("the ranges do not cover the indices");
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
        let q = |i: usize| dequantise(i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]));
        let normals = (0..vertices)
            .map(|v| normalised([q(3 * v), q(3 * v + 1), q(3 * v + 2)]))
            .collect();
        while !r.pos.is_multiple_of(4) {
            if r.take(1)?[0] != 0 {
                return Err("the padding is not zero");
            }
        }
        Some(normals)
    } else {
        None
    };
    let raw = r.take(index_count * width)?;
    let mut indices = Vec::with_capacity(index_count);
    for i in 0..index_count {
        let index = if width == 2 {
            u32::from(u16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]))
        } else {
            u32::from_le_bytes([raw[4 * i], raw[4 * i + 1], raw[4 * i + 2], raw[4 * i + 3]])
        };
        if index as usize >= vertices {
            return Err("an index is beyond the vertices");
        }
        indices.push(index);
    }
    if r.pos != data.len() {
        return Err("trailing data");
    }
    Ok(MeshBlob {
        positions,
        uvs,
        normals,
        indices,
        ranges,
        bbox_min,
        bbox_max,
    })
}

/// Project frame to Godot's (a -90 degree rotation about X, see `frame.rs`).
pub fn to_godot(v: [f32; 3]) -> [f32; 3] {
    [v[0], v[2], -v[1]]
}

impl MeshBlob {
    /// One surface per range, in Godot's frame. Godot draws clockwise faces
    /// as front faces and the blob stores counter-clockwise ones: a rotation
    /// keeps the orientation of a triangle, so the winding is turned around
    /// here, once. An instance whose transform mirrors (`mirrored`) turns
    /// the orientation around by itself, so it keeps the stored winding.
    pub fn surfaces(&self, mirrored: bool) -> Vec<Surface> {
        let mut surfaces = Vec::with_capacity(self.ranges.len());
        let mut remap = vec![u32::MAX; self.positions.len()];
        for range in &self.ranges {
            let triangles =
                &self.indices[range.first as usize..(range.first + range.count) as usize];
            let mut surface = Surface {
                slot: range.slot,
                positions: Vec::new(),
                normals: self.normals.as_ref().map(|_| Vec::new()),
                uvs: self.uvs.as_ref().map(|_| Vec::new()),
                tangents: None,
                indices: Vec::with_capacity(triangles.len()),
            };
            let mut used = Vec::new();
            for &old in triangles {
                let slot = &mut remap[old as usize];
                if *slot == u32::MAX {
                    *slot = surface.positions.len() as u32;
                    used.push(old);
                    surface
                        .positions
                        .push(to_godot(self.positions[old as usize]));
                    if let (Some(out), Some(from)) = (&mut surface.normals, &self.normals) {
                        out.push(to_godot(from[old as usize]));
                    }
                    if let (Some(out), Some(from)) = (&mut surface.uvs, &self.uvs) {
                        out.push(from[old as usize]);
                    }
                }
                surface.indices.push(*slot as i32);
            }
            surface.tangents = tangents(&surface, mirrored);
            if !mirrored {
                for triangle in surface.indices.as_chunks_mut::<3>().0 {
                    triangle.swap(1, 2);
                }
            }
            for old in used {
                remap[old as usize] = u32::MAX;
            }
            surfaces.push(surface);
        }
        surfaces
    }
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Per-vertex tangents for normal mapping, so that Unreal's normal maps (green
/// points toward increasing V, which is down in the image) read correctly in
/// Godot without touching a pixel. The tangent follows increasing U; Godot's
/// binormal is `cross(normal, tangent) * w`, and `w` is chosen so that it points
/// along increasing V. An instance that mirrors turns `cross` around, so `w`
/// is turned around once more for it.
fn tangents(surface: &Surface, mirrored: bool) -> Option<Vec<[f32; 4]>> {
    let (normals, uvs) = (surface.normals.as_ref()?, surface.uvs.as_ref()?);
    let n = surface.positions.len();
    let mut tangent = vec![[0.0f32; 3]; n];
    let mut bitangent = vec![[0.0f32; 3]; n];
    for t in surface.indices.as_chunks::<3>().0 {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let e1 = sub3(surface.positions[b], surface.positions[a]);
        let e2 = sub3(surface.positions[c], surface.positions[a]);
        let (du1, dv1) = (uvs[b][0] - uvs[a][0], uvs[b][1] - uvs[a][1]);
        let (du2, dv2) = (uvs[c][0] - uvs[a][0], uvs[c][1] - uvs[a][1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-12 {
            continue;
        }
        let r = 1.0 / det;
        for &v in &[a, b, c] {
            for k in 0..3 {
                tangent[v][k] += (e1[k] * dv2 - e2[k] * dv1) * r;
                bitangent[v][k] += (e2[k] * du1 - e1[k] * du2) * r;
            }
        }
    }
    Some(
        (0..n)
            .map(|v| {
                let normal = normals[v];
                let along = dot3(normal, tangent[v]);
                let mut t = [
                    tangent[v][0] - normal[0] * along,
                    tangent[v][1] - normal[1] * along,
                    tangent[v][2] - normal[2] * along,
                ];
                let length = dot3(t, t).sqrt();
                if length > 1e-9 {
                    t = [t[0] / length, t[1] / length, t[2] / length];
                } else {
                    // No usable UVs: any tangent perpendicular to the normal.
                    let axis = if normal[0].abs() < 0.9 {
                        [1.0, 0.0, 0.0]
                    } else {
                        [0.0, 1.0, 0.0]
                    };
                    t = cross3(normal, axis);
                    let l = dot3(t, t).sqrt().max(1e-9);
                    t = [t[0] / l, t[1] / l, t[2] / l];
                }
                let mut w = if dot3(cross3(normal, t), bitangent[v]) >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
                if mirrored {
                    w = -w;
                }
                [t[0], t[1], t[2], w]
            })
            .collect(),
    )
}
