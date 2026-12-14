//! Checks a vehicle package (`kind: vehicles`): the container, the manifest and
//! its containment fields, every file's SHA-256, the PNG structure of every
//! texture, the sanity gate of every mesh and the gates of every vehicle (a
//! body, two or four wheels with distinct roles, a size that fits the
//! catalogue). Also reads vehicles back for the OBJ export.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use carla_inventory::sha256_hex;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::container::{self, MANIFEST, ReadLimits};
use crate::deny::denied_word;
use crate::meshpack::PackedMesh;
use crate::png;
use crate::vehicles::{KIND, REJECT_DEVIATION_PCT, VEHICLE_SCHEMA_VERSION, gated_axes};
use crate::verify::VerifyError;

/// The `kind` of a package file, read from its manifest without verifying
/// anything: the manifest is the last entry of the container.
pub fn package_kind(bytes: &[u8]) -> Option<String> {
    let mut at = 0usize;
    while at + 512 <= bytes.len() {
        let header = &bytes[at..at + 512];
        if header.iter().all(|&b| b == 0) {
            return None;
        }
        let name_end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = std::str::from_utf8(&header[..name_end]).ok()?;
        let size_text = std::str::from_utf8(&header[124..135]).ok()?;
        let size =
            usize::from_str_radix(size_text.trim_matches(|c: char| c == '\0' || c == ' '), 8)
                .ok()?;
        let start = at + 512;
        if name == MANIFEST {
            #[derive(Deserialize)]
            struct Kind {
                kind: Option<String>,
            }
            let body = bytes.get(start..start.checked_add(size)?)?;
            return serde_json::from_slice::<Kind>(body).ok()?.kind;
        }
        at = start.checked_add(size.div_ceil(512).checked_mul(512)?)?;
    }
    None
}

