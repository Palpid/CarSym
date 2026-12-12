//! A hand-built serialised mesh description (a tetrahedron), shared by the unit
//! tests of `src/mesh.rs` and the integration tests. Nothing here comes from the
//! CARLA content.
#![allow(dead_code)]

/// Builds a serialised mesh description by hand.
pub struct Builder {
    pub out: Vec<u8>,
}

impl Builder {
    pub fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f32s(&mut self, v: &[f32]) {
        for x in v {
            self.out.extend_from_slice(&x.to_le_bytes());
        }
    }
    pub fn string(&mut self, s: &str) {
        self.i32(s.len() as i32 + 1);
        self.out.extend_from_slice(s.as_bytes());
        self.out.push(0);
    }
    /// A container of `size` slots of which only `present` are allocated.
    pub fn sparse(&mut self, size: usize, present: &[usize]) {
        self.i32(size as i32);
        let mut words = vec![0u32; size.div_ceil(32)];
        for &id in present {
            words[id / 32] |= 1 << (id % 32);
        }
        for w in words {
            self.out.extend_from_slice(&w.to_le_bytes());
        }
    }
    pub fn container(&mut self, n: usize) {
        self.i32(n as i32);
        let mut left = n;
        while left > 0 {
            let bits = left.min(32);
            let word = if bits == 32 {
                u32::MAX
            } else {
                (1u32 << bits) - 1
            };
            self.out.extend_from_slice(&word.to_le_bytes());
            left -= bits;
        }
    }
    /// A numeric attribute with one index.
    pub fn attribute(&mut self, name: &str, kind: i32, size: usize, n: usize, data: &[u8]) {
        self.string(name);
        self.i32(kind);
        self.i32(n as i32);
        self.i32(1);
        self.i32(size as i32);
        self.i32(n as i32);
        self.out.extend_from_slice(data);
        self.out
            .extend(std::iter::repeat_n(0u8, if kind == 5 { 4 } else { size }));
        self.i32(1);
    }
    pub fn bytes(f: &[f32]) -> Vec<u8> {
        f.iter().flat_map(|x| x.to_le_bytes()).collect()
    }
}

/// A unit tetrahedron-like solid of two triangles per face is overkill:
/// four vertices, four triangles, flat shading (each triangle owns its
/// three vertex instances), two material slots.
pub fn tetra() -> Vec<u8> {
    tetra_sparse(&[0, 1, 2, 3], 4, 6)
}

/// The same solid with its vertices at the given ids of a container of
/// `vertex_size` slots and an edge container of `edge_size` slots.
pub fn tetra_sparse(vertex_ids: &[usize; 4], vertex_size: usize, edge_size: usize) -> Vec<u8> {
    tetra_full(vertex_ids, vertex_size, edge_size, 1)
}

/// The same solid with `per_polygon` triangles in every polygon (1, 2 or 4):
/// two triangles per polygon make quads, four make one polygon with 4 sides
/// worth of triangles. The slot of a polygon is 0 for the first half, else 1.
pub fn tetra_polygons(per_polygon: usize) -> Vec<u8> {
    tetra_full(&[0, 1, 2, 3], 4, 6, per_polygon)
}

/// The same solid with holes among the vertex ids whose position array is
/// indexed by id (free slots hold garbage), as some real meshes store it.
pub fn tetra_by_id(vertex_ids: &[usize; 4], vertex_size: usize) -> Vec<u8> {
    tetra_build(vertex_ids, vertex_size, 6, 1, true)
}

fn tetra_full(
    vertex_ids: &[usize; 4],
    vertex_size: usize,
    edge_size: usize,
    per_polygon: usize,
) -> Vec<u8> {
    tetra_build(vertex_ids, vertex_size, edge_size, per_polygon, false)
}

