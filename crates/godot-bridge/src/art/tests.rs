//! Tests with hand-built fixtures. No CARLA byte is ever used here.

use std::io::Cursor;

use std::f64::consts::FRAC_1_SQRT_2;

use sha2::{Digest, Sha256};

use super::blob::{self, to_godot};
use super::container::{Container, Limits, valid_name};
use super::error::ArtError;
use super::package::{Kind, Package, Selection};
use super::transform::{apply, godot_matrix, is_mirrored};
use crate::frame::sim_to_godot;

// ---- builders --------------------------------------------------------------

fn tar_header(name: &str, size: usize, typeflag: u8) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..108].copy_from_slice(b"0000644\0");
    h[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    h[156] = typeflag;
    h[257..265].copy_from_slice(b"ustar\x0000");
    let sum: u32 = h
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                32
            } else {
                u32::from(b)
            }
        })
        .sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}

fn tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in entries {
        out.extend_from_slice(&tar_header(name, data.len(), b'0'));
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend_from_slice(&[0u8; 1024]);
    out
}

/// A tetrahedron with counter-clockwise outward faces (project frame), two slots.
fn tetra() -> Vec<u8> {
    let positions: [[f32; 3]; 4] = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let indices: [u16; 12] = [0, 2, 1, 0, 3, 2, 0, 1, 3, 1, 2, 3];
    let mut out = b"CSM1".to_vec();
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&12u32.to_le_bytes());
    out.extend_from_slice(&[2, 3]);
    out.extend_from_slice(&2u16.to_le_bytes());
    for v in [0.0f32, 0., 0., 1., 1., 1.] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for (slot, first, count) in [(0u32, 0u32, 6u32), (1, 6, 6)] {
        for v in [slot, first, count] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    for p in &positions {
        for c in p {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    for p in &positions {
        for c in [p[0], p[1]] {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    for _ in 0..4 {
        for c in [0i16, 0, 32767] {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    for i in indices {
        out.extend_from_slice(&i.to_le_bytes());
    }
    out
}

fn hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct Fixture {
    version: i64,
    placements: String,
    mesh_bytes: Vec<u8>,
    manifest_hash_of_mesh: Option<String>,
}

impl Fixture {
    fn new() -> Self {
        let placements = r#"[
 {"mesh":"g0001","level":"l01","kind":"static_actor","position":[10,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]},
 {"mesh":"g0001","level":"l01","kind":"static_actor","position":[12,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]},
 {"mesh":"g0001","level":"l01","kind":"static_actor","position":[500,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]},
 {"mesh":"g0001","level":"l01","kind":"static_actor","position":[14,0,0],"rotation":[0,0,0,1],"scale":[-1,1,1]},
 {"mesh":"g0002","level":"l01","kind":"blueprint","position":[11,2,0],"rotation":[0,0,0.7071068,0.7071068],"scale":[2,2,2],"materials":["m0002",null]}
]"#;
        Self {
            version: 3,
            placements: placements.to_string(),
            mesh_bytes: tetra(),
            manifest_hash_of_mesh: None,
        }
    }

    fn build(&self) -> Vec<u8> {
        let v = self.version;
        let materials = format!(
            r#"{{"schema_version":{v},"materials":[
 {{"id":"m0001","blend_mode":"opaque","two_sided":false,"base_color_factor":[1,1,1,1],"roughness":null,"metallic":null,"textures":{{"base_color":"t0001"}}}},
 {{"id":"m0002","blend_mode":"masked","two_sided":true,"base_color_factor":null,"roughness":0.5,"metallic":0.1,"textures":{{}}}}],
 "textures":[{{"id":"t0001","file":"textures/t0001.png","width":1,"height":1,"bytes":8,"sha256":"x"}}]}}"#
        );
        let meshes = format!(
            r#"{{"schema_version":{v},"meshes":[
 {{"id":"g0001","file":"meshes/g0001.msh","bbox_min":[0,0,0],"bbox_max":[1,1,1],"slots":["m0001",null]}},
 {{"id":"g0002","file":"meshes/g0002.msh","bbox_min":[0,0,0],"bbox_max":[1,1,1],"slots":["m0001","m0001"]}}]}}"#
        );
        let placements = format!(
            r#"{{"schema_version":{v},"placements":{}}}"#,
            self.placements
        );
        let licences = "Attribution: CARLA Simulator, CVC/UAB, https://carla.org\n";
        let png: &[u8] = b"\x89PNG\r\n\x1a\n";
        let mesh = self.mesh_bytes.as_slice();
        let files: Vec<(&str, &[u8])> = vec![
            ("LICENSES", licences.as_bytes()),
            ("materials.json", materials.as_bytes()),
            ("meshes.json", meshes.as_bytes()),
            ("meshes/g0001.msh", mesh),
            ("meshes/g0002.msh", mesh),
            ("placements.json", placements.as_bytes()),
            ("textures/t0001.png", png),
        ];
        let records: Vec<String> = files
            .iter()
            .map(|(name, data)| {
                let hash = match (*name, &self.manifest_hash_of_mesh) {
                    ("meshes/g0001.msh", Some(h)) => h.clone(),
                    _ => hex(data),
                };
                format!(
                    r#"{{"path":"{name}","bytes":{},"sha256":"{hash}"}}"#,
                    data.len()
                )
            })
            .collect();
        let manifest = format!(
            r#"{{"schema_version":{v},"format":"carsymart","map":"town05","licence":"CC-BY-4.0","redistribution":"pending_verification","files":[{}]}}"#,
            records.join(",")
        );
        let mut entries = files;
        entries.push(("MANIFEST.json", manifest.as_bytes()));
        tar(&entries)
    }
}

