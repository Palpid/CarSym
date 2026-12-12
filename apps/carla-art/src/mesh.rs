//! The editor source of a static mesh (read by the stage 2 extraction; the
//! compact form that goes into the package is in `meshpack.rs`).
//!
//! An uncooked `StaticMesh` of the CARLA content keeps its geometry as source
//! models: one chunked zlib block per level of detail in the bulk data after the
//! exports, each holding the serialised mesh description of the editor (element
//! containers, then attribute sets, then triangles). The layout was derived
//! from the bytes of three samples and is written down in
//! `docs/ART_PACKAGE.md` ("Mesh source layout"). Everything is bounds-checked,
//! every count is limited before anything is allocated, and nothing panics on
//! damaged input.

use crate::inflate::InflateError;
use crate::texture::{TextureError, unchunk_prefix};
use crate::uasset::{PACKAGE_TAG, Package, PackageError, PropertyReader, Value};

/// Largest element count of any container (vertices, instances, triangles...).
pub const MAX_ELEMENTS: usize = 1 << 22;
/// Largest inflated size of one source model.
pub const MAX_SOURCE_BYTES: usize = 256 << 20;
/// Largest number of source models (levels of detail) read from one package.
pub const MAX_MODELS: usize = 16;
const MAX_ATTRIBUTES: usize = 64;
const MAX_INDICES: usize = 16;
const MAX_NAME: usize = 1 << 10;
/// Largest perimeter contour that is triangulated.
const MAX_POLYGON_SIDES: usize = 512;