#[derive(Debug, Deserialize)]
struct FileEntry {
    path: String,
    bytes: u64,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct Source {
    tarball_sha256: String,
    tarball_size: u64,
}

#[derive(Debug, Deserialize)]
struct Counts {
    vehicles: usize,
    materials: usize,
    textures: usize,
    meshes: usize,
    vertices: u64,
    triangles: u64,
    mesh_bytes: u64,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    schema_version: u32,
    format: String,
    kind: String,
    source: Source,
    redistribution: String,
    ships_in_distribution: bool,
    third_party_content: String,
    licence_scope: String,
    counts: Counts,
    files: Vec<FileEntry>,
}

#[derive(Debug, Deserialize)]
struct MeshInfo {
    id: String,
    file: String,
    vertices: usize,
    triangles: usize,
    bytes: u64,
    slots: Vec<Option<String>>,
}

#[derive(Debug, Deserialize)]
struct MeshesFile {
    schema_version: u32,
    kind: String,
    meshes: Vec<MeshInfo>,
}

#[derive(Debug, Deserialize)]
struct MaterialId {
    id: String,
}

#[derive(Debug, Deserialize)]
struct MaterialsIds {
    materials: Vec<MaterialId>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WheelPart {
    pub wheel: String,
    pub mesh: String,
    pub position: [f64; 3],
    pub radius_m: f64,
    pub width_m: f64,
    pub steered: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VehicleInfo {
    pub id: String,
    pub wheel_count: usize,
    pub body: String,
    pub wheels: Vec<WheelPart>,
    pub size_m: [f64; 3],
    pub catalogue_size_m: [f64; 3],
    pub deviation_pct: [f64; 3],
    pub flagged: bool,
    pub wheelbase_m: f64,
    pub track_m: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct VehiclesFile {
    pub schema_version: u32,
    pub kind: String,
    pub vehicles: Vec<VehicleInfo>,
}

/// What a valid vehicle package says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehicleVerified {
    pub vehicles: usize,
    pub materials: usize,
    pub textures: usize,
    pub files: usize,
    pub meshes: usize,
    pub vertices: u64,
    pub triangles: u64,
    pub mesh_bytes: u64,
    pub tarball_sha256: String,
    pub tarball_size: u64,
}

fn manifest_error(text: impl Into<String>) -> VerifyError {
    VerifyError::Manifest(text.into())
}

/// The roles a package may use, by wheel count.
fn roles(count: usize) -> &'static [&'static str] {
    match count {
        4 => &["FL", "FR", "RL", "RR"],
        2 => &["F", "R"],
        _ => &[],
    }
}

pub fn check_vehicle_package(bytes: &[u8]) -> Result<VehicleVerified, VerifyError> {
    let entries = container::read(bytes, &ReadLimits::default())?;
    let mut contents: BTreeMap<&str, &[u8]> = BTreeMap::new();
    for (name, data) in &entries {
        contents.insert(name, data);
        if let Some(word) = denied_word(name) {
            return Err(VerifyError::Denied {
                word,
                what: format!("the file name `{name}`"),
            });
        }
    }
    let manifest_bytes = contents
        .get(MANIFEST)
        .ok_or_else(|| manifest_error("missing"))?;
    let manifest: Manifest = serde_json::from_slice(manifest_bytes)
        .map_err(|error| manifest_error(error.to_string()))?;
    if manifest.format != "carsymart" || manifest.kind != KIND {
        return Err(manifest_error("not a vehicle package"));
    }
    if manifest.schema_version != VEHICLE_SCHEMA_VERSION {
        return Err(VerifyError::OldVersion(manifest.schema_version));
    }
    // The containment fields are part of the format.
    if manifest.ships_in_distribution
        || manifest.redistribution != "restricted"
        || manifest.third_party_content != "yes_trademarks"
        || manifest.licence_scope != "local_use_only"
    {
        return Err(manifest_error(
            "a vehicle package must be restricted, local-only and say it holds trademarks",
        ));
    }
    if manifest.source.tarball_sha256.len() != 64 {
        return Err(manifest_error("the source SHA-256 is malformed"));
    }
    let mut listed: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    let mut present: Vec<&str> = contents
        .keys()
        .copied()
        .filter(|name| *name != MANIFEST)
        .collect();
    listed.sort_unstable();
    present.sort_unstable();
    if listed != present {
        return Err(manifest_error(
            "the files listed differ from the files present",
        ));
    }
    for file in &manifest.files {
        let data = contents[file.path.as_str()];
        if data.len() as u64 != file.bytes {
            return Err(VerifyError::File {
                path: file.path.clone(),
                problem: "size differs from the manifest",
            });
        }
        if sha256_hex(Sha256::digest(data)) != file.sha256 {
            return Err(VerifyError::File {
                path: file.path.clone(),
                problem: "SHA-256 differs from the manifest",
            });
        }
        if file.path.ends_with(".png") {
            if png::check(data).is_none_or(|info| info.length != data.len()) {
                return Err(VerifyError::Png(file.path.clone()));
            }
        } else if file.path.ends_with(".msh") || file.path == "vehicles.json" {
            // Binary blobs are checked structurally; the catalogue ids of
            // vehicles.json are public and generic.
        } else if let Some(word) = std::str::from_utf8(data).ok().and_then(denied_word) {
            return Err(VerifyError::Denied {
                word,
                what: format!("`{}`", file.path),
            });
        }
    }
    if let Some(word) = std::str::from_utf8(manifest_bytes)
        .ok()
        .and_then(denied_word)
    {
        return Err(VerifyError::Denied {
            word,
            what: format!("`{MANIFEST}`"),
        });
    }
    let licences = contents
        .get("LICENSES")
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("");
    if !licences.contains("LOCAL USE ONLY") || !licences.contains("NOT covered") {
        return Err(manifest_error(
            "LICENSES does not state the local-only terms",
        ));
    }
    let textures = listed.iter().filter(|p| p.ends_with(".png")).count();
    if textures != manifest.counts.textures {
        return Err(manifest_error("texture count differs"));
    }
    let file = |name: &str| -> Result<&[u8], VerifyError> {
        contents
            .get(name)
            .copied()
            .ok_or_else(|| manifest_error(format!("`{name}` is missing")))
    };
    let meshes: MeshesFile = serde_json::from_slice(file("meshes.json")?)
        .map_err(|error| manifest_error(format!("meshes.json: {error}")))?;
    let materials: MaterialsIds = serde_json::from_slice(file("materials.json")?)
        .map_err(|error| manifest_error(format!("materials.json: {error}")))?;
    let vehicles: VehiclesFile = serde_json::from_slice(file("vehicles.json")?)
        .map_err(|error| manifest_error(format!("vehicles.json: {error}")))?;
    if meshes.schema_version != manifest.schema_version
        || vehicles.schema_version != manifest.schema_version
        || meshes.kind != KIND
        || vehicles.kind != KIND
    {
        return Err(manifest_error("the files disagree on the format"));
    }
    let known: BTreeSet<&str> = materials.materials.iter().map(|m| m.id.as_str()).collect();
    if materials.materials.len() != manifest.counts.materials {
        return Err(manifest_error("material count differs"));
    }
    let blobs = listed.iter().filter(|n| n.ends_with(".msh")).count();
    if meshes.meshes.len() != manifest.counts.meshes || blobs != meshes.meshes.len() {
        return Err(manifest_error("mesh count differs"));
    }
    let mut summary: BTreeMap<String, usize> = BTreeMap::new();
    let mut failed = 0usize;
    let (mut vertices, mut triangles, mut bytes_total) = (0u64, 0u64, 0u64);
    let mut seen = BTreeSet::new();
    for mesh in &meshes.meshes {
        let verdict = (|| -> Result<(), String> {
            if !seen.insert(mesh.id.as_str()) {
                return Err("duplicate_id".into());
            }
            if mesh.file != format!("meshes/{}.msh", mesh.id) {
                return Err("bad_file_name".into());
            }
            let data = contents.get(mesh.file.as_str()).ok_or("missing_blob")?;
            let blob = PackedMesh::decode(data).map_err(|_| "undecodable")?;
            blob.sanity(mesh.slots.len()).map_err(str::to_string)?;
            if blob.positions.len() != mesh.vertices
                || blob.triangle_count() != mesh.triangles
                || data.len() as u64 != mesh.bytes
            {
                return Err("count_mismatch".into());
            }
            if mesh
                .slots
                .iter()
                .flatten()
                .any(|id| !known.contains(id.as_str()))
            {
                return Err("unknown_material".into());
            }
            vertices += mesh.vertices as u64;
            triangles += mesh.triangles as u64;
            bytes_total += mesh.bytes;
            Ok(())
        })();
        if let Err(reason) = verdict {
            failed += 1;
            *summary.entry(reason).or_default() += 1;
        }
    }
    if failed > 0 {
        return Err(VerifyError::Meshes {
            failed,
            total: meshes.meshes.len(),
            summary,
        });
    }
    if (vertices, triangles, bytes_total)
        != (
            manifest.counts.vertices,
            manifest.counts.triangles,
            manifest.counts.mesh_bytes,
        )
    {
        return Err(manifest_error("the mesh totals differ from the manifest"));
    }
    // The per-vehicle gates.
    let mesh_ids: BTreeSet<&str> = meshes.meshes.iter().map(|m| m.id.as_str()).collect();
    let mut used: BTreeSet<&str> = BTreeSet::new();
    let mut failures: BTreeMap<String, usize> = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut fail = |reason: &str| *failures.entry(reason.to_string()).or_default() += 1;
    for v in &vehicles.vehicles {
        if !ids.insert(v.id.as_str()) {
            fail("duplicate_vehicle");
        }
        if !mesh_ids.contains(v.body.as_str()) || !used.insert(v.body.as_str()) {
            fail("body_mesh");
        }
        let allowed = roles(v.wheel_count);
        let roles_seen: BTreeSet<&str> = v.wheels.iter().map(|w| w.wheel.as_str()).collect();
        if allowed.is_empty()
            || v.wheels.len() != v.wheel_count
            || roles_seen.len() != v.wheels.len()
            || v.wheels
                .iter()
                .any(|w| !allowed.contains(&w.wheel.as_str()))
        {
            fail("wheels");
        }
        for w in &v.wheels {
            if !mesh_ids.contains(w.mesh.as_str()) || !used.insert(w.mesh.as_str()) {
                fail("wheel_mesh");
            }
            let ok = w.position.iter().all(|c| c.is_finite() && c.abs() < 20.0)
                && w.radius_m.is_finite()
                && (0.05..2.0).contains(&w.radius_m)
                && w.width_m.is_finite()
                && (0.01..1.5).contains(&w.width_m);
            if !ok {
                fail("wheel_numbers");
            }
        }
        let dims_ok = v
            .size_m
            .iter()
            .all(|d| d.is_finite() && (0.3..25.0).contains(d));
        let deviation_ok = (0..3).all(|k| {
            let rejects = k < gated_axes(v.wheel_count);
            let expected = (v.size_m[k] - v.catalogue_size_m[k]) / v.catalogue_size_m[k] * 100.0;
            (!rejects || expected.abs() <= REJECT_DEVIATION_PCT)
                && (expected - v.deviation_pct[k]).abs() < 0.2
        });
        if !dims_ok || !deviation_ok {
            fail("bbox_vs_catalogue");
        }
        if !v.wheelbase_m.is_finite() || v.wheelbase_m <= 0.2 {
            fail("wheelbase");
        }
    }
    if used.len() != mesh_ids.len() {
        fail("unused_mesh");
    }
    if vehicles.vehicles.len() != manifest.counts.vehicles {
        fail("vehicle_count");
    }
    if !failures.is_empty() {
        return Err(VerifyError::Meshes {
            failed: failures.values().sum(),
            total: vehicles.vehicles.len(),
            summary: failures,
        });
    }
    Ok(VehicleVerified {
        vehicles: manifest.counts.vehicles,
        materials: manifest.counts.materials,
        textures,
        files: listed.len(),
        meshes: manifest.counts.meshes,
        vertices,
        triangles,
        mesh_bytes: bytes_total,
        tarball_sha256: manifest.source.tarball_sha256,
        tarball_size: manifest.source.tarball_size,
    })
}

/// A Wavefront OBJ of one vehicle assembled from the package (dev helper for a
/// visual check): the body and every wheel moved to its pivot, one `usemtl` per
/// slot range. Read back from the package, never from the source.
pub fn vehicle_obj(bytes: &[u8], id: &str) -> Result<String, VerifyError> {
    check_vehicle_package(bytes)?;
    let entries = container::read(bytes, &ReadLimits::default())?;
    let contents: BTreeMap<&str, &[u8]> = entries
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let get = |name: &str| {
        contents
            .get(name)
            .copied()
            .ok_or_else(|| manifest_error(format!("`{name}` is missing")))
    };
    let meshes: MeshesFile =
        serde_json::from_slice(get("meshes.json")?).map_err(|e| manifest_error(e.to_string()))?;
    let vehicles: VehiclesFile =
        serde_json::from_slice(get("vehicles.json")?).map_err(|e| manifest_error(e.to_string()))?;
    let vehicle = vehicles
        .vehicles
        .iter()
        .find(|v| v.id == id)
        .ok_or_else(|| manifest_error(format!("no vehicle `{id}`")))?;
    let mut out = String::from("# exported from a vehicle package: LOCAL USE ONLY\n");
    let mut base = 0usize;
    let mut parts: Vec<(&str, [f64; 3])> = vec![(vehicle.body.as_str(), [0.0; 3])];
    parts.extend(vehicle.wheels.iter().map(|w| (w.mesh.as_str(), w.position)));
    for (mesh_id, offset) in parts {
        let info = meshes
            .meshes
            .iter()
            .find(|m| m.id == mesh_id)
            .ok_or_else(|| manifest_error("a mesh is missing"))?;
        let blob =
            PackedMesh::decode(get(&info.file)?).map_err(|_| manifest_error("undecodable"))?;
        let _ = writeln!(out, "o {id}_{mesh_id}");
        for p in &blob.positions {
            let _ = writeln!(
                out,
                "v {:.5} {:.5} {:.5}",
                f64::from(p[0]) + offset[0],
                f64::from(p[1]) + offset[1],
                f64::from(p[2]) + offset[2]
            );
        }
        for range in &blob.ranges {
            let material = info
                .slots
                .get(range.slot as usize)
                .and_then(|m| m.as_deref())
                .unwrap_or("none");
            let _ = writeln!(out, "usemtl {material}");
            let first = range.first_index as usize;
            let end = first + range.index_count as usize;
            for tri in blob
                .indices
                .get(first..end)
                .unwrap_or(&[])
                .as_chunks::<3>()
                .0
            {
                let _ = writeln!(
                    out,
                    "f {} {} {}",
                    tri[0] as usize + base + 1,
                    tri[1] as usize + base + 1,
                    tri[2] as usize + base + 1
                );
            }
        }
        base += blob.positions.len();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_of_garbage_is_none() {
        assert_eq!(package_kind(b"not a container"), None);
        assert_eq!(package_kind(&[0u8; 2048]), None);
    }
}