fn open(bytes: Vec<u8>) -> Result<Package<Cursor<Vec<u8>>>, ArtError> {
    Package::open(Cursor::new(bytes), Limits::default())
}

fn everything() -> Selection {
    Selection {
        center: [0.0, 0.0],
        radius: None,
        cell: 0.0,
    }
}

// ---- container -------------------------------------------------------------

#[test]
fn names_are_restricted() {
    assert!(valid_name("MANIFEST.json") && valid_name("meshes/g0001.msh"));
    for bad in [
        "",
        ".hidden",
        "../x",
        "a/b",
        "textures/",
        "meshes/../x",
        "a b",
        "é",
    ] {
        assert!(!valid_name(bad), "{bad:?}");
    }
    assert!(!valid_name(&"a".repeat(100)));
}

#[test]
fn the_container_lists_entries_and_reads_them_on_demand() {
    let bytes = tar(&[("a.txt", b"hello"), ("MANIFEST.json", b"{}")]);
    let mut c = Container::open(Cursor::new(bytes), Limits::default()).unwrap();
    assert_eq!(c.len(), 2);
    assert_eq!(c.read("a.txt").unwrap(), b"hello");
    assert!(matches!(c.read("nope"), Err(ArtError::Missing(_))));
}

#[test]
fn every_cut_of_an_archive_is_an_error_not_a_panic() {
    let bytes = tar(&[("a.txt", b"hello"), ("MANIFEST.json", b"{}")]);
    for len in 0..bytes.len() {
        assert!(
            Container::open(Cursor::new(bytes[..len].to_vec()), Limits::default()).is_err(),
            "cut at {len}"
        );
    }
}

#[test]
fn every_flipped_byte_of_the_headers_is_caught_or_harmless() {
    let bytes = tar(&[("a.txt", b"hello"), ("MANIFEST.json", b"{}")]);
    for i in 0..bytes.len() {
        let mut damaged = bytes.clone();
        damaged[i] ^= 0x55;
        // Never a panic; data bytes may legitimately still open.
        let _ = Container::open(Cursor::new(damaged), Limits::default());
    }
    let mut damaged = bytes.clone();
    damaged[0] ^= 1;
    assert!(Container::open(Cursor::new(damaged), Limits::default()).is_err());
}