/// Ear-clipping triangulation of a planar polygon given in 3D, in the order of
/// its contour: the triangles keep the winding of the contour. A degenerate or
/// non-planar polygon still gets a result (the first vertex is clipped when no
/// ear is found), never an endless loop.
fn triangulate(points: &[[f32; 3]]) -> Vec<[usize; 3]> {
    let n = points.len();
    if n == 3 {
        return vec![[0, 1, 2]];
    }
    let p: Vec<[f64; 3]> = points.iter().map(|v| v.map(f64::from)).collect();
    // Newell's normal picks the plane to project to.
    let mut normal = [0.0f64; 3];
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
        normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
        normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let drop = (0..3)
        .max_by(|&i, &j| normal[i].abs().total_cmp(&normal[j].abs()))
        .unwrap_or(2);
    let (u, v) = ((drop + 1) % 3, (drop + 2) % 3);
    let q: Vec<[f64; 2]> = p.iter().map(|c| [c[u], c[v]]).collect();
    // With the cyclic axes the sign of the 2D area is the sign of the normal's
    // component along the dropped axis.
    let sign = if normal[drop] >= 0.0 { 1.0 } else { -1.0 };
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        ((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])) * sign
    };
    let inside = |a: [f64; 2], b: [f64; 2], c: [f64; 2], t: [f64; 2]| {
        let d = |p: [f64; 2], q: [f64; 2]| {
            (q[0] - p[0]) * (t[1] - p[1]) - (q[1] - p[1]) * (t[0] - p[0])
        };
        let (d1, d2, d3) = (d(a, b) * sign, d(b, c) * sign, d(c, a) * sign);
        d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0
    };
    let mut ring: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    while ring.len() > 3 {
        let m = ring.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
            cross(q[a], q[b], q[c]) >= 0.0
                && !ring.iter().any(|&o| {
                    ![a, b, c].iter().any(|&k| q[k] == q[o]) && inside(q[a], q[b], q[c], q[o])
                })
        });
        let i = ear.unwrap_or(0);
        out.push([ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]]);
        ring.remove(i);
    }
    out.push([ring[0], ring[1], ring[2]]);
    out
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MeshError {
    #[error("the mesh description ends too early")]
    Truncated,
    #[error("a count is above the limit: {0}")]
    Limit(&'static str),
    #[error("unsupported layout: {0}")]
    Unsupported(&'static str),
    #[error("inconsistent mesh: {0}")]
    Inconsistent(&'static str),
    #[error("a name is damaged")]
    Text,
    #[error("no static mesh export in the package")]
    NotAMesh,
    #[error("the package has no mesh source")]
    NoSource,
    #[error("bulk data: {0}")]
    Bulk(#[from] TextureError),
    #[error("package: {0}")]
    Package(#[from] PackageError),
    #[error("inflate: {0}")]
    Inflate(#[from] InflateError),
}

/// The allocation of one element container.
struct Container {
    /// Size of the index space (the highest index plus one, with free slots).
    size: usize,
    /// The allocated indices, ascending.
    present: Vec<u32>,
}

impl Container {
    /// Dense position of each index, `None` for a free slot.
    fn dense(&self) -> Vec<Option<u32>> {
        let mut map = vec![None; self.size];
        for (dense, &id) in self.present.iter().enumerate() {
            map[id as usize] = Some(dense as u32);
        }
        map
    }
}

/// A bounds-checked little-endian cursor.
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], MeshError> {
        let end = self.pos.checked_add(n).ok_or(MeshError::Truncated)?;
        let slice = self.data.get(self.pos..end).ok_or(MeshError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn i32(&mut self) -> Result<i32, MeshError> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn count(&mut self, what: &'static str) -> Result<usize, MeshError> {
        usize::try_from(self.i32()?)
            .ok()
            .filter(|&n| n <= MAX_ELEMENTS)
            .ok_or(MeshError::Limit(what))
    }

    /// An Unreal string: length (negative for UTF-16), characters, NUL.
    fn string(&mut self) -> Result<String, MeshError> {
        let n = self.i32()?;
        if n == 0 {
            return Ok(String::new());
        }
        let length = usize::try_from(n.unsigned_abs()).map_err(|_| MeshError::Text)?;
        if length > MAX_NAME {
            return Err(MeshError::Limit("name"));
        }
        if n > 0 {
            let text = self
                .take(length)?
                .strip_suffix(&[0])
                .ok_or(MeshError::Text)?;
            Ok(text.iter().map(|&b| char::from(b)).collect())
        } else {
            let bytes = self.take(length * 2)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let units = units.strip_suffix(&[0]).ok_or(MeshError::Text)?;
            Ok(String::from_utf16_lossy(units))
        }
    }

    /// An element container: the size of its index space, then one allocation
    /// bit per index in 32-bit words. Elements are serialised only for the
    /// allocated indices, in index order.
    fn container(&mut self, what: &'static str) -> Result<Container, MeshError> {
        let size = self.count(what)?;
        let words = self.take(size.div_ceil(32) * 4)?;
        let mut present = Vec::new();
        for (w, word) in words.as_chunks::<4>().0.iter().enumerate() {
            let mut bits = u32::from_le_bytes(*word);
            while bits != 0 {
                let id = w * 32 + bits.trailing_zeros() as usize;
                if id >= size {
                    return Err(MeshError::Inconsistent("allocation bit past the end"));
                }
                present.push(id as u32);
                bits &= bits - 1;
            }
        }
        Ok(Container { size, present })
    }

    /// `n` records of `size` bytes, checked against the end before reading.
    fn records(&mut self, n: usize, size: usize) -> Result<&'a [u8], MeshError> {
        self.take(n.checked_mul(size).ok_or(MeshError::Limit("records"))?)
    }
}

fn le_i32(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le_f32(b: &[u8], at: usize) -> f32 {
    f32::from_bits(le_i32(b, at) as u32)
}

/// The geometry of one level of detail, in the editor's own frame: Unreal
/// centimetres, Z up, left-handed, front faces clockwise. See [`to_metres`].
#[derive(Debug, Clone, PartialEq)]
pub struct MeshLod {
    /// One position per vertex, centimetres.
    pub positions: Vec<[f32; 3]>,
    /// The vertex each vertex instance (a corner with its own normal and UVs)
    /// belongs to.
    pub instance_vertex: Vec<u32>,
    /// Three vertex instances per triangle.
    pub triangles: Vec<[u32; 3]>,
    /// The polygon group (material slot) of each triangle.
    pub triangle_group: Vec<u32>,
    /// Number of polygons of the source. It equals the number of triangles when
    /// every polygon is a triangle; fewer polygons than triangles means quads or
    /// larger polygons that the editor already triangulated.
    pub polygon_count: usize,
    /// Largest perimeter contour of a polygon (0 when the source keeps only the
    /// triangulation).
    pub max_polygon_sides: usize,
    /// `ImportedMaterialSlotName` of each polygon group.
    pub group_names: Vec<String>,
    /// UV sets: one `[u, v]` per vertex instance, origin at the top left.
    pub uv_sets: Vec<Vec<[f32; 2]>>,
    /// One unit normal per vertex instance, when the mesh has them.
    pub normals: Option<Vec<[f32; 3]>>,
}

/// What an attribute set contributes; everything else is validated and skipped.
#[derive(Default)]
struct Wanted {
    positions: Option<Vec<[f32; 3]>>,
    uv_sets: Vec<Vec<[f32; 2]>>,
    normals: Option<Vec<[f32; 3]>>,
    group_names: Option<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetKind {
    Vertex,
    Instance,
    Edge,
    Polygon,
    Group,
}

/// Size in bytes of one element of an attribute type (Unreal's tuple order:
/// `Vector4`, `Vector`, `Vector2D`, `float`, `int32`, `bool`, `Name`).
fn element_size(kind: i32) -> Option<usize> {
    match kind {
        0 => Some(16),
        1 => Some(12),
        2 => Some(8),
        3 | 4 => Some(4),
        5 => Some(1),
        _ => None,
    }
}

fn floats<const N: usize>(bytes: &[u8], count: usize) -> Vec<[f32; N]> {
    (0..count)
        .map(|i| std::array::from_fn(|k| le_f32(bytes, (i * N + k) * 4)))
        .collect()
}

/// The values of the allocated indices: `v` is either already compact or
/// indexed by element id (free slots included), as `ids` says.
fn pick<T: Clone>(v: Vec<T>, ids: Option<&[u32]>) -> Vec<T> {
    match ids {
        None => v,
        Some(ids) => ids.iter().map(|&i| v[i as usize].clone()).collect(),
    }
}

fn read_set(
    cur: &mut Cursor,
    kind: SetKind,
    container: &Container,
    out: &mut Wanted,
) -> Result<(), MeshError> {
    let n = cur.count("attribute set")?;
    // The attribute arrays hold one value per allocated element, or one per
    // index up to the last allocated one (free slots in between included).
    let compact = n == container.present.len();
    let by_id = container
        .present
        .last()
        .is_some_and(|&last| n == last as usize + 1);
    if !compact && !by_id {
        return Err(MeshError::Inconsistent("attribute set size"));
    }
    let ids = if compact {
        None
    } else {
        Some(container.present.as_slice())
    };
    let attributes = cur.count("attributes")?;
    if attributes > MAX_ATTRIBUTES {
        return Err(MeshError::Limit("attributes"));
    }
    for _ in 0..attributes {
        let name = cur.string()?;
        let name = name.trim();
        let type_index = cur.i32()?;
        if cur.count("attribute")? != n {
            return Err(MeshError::Inconsistent("attribute size"));
        }
        let indices = cur.count("attribute indices")?;
        if indices == 0 || indices > MAX_INDICES {
            return Err(MeshError::Limit("attribute indices"));
        }
        if type_index == 6 {
            // Names: per index a count and that many strings, then a default.
            let mut first = None;
            for index in 0..indices {
                if cur.count("names")? != n {
                    return Err(MeshError::Inconsistent("name attribute size"));
                }
                let mut names = Vec::with_capacity(n.min(1 << 12));
                for _ in 0..n {
                    names.push(cur.string()?);
                }
                if index == 0 {
                    first = Some(names);
                }
            }
            cur.string()?; // default value
            cur.i32()?; // flags
            if kind == SetKind::Group && name == "ImportedMaterialSlotName" {
                out.group_names = first.map(|names| pick(names, ids));
            }
            continue;
        }
        let size = element_size(type_index).ok_or(MeshError::Unsupported("attribute type"))?;
        let mut blocks: Vec<&[u8]> = Vec::with_capacity(indices);
        for _ in 0..indices {
            if usize::try_from(cur.i32()?).ok() != Some(size) {
                return Err(MeshError::Inconsistent("attribute element size"));
            }
            if cur.count("attribute")? != n {
                return Err(MeshError::Inconsistent("attribute size"));
            }
            blocks.push(cur.records(n, size)?);
        }
        // A bool default takes four bytes, every other type its element size.
        cur.take(if type_index == 5 { 4 } else { size })?;
        cur.i32()?; // flags
        match (kind, name, type_index) {
            (SetKind::Vertex, "Position", 1) => {
                out.positions = Some(pick(floats::<3>(blocks[0], n), ids));
            }
            (SetKind::Instance, "TextureCoordinate", 2) => {
                out.uv_sets = blocks
                    .iter()
                    .map(|b| pick(floats::<2>(b, n), ids))
                    .collect();
            }
            (SetKind::Instance, "Normal", 1) => {
                out.normals = Some(pick(floats::<3>(blocks[0], n), ids));
            }
            _ => {}
        }
    }
    Ok(())
}

impl MeshLod {
    /// Parses one inflated source model. Free slots of the containers are
    /// closed up: every index in the result is dense.
    pub fn parse(data: &[u8]) -> Result<Self, MeshError> {
        let mut cur = Cursor { data, pos: 0 };
        let vertices = cur.container("vertices")?;
        let instances = cur.container("vertex instances")?;
        let instance_data = cur.records(instances.present.len(), 4)?;
        let edges = cur.container("edges")?;
        cur.records(edges.present.len(), 8)?;
        let polygons = cur.container("polygons")?;
        // A polygon record is its perimeter contour (an `i32` count and that
        // many vertex-instance indices; 0 when the editor kept only the
        // triangulation, as in the first samples) and then its polygon group.
        let mut polygon_group_raw = Vec::with_capacity(polygons.present.len());
        let mut contours: Vec<Vec<i32>> = Vec::with_capacity(polygons.present.len());
        let mut max_polygon_sides = 0usize;
        for _ in 0..polygons.present.len() {
            let sides = cur.count("polygon contour")?;
            let raw = cur.records(sides, 4)?;
            max_polygon_sides = max_polygon_sides.max(sides);
            contours.push((0..sides).map(|k| le_i32(raw, k * 4)).collect());
            polygon_group_raw.push(cur.i32()?);
        }
        let groups = cur.container("polygon groups")?;
        let mut wanted = Wanted::default();
        for (kind, container) in [
            (SetKind::Vertex, &vertices),
            (SetKind::Instance, &instances),
            (SetKind::Edge, &edges),
            (SetKind::Polygon, &polygons),
            (SetKind::Group, &groups),
        ] {
            read_set(&mut cur, kind, container, &mut wanted)?;
        }
        // Either the editor kept a triangle container (then it follows, and its
        // own, empty, attribute set which is not read) or it kept only the
        // polygon contours and the triangles are derived from them.
        let stored = if cur.pos < data.len() {
            let triangles_in = cur.container("triangles")?;
            let triangle_data = cur.records(triangles_in.present.len(), 16)?;
            Some((triangles_in, triangle_data))
        } else if max_polygon_sides >= 3 {
            None
        } else {
            return Err(MeshError::Truncated);
        };

        let positions = wanted
            .positions
            .ok_or(MeshError::Inconsistent("no positions"))?;
        let group_names = wanted
            .group_names
            .ok_or(MeshError::Inconsistent("no slot names"))?;
        let vertex_dense = vertices.dense();
        let instance_dense = instances.dense();
        let polygon_dense = polygons.dense();
        let group_dense = groups.dense();
        let lookup = |map: &[Option<u32>], raw: i32, what: &'static str| {
            usize::try_from(raw)
                .ok()
                .and_then(|id| map.get(id).copied().flatten())
                .ok_or(MeshError::Inconsistent(what))
        };
        let instance_vertex = (0..instances.present.len())
            .map(|i| lookup(&vertex_dense, le_i32(instance_data, i * 4), "vertex index"))
            .collect::<Result<Vec<u32>, _>>()?;
        // The group of a polygon is the second integer of its record.
        let polygon_group = polygon_group_raw
            .iter()
            .map(|&raw| lookup(&group_dense, raw, "polygon group"))
            .collect::<Result<Vec<u32>, _>>()?;
        let mut triangles = Vec::new();
        let mut triangle_group = Vec::new();
        if let Some((triangles_in, triangle_data)) = stored {
            for t in 0..triangles_in.present.len() {
                let at = t * 16;
                let mut corner = [0u32; 3];
                for (k, slot) in corner.iter_mut().enumerate() {
                    *slot = lookup(
                        &instance_dense,
                        le_i32(triangle_data, at + k * 4),
                        "instance index",
                    )?;
                }
                let polygon = lookup(
                    &polygon_dense,
                    le_i32(triangle_data, at + 12),
                    "polygon index",
                )?;
                triangles.push(corner);
                triangle_group.push(polygon_group[polygon as usize]);
            }
        } else {
            if positions.iter().flatten().any(|v| !v.is_finite()) {
                return Err(MeshError::Inconsistent("non-finite position"));
            }
            for (p, contour) in contours.iter().enumerate() {
                if contour.len() < 3 {
                    return Err(MeshError::Inconsistent("polygon with fewer than 3 sides"));
                }
                if contour.len() > MAX_POLYGON_SIDES {
                    return Err(MeshError::Unsupported("polygon with too many sides"));
                }
                let corners = contour
                    .iter()
                    .map(|&raw| lookup(&instance_dense, raw, "contour instance index"))
                    .collect::<Result<Vec<u32>, _>>()?;
                let points: Vec<[f32; 3]> = corners
                    .iter()
                    .map(|&c| positions[instance_vertex[c as usize] as usize])
                    .collect();
                for [a, b, c] in triangulate(&points) {
                    triangles.push([corners[a], corners[b], corners[c]]);
                    triangle_group.push(polygon_group[p]);
                }
            }
            if triangles.len() > MAX_ELEMENTS {
                return Err(MeshError::Limit("triangles"));
            }
        }
        if positions.iter().flatten().any(|v| !v.is_finite()) {
            return Err(MeshError::Inconsistent("non-finite position"));
        }
        Ok(Self {
            positions,
            instance_vertex,
            triangles,
            triangle_group,
            polygon_count: polygons.present.len(),
            max_polygon_sides,
            group_names,
            uv_sets: wanted.uv_sets,
            normals: wanted.normals,
        })
    }

    /// Vertex indices (not instances) of triangle `t`.
    pub fn triangle_vertices(&self, t: usize) -> Option<[u32; 3]> {
        let corners = self.triangles.get(t)?;
        Some([
            *self.instance_vertex.get(corners[0] as usize)?,
            *self.instance_vertex.get(corners[1] as usize)?,
            *self.instance_vertex.get(corners[2] as usize)?,
        ])
    }
}

/// Converts an Unreal position (centimetres, Z up, left-handed) to the project
/// frame: metres, Z up, right-handed. Y is negated, which turns the clockwise
/// front faces of Unreal into counter-clockwise ones, so the triangle order is
/// kept as it is. A normal is converted with [`to_frame`] (no scale).
pub fn to_metres(p: [f32; 3]) -> [f32; 3] {
    [p[0] * 0.01, -p[1] * 0.01, p[2] * 0.01]
}

/// The direction part of [`to_metres`] (normals and tangents).
pub fn to_frame(v: [f32; 3]) -> [f32; 3] {
    [v[0], -v[1], v[2]]
}

/// Numbers that tell whether a recovered mesh is plausible.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshStats {
    pub vertices: usize,
    pub instances: usize,
    pub triangles: usize,
    pub degenerate: usize,
    pub unused_vertices: usize,
    /// Minimum and maximum corner in metres, project frame.
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub area_m2: f64,
    /// Signed volume of the mesh as a closed surface; positive when the front
    /// faces point outwards.
    pub volume_m3: f64,
    pub triangles_per_group: Vec<usize>,
    pub uv_range: Option<([f32; 2], [f32; 2])>,
    /// Smallest and largest length of the normals, when present.
    pub normal_length: Option<(f32, f32)>,
}

impl MeshLod {
    pub fn stats(&self) -> MeshStats {
        let metres: Vec<[f32; 3]> = self.positions.iter().copied().map(to_metres).collect();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in &metres {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        if metres.is_empty() {
            min = [0.0; 3];
            max = [0.0; 3];
        }
        let mut used = vec![false; metres.len()];
        let (mut area, mut volume, mut degenerate) = (0.0f64, 0.0f64, 0usize);
        let mut per_group = vec![0usize; self.group_names.len()];
        for t in 0..self.triangles.len() {
            if let Some(g) = self.triangle_group.get(t)
                && let Some(c) = per_group.get_mut(*g as usize)
            {
                *c += 1;
            }
            let Some(v) = self.triangle_vertices(t) else {
                continue;
            };
            for &i in &v {
                if let Some(u) = used.get_mut(i as usize) {
                    *u = true;
                }
            }
            let (Some(a), Some(b), Some(c)) = (
                metres.get(v[0] as usize),
                metres.get(v[1] as usize),
                metres.get(v[2] as usize),
            ) else {
                continue;
            };
            let a = a.map(f64::from);
            let b = b.map(f64::from);
            let c = c.map(f64::from);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            let twice = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
            if twice <= 1e-12 {
                degenerate += 1;
            }
            area += 0.5 * twice;
            volume += (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0;
        }
        let uv_range = self.uv_sets.first().and_then(|set| {
            let first = *set.first()?;
            Some(set.iter().fold((first, first), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            }))
        });
        let normal_length = self.normals.as_ref().and_then(|n| {
            let lengths = n
                .iter()
                .map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
            lengths.fold(None, |acc: Option<(f32, f32)>, l| match acc {
                None => Some((l, l)),
                Some((lo, hi)) => Some((lo.min(l), hi.max(l))),
            })
        });
        MeshStats {
            vertices: self.positions.len(),
            instances: self.instance_vertex.len(),
            triangles: self.triangles.len(),
            degenerate,
            unused_vertices: used.iter().filter(|u| !**u).count(),
            bbox_min: min,
            bbox_max: max,
            area_m2: area,
            volume_m3: volume,
            triangles_per_group: per_group,
            uv_range,
            normal_length,
        }
    }

    /// The mesh as a Wavefront OBJ in the project frame (metres, Z up,
    /// right-handed), for a quick look in any viewer. Not part of any package.
    pub fn to_obj(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        for p in &self.positions {
            let m = to_metres(*p);
            let _ = writeln!(out, "v {:.5} {:.5} {:.5}", m[0], m[1], m[2]);
        }
        for t in 0..self.triangles.len() {
            if let Some(v) = self.triangle_vertices(t) {
                let _ = writeln!(out, "f {} {} {}", v[0] + 1, v[1] + 1, v[2] + 1);
            }
        }
        out
    }
}

/// One material slot of a `StaticMesh`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialSlot {
    pub slot_name: String,
    pub imported_slot_name: String,
    /// Package and object name of the material, when it is an import.
    pub material: Option<String>,
}

/// The `StaticMaterials` of the mesh export: the slot names and the materials
/// they point to, in slot order.
pub fn material_slots(package: &Package, data: &[u8]) -> Result<Vec<MaterialSlot>, MeshError> {
    let export = package
        .exports
        .iter()
        .find(|e| package.export_class(e) == Some("StaticMesh"))
        .ok_or(MeshError::NotAMesh)?;
    let end = export
        .serial_offset
        .checked_add(export.serial_size)
        .filter(|&e| e <= data.len())
        .ok_or(PackageError::Table("export range"))?;
    let (props, _) = PropertyReader::new(package, data).read(export.serial_offset, end)?;
    let mut slots = Vec::new();
    for item in props.array("StaticMaterials") {
        let Value::Struct(s) = item else { continue };
        let material = s.object("MaterialInterface").and_then(|index| {
            let import = package.import(index)?;
            let owner = package.import_package(index).unwrap_or("");
            Some(format!("{owner}.{}", import.name))
        });
        slots.push(MaterialSlot {
            slot_name: s.name("MaterialSlotName").unwrap_or_default().to_string(),
            imported_slot_name: s
                .name("ImportedMaterialSlotName")
                .unwrap_or_default()
                .to_string(),
            material,
        });
    }
    Ok(slots)
}

/// Reads every source model of a mesh package (`data` is the whole file): the
/// chunked zlib blocks that follow the exports, one per level of detail.
pub fn source_models(package: &Package, data: &[u8]) -> Result<Vec<MeshLod>, MeshError> {
    if !package
        .exports
        .iter()
        .any(|e| package.export_class(e) == Some("StaticMesh"))
    {
        return Err(MeshError::NotAMesh);
    }
    let mut region = data
        .get(package.exports_end()..)
        .ok_or(PackageError::Table("bulk data"))?;
    let tag = PACKAGE_TAG.to_le_bytes();
    let mut models = Vec::new();
    while region.starts_with(&tag) && region.get(4..8) == Some(&[0, 0, 0, 0]) {
        if models.len() == MAX_MODELS {
            return Err(MeshError::Limit("source models"));
        }
        let (inflated, used) = unchunk_prefix(region, MAX_SOURCE_BYTES)?;
        models.push(MeshLod::parse(&inflated)?);
        region = region.get(used..).ok_or(MeshError::Truncated)?;
    }
    if models.is_empty() {
        return Err(MeshError::NoSource);
    }
    Ok(models)
}

/// The first source model (level of detail 0) of a mesh package and whether
/// the package holds more levels of detail (which are not parsed).
pub fn first_source_model(package: &Package, data: &[u8]) -> Result<(MeshLod, bool), MeshError> {
    if !package
        .exports
        .iter()
        .any(|e| package.export_class(e) == Some("StaticMesh"))
    {
        return Err(MeshError::NotAMesh);
    }
    let region = data
        .get(package.exports_end()..)
        .ok_or(PackageError::Table("bulk data"))?;
    let tag = PACKAGE_TAG.to_le_bytes();
    if !(region.starts_with(&tag) && region.get(4..8) == Some(&[0, 0, 0, 0])) {
        return Err(MeshError::NoSource);
    }
    let (inflated, used) = unchunk_prefix(region, MAX_SOURCE_BYTES)?;
    let lod = MeshLod::parse(&inflated)?;
    let rest = region.get(used..).ok_or(MeshError::Truncated)?;
    let more = rest.starts_with(&tag) && rest.get(4..8) == Some(&[0, 0, 0, 0]);
    Ok((lod, more))
}

// The fixture builder is shared with the integration tests.
#[cfg(test)]
#[path = "../tests/common/mesh_source.rs"]
pub(crate) mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture::{tetra, tetra_sparse};
    use super::*;

    #[test]
    fn parses_a_hand_built_mesh() {
        let lod = MeshLod::parse(&tetra()).unwrap();
        assert_eq!(lod.positions.len(), 4);
        assert_eq!(lod.triangles.len(), 4);
        assert_eq!(lod.instance_vertex.len(), 12);
        assert_eq!(lod.group_names, ["slot_a", "slot_b"]);
        assert_eq!(lod.triangle_group, [0, 0, 1, 1]);
        assert_eq!(lod.uv_sets.len(), 1);
        assert_eq!(lod.normals.as_ref().map(Vec::len), Some(12));
        assert_eq!(lod.triangle_vertices(3), Some([1, 3, 2]));
    }

    #[test]
    fn a_polygon_saved_without_triangles_is_triangulated() {
        let lod = MeshLod::parse(&fixture::quad_contour_only()).unwrap();
        assert_eq!((lod.polygon_count, lod.max_polygon_sides), (1, 4));
        assert_eq!(lod.triangles.len(), 2);
        assert_eq!(lod.triangle_group, [0, 0]);
        let s = lod.stats();
        // 1 m x 1 m, facing up after the frame conversion (winding kept).
        assert!((s.area_m2 - 1.0).abs() < 1e-9, "{}", s.area_m2);
        let t = lod.triangle_vertices(0).unwrap();
        let p: Vec<[f32; 3]> = t
            .iter()
            .map(|&v| to_metres(lod.positions[v as usize]))
            .collect();
        let nz =
            (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        assert!(nz > 0.0, "counter-clockwise from above");
        // Every cut is a typed error: with no contours the missing triangle
        // container would be a truncation, not an empty mesh.
        let full = fixture::quad_contour_only();
        for end in 0..full.len() {
            assert!(MeshLod::parse(&full[..end]).is_err(), "cut at {end}");
        }
    }

    #[test]
    fn a_missing_triangle_container_without_contours_is_truncation() {
        let full = tetra();
        // Cut right after the group attribute set: contours of the tetrahedron
        // are empty, so there is nothing to triangulate.
        let at = full.len() - (4 + 4 * 16 + 4 + 8);
        assert_eq!(MeshLod::parse(&full[..at]), Err(MeshError::Truncated));
    }

    #[test]
    fn ear_clipping_covers_a_concave_polygon_exactly() {
        // An L shape in the XY plane, counter-clockwise: area 3.
        let l = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ];
        for points in [l.to_vec(), l.iter().rev().copied().collect::<Vec<_>>()] {
            let tris = triangulate(&points);
            assert_eq!(tris.len(), 4);
            let area: f64 = tris
                .iter()
                .map(|t| {
                    let (a, b, c) = (points[t[0]], points[t[1]], points[t[2]]);
                    f64::from(((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs())
                        / 2.0
                })
                .sum();
            assert!((area - 3.0).abs() < 1e-9, "{area}");
        }
        // A degenerate polygon ends without looping forever.
        assert_eq!(triangulate(&[[0.0; 3]; 7]).len(), 5);
    }

    #[test]
    fn stats_of_the_tetrahedron_are_those_of_a_one_metre_corner() {
        let s = MeshLod::parse(&tetra()).unwrap().stats();
        assert_eq!(s.degenerate, 0);
        assert_eq!(s.unused_vertices, 0);
        assert!((s.volume_m3 - 1.0 / 6.0).abs() < 1e-9, "{}", s.volume_m3);
        assert!(s.volume_m3 > 0.0);
        assert!((s.area_m2 - (1.5 + 3f64.sqrt() / 2.0)).abs() < 1e-6);
        assert_eq!(s.bbox_min, [0.0, -1.0, 0.0]);
        assert_eq!(s.bbox_max, [1.0, 0.0, 1.0]);
        assert_eq!(s.triangles_per_group, [2, 2]);
        assert_eq!(s.normal_length, Some((1.0, 1.0)));
    }

    #[test]
    fn strings_are_read_in_latin_and_utf16() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&3i32.to_le_bytes());
        bytes.extend_from_slice(b"ab\0");
        bytes.extend_from_slice(&(-3i32).to_le_bytes());
        for unit in [0x61u16, 0x20ac, 0] {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let mut cur = Cursor {
            data: &bytes,
            pos: 0,
        };
        assert_eq!(cur.string().unwrap(), "ab");
        assert_eq!(cur.string().unwrap(), "a\u{20ac}");
        assert!(cur.string().is_err());
    }

    #[test]
    fn conversion_negates_y_and_scales() {
        assert_eq!(to_metres([100.0, 50.0, 200.0]), [1.0, -0.5, 2.0]);
        assert_eq!(to_frame([0.0, 1.0, 0.0]), [0.0, -1.0, 0.0]);
    }

    #[test]
    fn obj_has_one_line_per_vertex_and_triangle() {
        let obj = MeshLod::parse(&tetra()).unwrap().to_obj();
        assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 4);
        assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), 4);
    }

    #[test]
    fn every_truncation_is_a_typed_error() {
        let full = tetra();
        for end in 0..full.len() - 8 {
            assert!(MeshLod::parse(&full[..end]).is_err(), "cut at {end}");
        }
    }

    #[test]
    fn every_single_byte_corruption_ends_without_panic() {
        let full = tetra();
        for at in 0..full.len() {
            for value in [0u8, 0x7f, 0xff] {
                let mut bad = full.clone();
                bad[at] = value;
                let _ = MeshLod::parse(&bad);
            }
        }
    }

    #[test]
    fn rejects_huge_counts_before_allocating() {
        let mut data = tetra();
        data[..4].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(matches!(MeshLod::parse(&data), Err(MeshError::Limit(_))));
        data[..4].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(MeshLod::parse(&data).is_err());
    }

    #[test]
    fn rejects_out_of_range_indices() {
        let mut data = tetra();
        // First vertex instance points to vertex 9.
        let at = 4 + 4 + 4 + 4;
        data[at..at + 4].copy_from_slice(&9i32.to_le_bytes());
        assert!(matches!(
            MeshLod::parse(&data),
            Err(MeshError::Inconsistent(_))
        ));
    }

    #[test]
    fn free_slots_are_closed_up() {
        let dense = MeshLod::parse(&tetra()).unwrap();
        // Free slots at the end of the edges, and holes among the vertices.
        let trailing = MeshLod::parse(&tetra_sparse(&[0, 1, 2, 3], 4, 70)).unwrap();
        let holes = MeshLod::parse(&tetra_sparse(&[0, 2, 3, 6], 7, 6)).unwrap();
        assert_eq!(trailing, dense);
        assert_eq!(holes, dense);
    }

    #[test]
    fn attributes_indexed_by_id_skip_the_free_slots() {
        let dense = MeshLod::parse(&tetra()).unwrap();
        let holes = MeshLod::parse(&fixture::tetra_by_id(&[0, 2, 3, 6], 9)).unwrap();
        assert_eq!(holes, dense);
        // A count that is neither compact nor up to the last id is refused.
        let mut bad = fixture::tetra_by_id(&[0, 2, 3, 6], 9);
        let at = bad.windows(9).position(|w| w == b"Position\x20").unwrap();
        let set = at - 4 - 4 - 4; // size field of the set, `attributes`, string length
        assert_eq!(i32::from_le_bytes(bad[set..set + 4].try_into().unwrap()), 7);
        bad[set..set + 4].copy_from_slice(&5i32.to_le_bytes());
        assert!(matches!(
            MeshLod::parse(&bad),
            Err(MeshError::Inconsistent(_))
        ));
    }

    #[test]
    fn rejects_an_allocation_bit_past_the_end() {
        let mut data = tetra();
        data[4..8].copy_from_slice(&0b1_0111u32.to_le_bytes());
        assert!(matches!(
            MeshLod::parse(&data),
            Err(MeshError::Inconsistent(_))
        ));
    }

    #[test]
    fn rejects_a_reference_to_a_free_slot() {
        let mut data = tetra_sparse(&[0, 1, 2, 3], 5, 6);
        // The instances point to vertex 3; free it from the vertex container.
        data[4..8].copy_from_slice(&0b0_0111u32.to_le_bytes());
        assert!(MeshLod::parse(&data).is_err());
    }

    #[test]
    fn rejects_non_finite_positions() {
        let mut data = tetra();
        let at = data.windows(9).position(|w| w == b"Position\x20").unwrap();
        // name, NUL, type, count, indices, size, count, then the first float.
        let first = at + 10 + 4 * 5;
        data[first..first + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(matches!(
            MeshLod::parse(&data),
            Err(MeshError::Inconsistent(_))
        ));
    }
}