fn tetra_build(
    vertex_ids: &[usize; 4],
    vertex_size: usize,
    edge_size: usize,
    per_polygon: usize,
    by_id: bool,
) -> Vec<u8> {
    let polygons = 4 / per_polygon;
    let positions: [[f32; 3]; 4] = [
        [0.0, 0.0, 0.0],
        [100.0, 0.0, 0.0],
        [0.0, 100.0, 0.0],
        [0.0, 0.0, 100.0],
    ];
    // Outward faces are clockwise in the editor frame.
    let faces: [[i32; 3]; 4] = [[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]];
    let mut b = Builder { out: Vec::new() };
    b.sparse(vertex_size, vertex_ids);
    b.container(12);
    for f in faces {
        for v in f {
            b.i32(vertex_ids[v as usize] as i32);
        }
    }
    b.sparse(edge_size, &[0, 1, 2, 3, 4, 5]);
    for _ in 0..6 {
        b.i32(0);
        b.i32(1);
    }
    b.container(polygons);
    for p in 0..polygons {
        b.i32(0);
        b.i32(i32::from(p * per_polygon >= 2));
    }
    b.container(2);
    // vertex set
    if by_id {
        let last = vertex_ids.iter().max().unwrap() + 1;
        let mut by_id = vec![[7777.0f32; 3]; last];
        for (v, id) in vertex_ids.iter().enumerate() {
            by_id[*id] = positions[v];
        }
        b.i32(last as i32);
        b.i32(1);
        b.attribute("Position ", 1, 12, last, &Builder::bytes(&by_id.concat()));
    } else {
        b.i32(4);
        b.i32(1);
        b.attribute("Position ", 1, 12, 4, &Builder::bytes(&positions.concat()));
    }
    // instance set
    b.i32(12);
    b.i32(2);
    let uv: Vec<f32> = (0..12).flat_map(|i| [i as f32 / 12.0, 0.5]).collect();
    b.attribute("TextureCoordinate", 2, 8, 12, &Builder::bytes(&uv));
    let normals: Vec<f32> = (0..12).flat_map(|_| [0.0, 0.0, 1.0]).collect();
    b.attribute("Normal", 1, 12, 12, &Builder::bytes(&normals));
    // edge set, polygon set (empty)
    b.i32(6);
    b.i32(1);
    b.attribute("IsHard", 5, 1, 6, &[1; 6]);
    b.i32(polygons as i32);
    b.i32(0);
    // group set
    b.i32(2);
    b.i32(1);
    b.string("ImportedMaterialSlotName");
    b.i32(6);
    b.i32(2);
    b.i32(1);
    b.i32(2);
    b.string("slot_a");
    b.string("slot_b");
    b.string("None");
    b.i32(0);
    // triangles
    b.container(4);
    for t in 0..4 {
        b.i32(3 * t);
        b.i32(3 * t + 1);
        b.i32(3 * t + 2);
        b.i32(t / per_polygon as i32);
    }
    b.i32(4);
    b.i32(0);
    b.out
}

/// A mesh the editor saved with polygon contours and no triangle container: one
/// square polygon (4 sides, clockwise seen from above in the editor frame) of
/// 100 cm, in one slot.
pub fn quad_contour_only() -> Vec<u8> {
    // Clockwise seen from +Z in the editor frame (left-handed), normal up.
    let positions: [[f32; 3]; 4] = [
        [0.0, 0.0, 0.0],
        [0.0, 100.0, 0.0],
        [100.0, 100.0, 0.0],
        [100.0, 0.0, 0.0],
    ];
    let mut b = Builder { out: Vec::new() };
    b.container(4);
    b.container(4);
    for v in 0..4 {
        b.i32(v);
    }
    b.container(4);
    for e in 0..4 {
        b.i32(e);
        b.i32((e + 1) % 4);
    }
    b.container(1);
    b.i32(4);
    for c in 0..4 {
        b.i32(c);
    }
    b.i32(0);
    b.container(1);
    b.i32(4);
    b.i32(1);
    b.attribute("Position ", 1, 12, 4, &Builder::bytes(&positions.concat()));
    b.i32(4);
    b.i32(2);
    let uv: Vec<f32> = (0..4).flat_map(|i| [i as f32 / 4.0, 0.5]).collect();
    b.attribute("TextureCoordinate", 2, 8, 4, &Builder::bytes(&uv));
    let normals: Vec<f32> = (0..4).flat_map(|_| [0.0, 0.0, 1.0]).collect();
    b.attribute("Normal", 1, 12, 4, &Builder::bytes(&normals));
    b.i32(4);
    b.i32(0);
    b.i32(1);
    b.i32(0);
    b.i32(1);
    b.i32(1);
    b.string("ImportedMaterialSlotName");
    b.i32(6);
    b.i32(1);
    b.i32(1);
    b.i32(1);
    b.string("slot_a");
    b.string("None");
    b.i32(0);
    b.out
}