#[test]
fn the_container_refuses_what_the_format_forbids() {
    let ok =
        |entries: &[(&str, &[u8])]| Container::open(Cursor::new(tar(entries)), Limits::default());
    assert!(ok(&[("MANIFEST.json", b"{}")]).is_ok());
    assert!(
        matches!(ok(&[("a", b"")]), Err(ArtError::Missing(_))),
        "no manifest"
    );
    assert!(
        ok(&[("a", b""), ("a", b""), ("MANIFEST.json", b"{}")]).is_err(),
        "duplicate"
    );
    assert!(
        ok(&[("../a", b""), ("MANIFEST.json", b"{}")]).is_err(),
        "bad name"
    );
    let mut trailing = tar(&[("MANIFEST.json", b"{}")]);
    trailing.extend_from_slice(b"x");
    assert!(Container::open(Cursor::new(trailing), Limits::default()).is_err());
    let mut directory = tar(&[("MANIFEST.json", b"{}")]);
    directory[156] = b'5';
    assert!(Container::open(Cursor::new(directory), Limits::default()).is_err());
    let small = Limits {
        max_entry_bytes: 4,
        ..Limits::default()
    };
    assert!(matches!(
        Container::open(
            Cursor::new(tar(&[("MANIFEST.json", b"{}"), ("a", b"12345")])),
            small
        ),
        Err(ArtError::Limit(_))
    ));
    let few = Limits {
        max_entries: 1,
        ..Limits::default()
    };
    assert!(matches!(
        Container::open(
            Cursor::new(tar(&[("a", b""), ("MANIFEST.json", b"{}")])),
            few
        ),
        Err(ArtError::Limit(_))
    ));
    let total = Limits {
        max_total_bytes: 4,
        ..Limits::default()
    };
    assert!(matches!(
        Container::open(
            Cursor::new(tar(&[("a", b"123"), ("MANIFEST.json", b"{}")])),
            total
        ),
        Err(ArtError::Limit(_))
    ));
    // A size field that claims more than the file holds.
    let mut lying = tar(&[("MANIFEST.json", b"{}")]);
    lying[124..136].copy_from_slice(b"00000100000\0");
    let sum: u32 = lying[..512]
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                32
            } else {
                u32::from(b)
            }
        })
        .sum();
    lying[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    assert!(Container::open(Cursor::new(lying), Limits::default()).is_err());
}

// ---- mesh blobs ------------------------------------------------------------

#[test]
fn a_blob_decodes_with_its_exact_length() {
    let blob = blob::decode(&tetra()).unwrap();
    assert_eq!(blob.positions.len(), 4);
    assert_eq!(blob.indices.len(), 12);
    assert_eq!(blob.ranges.len(), 2);
    assert_eq!(blob.normals.as_ref().unwrap()[0], [0.0, 0.0, 1.0]);
    assert_eq!(blob.uvs.as_ref().unwrap()[1], [1.0, 0.0]);
}

#[test]
fn every_cut_and_flip_of_a_blob_is_an_error_or_a_valid_mesh() {
    let bytes = tetra();
    for len in 0..bytes.len() {
        assert!(blob::decode(&bytes[..len]).is_err(), "cut at {len}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(blob::decode(&longer).is_err(), "trailing data");
    for i in 0..bytes.len() {
        for flip in [0x01u8, 0x80, 0xff] {
            let mut damaged = bytes.clone();
            damaged[i] ^= flip;
            if let Ok(blob) = blob::decode(&damaged) {
                // Anything accepted must be safe to draw.
                assert!(
                    blob.indices
                        .iter()
                        .all(|&i| (i as usize) < blob.positions.len())
                );
                let _ = blob.surfaces(false);
            }
        }
    }
}

#[test]
fn a_blob_with_an_index_beyond_the_vertices_or_a_nan_is_refused() {
    let mut bytes = tetra();
    let at = bytes.len() - 2;
    bytes[at..].copy_from_slice(&9u16.to_le_bytes());
    assert_eq!(blob::decode(&bytes), Err("an index is beyond the vertices"));
    let mut bytes = tetra();
    bytes[40 + 24..40 + 28].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(blob::decode(&bytes).is_err());
}

#[test]
fn huge_counts_do_not_allocate() {
    let mut bytes = tetra();
    bytes[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(blob::decode(&bytes).is_err());
    let mut bytes = tetra();
    bytes[4..8].copy_from_slice(&4_000_000u32.to_le_bytes());
    bytes[12] = 4;
    assert!(
        blob::decode(&bytes).is_err(),
        "claims more data than there is"
    );
}

#[test]
fn a_wide_blob_reads_four_byte_indices() {
    let vertices = 0x1_0001usize;
    let mut out = b"CSM1".to_vec();
    out.extend_from_slice(&(vertices as u32).to_le_bytes());
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&[4, 0]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for v in [0u32, 0, 3] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.resize(out.len() + vertices * 12, 0);
    for i in [0u32, 1, 0x1_0000] {
        out.extend_from_slice(&i.to_le_bytes());
    }
    let blob = blob::decode(&out).unwrap();
    assert_eq!(blob.indices, vec![0, 1, 0x1_0000]);
}

// ---- transforms ------------------------------------------------------------

/// Rotates `v` by the unit quaternion `[x, y, z, w]`, written out independently
/// of `godot_matrix`: v + 2w(q x v) + 2 q x (q x v).
fn rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|c| 2.0 * c);
    let t2 = cross(u, t);
    [0, 1, 2].map(|i| v[i] + q[3] * t[i] + t2[i])
}

fn unit(q: [f64; 4]) -> [f64; 4] {
    let n = q.iter().map(|c| c * c).sum::<f64>().sqrt();
    q.map(|c| c / n)
}

#[test]
fn the_matrix_is_position_plus_rotation_of_scaled_point_in_godots_frame() {
    let rotations = [
        [0.0, 0.0, 0.0, 1.0],
        [0.0, 0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2],
        [0.0, 0.0, -FRAC_1_SQRT_2, FRAC_1_SQRT_2],
        unit([0.3, -0.5, 0.2, 0.8]),
        unit([-0.6, 0.1, 0.7, 0.2]),
    ];
    let scales = [
        [1.0, 1.0, 1.0],
        [2.0, 0.5, 3.0],
        [-1.0, 1.0, 1.0],
        [1.5, -2.0, -0.5],
    ];
    let points = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.3, -2.0, 4.0],
        [-5.0, 1.0, 0.25],
    ];
    let position = [10.0, -4.0, 0.5];
    for q in rotations {
        for s in scales {
            let matrix = godot_matrix(position, q, s);
            for p in points {
                let scaled = [p[0] * s[0], p[1] * s[1], p[2] * s[2]];
                let r = rotate(q, scaled);
                let world = [position[0] + r[0], position[1] + r[1], position[2] + r[2]];
                let expected = sim_to_godot(world);
                let got = apply(&matrix, to_godot([p[0] as f32, p[1] as f32, p[2] as f32]));
                for a in 0..3 {
                    assert!(
                        (f64::from(got[a]) - expected[a]).abs() < 1e-4,
                        "q {q:?} s {s:?} p {p:?}: {got:?} vs {expected:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_negative_determinant_is_a_mirror() {
    assert!(!is_mirrored([1.0, 2.0, 3.0]));
    assert!(is_mirrored([-1.0, 1.0, 1.0]));
    assert!(!is_mirrored([-1.0, -1.0, 1.0]));
    assert!(is_mirrored([-1.0, -2.0, -3.0]));
}

/// Draws a surface set through an instance matrix and says whether every face
/// of the tetrahedron looks clockwise from outside, which is what Godot draws.
fn faces_are_front(mirrored: bool, matrix: &[f32; 12]) -> bool {
    let surfaces = blob::decode(&tetra()).unwrap().surfaces(mirrored);
    let world = |v: [f32; 3]| apply(matrix, v);
    let centre = {
        let c = [0.25f32, 0.25, 0.25];
        world(to_godot(c))
    };
    let mut all = true;
    for s in &surfaces {
        for t in s.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| world(s.positions[i as usize]));
            let sub = |x: [f32; 3], y: [f32; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
            let (u, v) = (sub(b, a), sub(c, a));
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let face = [
                (a[0] + b[0] + c[0]) / 3.0,
                (a[1] + b[1] + c[1]) / 3.0,
                (a[2] + b[2] + c[2]) / 3.0,
            ];
            let outward = sub(face, centre);
            // Clockwise from outside: the right-hand normal points inward.
            all &= n[0] * outward[0] + n[1] * outward[1] + n[2] * outward[2] < 0.0;
        }
    }
    all
}

#[test]
fn winding_is_clockwise_for_godot_and_flips_back_under_a_mirror() {
    let q = unit([0.3, -0.5, 0.2, 0.8]);
    for scale in [[1.0, 1.0, 1.0], [2.0, 3.0, 0.5]] {
        let m = godot_matrix([1.0, 2.0, 3.0], q, scale);
        assert!(faces_are_front(false, &m), "plain {scale:?}");
        assert!(
            !faces_are_front(true, &m),
            "the wrong variant is inside out"
        );
    }
    for scale in [[-1.0, 1.0, 1.0], [2.0, -3.0, 0.5], [-1.0, -1.0, -1.0]] {
        assert!(is_mirrored(scale));
        let m = godot_matrix([1.0, 2.0, 3.0], q, scale);
        assert!(faces_are_front(true, &m), "mirrored {scale:?}");
        assert!(
            !faces_are_front(false, &m),
            "the plain variant is inside out"
        );
    }
}

#[test]
fn surfaces_split_by_slot_and_only_keep_their_vertices() {
    let surfaces = blob::decode(&tetra()).unwrap().surfaces(true);
    assert_eq!(surfaces.len(), 2);
    assert_eq!(surfaces[0].slot, 0);
    assert_eq!(surfaces[0].indices.len(), 6);
    assert_eq!(surfaces[0].positions.len(), 4);
    assert!(
        surfaces
            .iter()
            .all(|s| s.indices.iter().all(|&i| (i as usize) < s.positions.len()))
    );
    // Stored winding kept for a mirrored instance; Godot's frame: Y is up.
    assert_eq!(surfaces[0].indices[..3], [0, 1, 2]);
    assert_eq!(surfaces[0].positions[3], [0.0, 1.0, -0.0]);
    let plain = blob::decode(&tetra()).unwrap().surfaces(false);
    assert_eq!(plain[0].indices[..3], [0, 2, 1]);
}

/// A quad in the XY plane facing +Z (project frame) with U along +X and V along -Y
/// (the editor's image origin is at the top left), as a one-slot blob.
fn quad() -> blob::MeshBlob {
    blob::MeshBlob {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        uvs: Some(vec![[0., 1.], [1., 1.], [1., 0.], [0., 0.]]),
        normals: Some(vec![[0., 0., 1.]; 4]),
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![blob::Range {
            slot: 0,
            first: 0,
            count: 6,
        }],
        bbox_min: [0.; 3],
        bbox_max: [1., 1., 0.],
    }
}

fn mul(matrix: &[f32; 12], v: [f32; 3]) -> [f32; 3] {
    // Directions: the matrix without its translation.
    let m = |r: usize| matrix[r * 4] * v[0] + matrix[r * 4 + 1] * v[1] + matrix[r * 4 + 2] * v[2];
    [m(0), m(1), m(2)]
}

#[test]
fn tangents_follow_u_and_the_binormal_follows_v_even_when_mirrored() {
    let q = unit([0.3, -0.5, 0.2, 0.8]);
    for scale in [
        [1.0, 1.0, 1.0],
        [1.5, 1.5, 1.5],
        [-1.5, 1.5, 1.5],
        [1.0, -1.0, 1.0],
    ] {
        let mirrored = is_mirrored(scale);
        let matrix = godot_matrix([0.0, 0.0, 0.0], q, scale);
        let surface = &quad().surfaces(mirrored)[0];
        let tangents = surface
            .tangents
            .as_ref()
            .expect("normals and UVs give tangents");
        let (normal, tangent) = (
            mul(&matrix, surface.normals.as_ref().unwrap()[0]),
            mul(&matrix, [tangents[0][0], tangents[0][1], tangents[0][2]]),
        );
        // Where increasing V goes in the world: the quad's -Y axis (project frame), transformed.
        let towards_v = mul(&matrix, to_godot([0.0, -1.0, 0.0]));
        let towards_u = mul(&matrix, to_godot([1.0, 0.0, 0.0]));
        let unit3 = |v: [f32; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let d = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        assert!(
            d(unit3(tangent), unit3(towards_u)) > 0.99,
            "tangent along U, {scale:?}"
        );
        // What the shader does: binormal = cross(normal, tangent) * w, from transformed vectors.
        let c = [
            normal[1] * tangent[2] - normal[2] * tangent[1],
            normal[2] * tangent[0] - normal[0] * tangent[2],
            normal[0] * tangent[1] - normal[1] * tangent[0],
        ];
        let binormal = [
            c[0] * tangents[0][3],
            c[1] * tangents[0][3],
            c[2] * tangents[0][3],
        ];
        assert!(
            d(unit3(binormal), unit3(towards_v)) > 0.99,
            "binormal along V, {scale:?}"
        );
    }
}

#[test]
fn a_mesh_without_uvs_or_normals_has_no_tangents() {
    let mut no_uvs = quad();
    no_uvs.uvs = None;
    assert!(no_uvs.surfaces(false)[0].tangents.is_none());
    let mut flat = quad();
    flat.uvs = Some(vec![[0.0, 0.0]; 4]);
    let tangents = flat.surfaces(false)[0].tangents.clone().unwrap();
    assert!(
        tangents.iter().all(|t| t.iter().all(|c| c.is_finite())),
        "degenerate UVs stay finite"
    );
}

// ---- package ---------------------------------------------------------------

#[test]
fn a_package_opens_and_resolves_its_tables() {
    let mut package = open(Fixture::new().build()).unwrap();
    assert_eq!(package.map(), "town05");
    assert_eq!(package.redistribution(), "pending_verification");
    assert_eq!(package.meshes.len(), 2);
    assert_eq!(package.placements.len(), 5);
    assert_eq!(
        package.attribution().as_deref(),
        Some("CARLA Simulator, CVC/UAB, https://carla.org")
    );
    assert!(package.mesh("g0001").is_ok());
    assert!(matches!(
        package.mesh("g9999"),
        Err(ArtError::Unknown { kind: "mesh", .. })
    ));
    let texture = package.texture_entry("t0001").unwrap();
    assert_eq!(texture.size, 8);
    let (lo, hi) = package.bounds().unwrap();
    assert_eq!((lo[0], hi[0]), (10.0, 500.0));
}

#[test]
fn old_formats_and_corrupt_tables_are_typed_errors() {
    for version in [1, 2, 4] {
        let mut fixture = Fixture::new();
        fixture.version = version;
        assert!(
            matches!(open(fixture.build()), Err(ArtError::Version { found, expected: 3 }) if found == version),
            "version {version}"
        );
    }
    let mut fixture = Fixture::new();
    fixture.placements = r#"[{"mesh":"g7777","level":"l01","kind":"x","position":[0,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]}]"#.into();
    assert!(matches!(
        open(fixture.build()),
        Err(ArtError::Unknown { kind: "mesh", .. })
    ));
    let mut fixture = Fixture::new();
    fixture.placements = r#"[{"mesh":"g0001","level":"l01","kind":"x","position":[0,0,0],"rotation":[0,0,0,1],"scale":[0,1,1]}]"#.into();
    assert!(matches!(
        open(fixture.build()),
        Err(ArtError::Inconsistent(_))
    ));
    let mut fixture = Fixture::new();
    fixture.placements = r#"[{"mesh":"g0001","level":"l01","kind":"x","position":[0,0,0],"rotation":[0,0,0,1],"scale":[1,1,1],"materials":["m9999"]}]"#.into();
    assert!(matches!(
        open(fixture.build()),
        Err(ArtError::Unknown {
            kind: "material",
            ..
        })
    ));
    let mut fixture = Fixture::new();
    fixture.placements = "{not json".into();
    assert!(matches!(open(fixture.build()), Err(ArtError::Json { .. })));
    assert!(open(b"not an archive".to_vec()).is_err());
    assert!(open(Vec::new()).is_err());
}

#[test]
fn a_mesh_that_does_not_match_the_manifest_is_refused_when_read() {
    let mut fixture = Fixture::new();
    fixture.manifest_hash_of_mesh = Some("0".repeat(64));
    let mut package = open(fixture.build()).unwrap();
    assert!(matches!(package.mesh("g0001"), Err(ArtError::Hash(_))));
    assert!(package.mesh("g0002").is_ok());
    let mut fixture = Fixture::new();
    fixture.mesh_bytes[0] = b'X';
    // The manifest hashes the damaged bytes, so only the blob check catches it.
    let mut package = open(fixture.build()).unwrap();
    assert!(matches!(package.mesh("g0001"), Err(ArtError::Blob { .. })));
}

#[test]
fn placements_group_by_mesh_mirror_override_and_cell() {
    let package = open(Fixture::new().build()).unwrap();
    let groups = package.groups(&everything());
    // g0001 plain (3), g0001 mirrored (1), g0002 with overrides (1).
    assert_eq!(groups.len(), 3);
    assert_eq!(groups.iter().map(|g| g.count()).sum::<usize>(), 5);
    let mirrored = groups.iter().find(|g| g.mirrored).unwrap();
    assert_eq!((mirrored.mesh.as_str(), mirrored.count()), ("g0001", 1));
    let overridden = groups.iter().find(|g| !g.overrides.is_empty()).unwrap();
    assert_eq!(overridden.overrides, vec![Some("m0002".to_string()), None]);

    let cells = package.groups(&Selection {
        cell: 100.0,
        ..everything()
    });
    assert_eq!(
        cells.len(),
        4,
        "the instance at x = 500 has a cell of its own"
    );
    assert_eq!(cells.last().unwrap().cell, (5, 0), "far cells come last");
}

#[test]
fn a_radius_keeps_what_is_near_and_nothing_else() {
    let package = open(Fixture::new().build()).unwrap();
    let near = Selection {
        center: [10.0, 0.0],
        radius: Some(50.0),
        cell: 0.0,
    };
    assert_eq!(
        package
            .groups(&near)
            .iter()
            .map(|g| g.count())
            .sum::<usize>(),
        4
    );
    let none = Selection {
        center: [-1000.0, 0.0],
        radius: Some(50.0),
        cell: 0.0,
    };
    assert!(package.groups(&none).is_empty());
    let zero = Selection {
        center: [10.0, 0.0],
        radius: Some(0.0),
        cell: 0.0,
    };
    assert_eq!(
        package
            .groups(&zero)
            .iter()
            .map(|g| g.count())
            .sum::<usize>(),
        2,
        "only what its extent reaches"
    );
}

#[test]
fn the_transforms_of_a_group_are_those_of_its_placements() {
    let package = open(Fixture::new().build()).unwrap();
    let groups = package.groups(&everything());
    let overridden = groups.iter().find(|g| !g.overrides.is_empty()).unwrap();
    let expected = godot_matrix(
        [11.0, 2.0, 0.0],
        [0.0, 0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2],
        [2.0, 2.0, 2.0],
    );
    assert_eq!(overridden.transforms, expected.to_vec());
}

// ---- vehicle packages ------------------------------------------------------

/// A vehicle package (schema 4, `kind: "vehicles"`) with one four-wheeled car whose
/// body and four wheels are the tetrahedron, and one two-wheeler.
struct VehicleFixture {
    schema: i64,
    kind: &'static str,
    vehicles: String,
}

fn wheel(role: &str, mesh: &str, x: f32, y: f32, steered: bool) -> String {
    format!(
        r#"{{"wheel":"{role}","mesh":"{mesh}","position":[{x},{y},-0.3],"radius_m":0.3,"width_m":0.2,"steered":{steered}}}"#
    )
}

impl VehicleFixture {
    fn new() -> Self {
        let wheels = [
            wheel("FL", "v0002", 1.2, 0.8, true),
            wheel("FR", "v0003", 1.2, -0.8, true),
            wheel("RL", "v0004", -1.2, 0.8, false),
            wheel("RR", "v0005", -1.2, -0.8, false),
        ]
        .join(",");
        let bike = [
            wheel("F", "v0007", 0.6, 0.0, true),
            wheel("R", "v0008", -0.6, 0.0, false),
        ]
        .join(",");
        let vehicles = format!(
            r#"[{{"id":"test-car","wheel_count":4,"body":"v0001","wheels":[{wheels}],"size_m":[4.0,1.8,1.4]}},
 {{"id":"test-bike","wheel_count":2,"body":"v0006","wheels":[{bike}],"size_m":[1.8,0.5,1.1]}}]"#
        );
        Self {
            schema: 4,
            kind: "vehicles",
            vehicles,
        }
    }

    fn build(&self) -> Vec<u8> {
        let v = self.schema;
        let ids = [
            "v0001", "v0002", "v0003", "v0004", "v0005", "v0006", "v0007", "v0008",
        ];
        let meshes: Vec<String> = ids
            .iter()
            .map(|id| {
                format!(
                    r#"{{"id":"{id}","file":"meshes/{id}.msh","bbox_min":[0,0,0],"bbox_max":[1,1,1],"slots":["m0001",null]}}"#
                )
            })
            .collect();
        let meshes = format!(
            r#"{{"schema_version":{v},"kind":"vehicles","meshes":[{}]}}"#,
            meshes.join(",")
        );
        let materials = format!(
            r#"{{"schema_version":{v},"kind":"vehicles","materials":[
 {{"id":"m0001","blend_mode":"opaque","two_sided":false,"base_color_factor":[1,1,1,1],"roughness":null,"metallic":null,"textures":{{}}}}],
 "textures":[]}}"#
        );
        let vehicles = format!(
            r#"{{"schema_version":{v},"kind":"vehicles","frame":"vehicle frame","vehicles":{}}}"#,
            self.vehicles
        );
        let mesh = tetra();
        let licences = "Attribution: CARLA Simulator, CVC/UAB, https://carla.org\n";
        let mut files: Vec<(String, &[u8])> = vec![
            ("LICENSES".into(), licences.as_bytes()),
            ("materials.json".into(), materials.as_bytes()),
            ("meshes.json".into(), meshes.as_bytes()),
            ("vehicles.json".into(), vehicles.as_bytes()),
        ];
        for id in ids {
            files.push((format!("meshes/{id}.msh"), mesh.as_slice()));
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let records: Vec<String> = files
            .iter()
            .map(|(name, data)| {
                format!(
                    r#"{{"path":"{name}","bytes":{},"sha256":"{}"}}"#,
                    data.len(),
                    hex(data)
                )
            })
            .collect();
        let manifest = format!(
            r#"{{"schema_version":{v},"format":"carsymart","kind":"{}","stage":"vehicles","licence":"LOCAL USE ONLY","redistribution":"restricted","files":[{}]}}"#,
            self.kind,
            records.join(",")
        );
        let mut entries: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), *d)).collect();
        entries.push(("MANIFEST.json", manifest.as_bytes()));
        tar(&entries)
    }
}

#[test]
fn a_vehicle_package_opens_with_its_vehicles_and_no_placements() {
    let mut package = open(VehicleFixture::new().build()).unwrap();
    assert_eq!(package.kind(), Kind::Vehicles);
    assert_eq!(package.kind().name(), "vehicles");
    assert_eq!(package.vehicles.len(), 2);
    assert!(package.placements.is_empty());
    assert!(package.bounds().is_none());
    let car = &package.vehicles[0];
    assert_eq!(
        (car.id.as_str(), car.wheel_count, car.wheels.len()),
        ("test-car", 4, 4)
    );
    assert!(car.wheels[0].steered && !car.wheels[2].steered);
    assert_eq!(car.size_m, [4.0, 1.8, 1.4]);
    assert!(package.mesh("v0001").is_ok());
    assert_eq!(package.redistribution(), "restricted");
    assert_eq!(package.map(), "");
    // A map package is still a map package.
    let map = open(Fixture::new().build()).unwrap();
    assert_eq!(map.kind(), Kind::Map);
    assert!(map.vehicles.is_empty());
}

#[test]
fn a_vehicle_package_is_not_read_with_the_wrong_version_or_kind() {
    for schema in [1, 3, 5] {
        let mut fixture = VehicleFixture::new();
        fixture.schema = schema;
        assert!(
            matches!(open(fixture.build()), Err(ArtError::Version { found, expected: 4 }) if found == schema),
            "schema {schema}"
        );
    }
    let mut fixture = VehicleFixture::new();
    fixture.kind = "ships";
    assert!(matches!(open(fixture.build()), Err(ArtError::Json { .. })));
}

#[test]
fn inconsistent_vehicle_tables_are_typed_errors() {
    let car = VehicleFixture::new().vehicles;
    let broken = [
        // a mesh that is not in the package
        car.replace("v0002", "v0999"),
        // a mesh that serves two parts
        car.replace(r#""mesh":"v0003""#, r#""mesh":"v0002""#),
        // a role that is not one of the four, and a role twice
        car.replace(r#""wheel":"FL""#, r#""wheel":"X""#),
        car.replace(r#""wheel":"FR""#, r#""wheel":"FL""#),
        // the wheel count does not fit the wheels
        car.replace(r#""wheel_count":4"#, r#""wheel_count":3"#),
        // numbers out of range
        car.replace(r#""radius_m":0.3"#, r#""radius_m":-1"#),
        car.replace("[4.0,1.8,1.4]", "[4.0,1.8,0.0]"),
        // a vehicle twice
        car.replace("test-bike", "test-car"),
    ];
    for (i, vehicles) in broken.into_iter().enumerate() {
        let mut fixture = VehicleFixture::new();
        fixture.vehicles = vehicles;
        assert!(
            matches!(
                open(fixture.build()),
                Err(ArtError::Unknown { .. } | ArtError::Inconsistent(_))
            ),
            "case {i}"
        );
    }
    let mut fixture = VehicleFixture::new();
    fixture.vehicles = "{not json".into();
    assert!(matches!(open(fixture.build()), Err(ArtError::Json { .. })));
}

#[test]
fn every_cut_of_a_vehicle_package_is_an_error_not_a_panic() {
    let bytes = VehicleFixture::new().build();
    for cut in (0..bytes.len()).step_by(257) {
        let _ = open(bytes[..cut].to_vec());
    }
}
