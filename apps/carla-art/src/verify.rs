//! Checks a `.carsymart` file: container structure, manifest, per-file sizes
//! and SHA-256, the PNG structure of every texture, the sanity gate of every
//! mesh (indices in range, finite values, a plausible box, slots in range) and
//! the deny-list over every name and text.

use std::collections::BTreeMap;

use carla_inventory::sha256_hex;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::container::{self, ContainerError, MANIFEST, ReadLimits};
use crate::deny::denied_word;
use crate::meshpack::PackedMesh;
use crate::png;

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("cannot read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Container(#[from] ContainerError),
    #[error("bad manifest: {0}")]
    Manifest(String),
    #[error("`{path}`: {problem}")]
    File { path: String, problem: &'static str },
    #[error("`{0}` is not a valid PNG")]
    Png(String),
    #[error(
        "package format version {0} is not supported (this tool reads version 3); \
         extract the package again"
    )]
    OldVersion(u32),
    #[error("{failed} of {total} meshes fail the sanity gate: {summary:?}")]
    Meshes {
        failed: usize,
        total: usize,
        summary: BTreeMap<String, usize>,
    },
    #[error("{failed} of {total} placements fail the sanity gate: {summary:?}")]
    Placements {
        failed: usize,
        total: usize,
        summary: BTreeMap<String, usize>,
    },
    #[error("the denied word `{word}` appears in {what}")]
    Denied { word: &'static str, what: String },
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
    materials: usize,
    textures: usize,
    meshes: usize,
    vertices: u64,
    triangles: u64,
    mesh_bytes: u64,
    placements: usize,
}

/// One entry of `meshes.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct MeshInfo {
    pub id: String,
    pub file: String,
    pub vertices: usize,
    pub triangles: usize,
    pub bytes: u64,
    pub slots: Vec<Option<String>>,
}

#[derive(Debug, Deserialize)]
pub struct MeshesFile {
    pub schema_version: u32,
    pub meshes: Vec<MeshInfo>,
}

#[derive(Debug, Deserialize)]
struct MaterialId {
    id: String,
}

#[derive(Debug, Deserialize)]
struct MaterialsIds {
    materials: Vec<MaterialId>,
}

#[derive(Debug, Deserialize)]
struct Head {
    schema_version: u32,
    format: String,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    schema_version: u32,
    source: Source,
    ships_in_distribution: bool,
    counts: Counts,
    files: Vec<FileEntry>,
}

/// What a valid package says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub materials: usize,
    pub textures: usize,
    pub files: usize,
    pub meshes: usize,
    pub vertices: u64,
    pub triangles: u64,
    pub mesh_bytes: u64,
    pub placements: usize,
    pub tarball_sha256: String,
    pub tarball_size: u64,
}

pub fn check_package(bytes: &[u8]) -> Result<Verified, VerifyError> {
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
        .ok_or_else(|| VerifyError::Manifest("missing".into()))?;
    // The version first: a package of an older format has other fields.
    let head: Head = serde_json::from_slice(manifest_bytes)
        .map_err(|error| VerifyError::Manifest(error.to_string()))?;
    if head.format != "carsymart" {
        return Err(VerifyError::Manifest("unknown format".into()));
    }
    if head.schema_version != crate::build::SCHEMA_VERSION {
        return Err(VerifyError::OldVersion(head.schema_version));
    }
    let manifest: Manifest = serde_json::from_slice(manifest_bytes)
        .map_err(|error| VerifyError::Manifest(error.to_string()))?;
    if manifest.ships_in_distribution {
        return Err(VerifyError::Manifest(
            "an unreviewed package must not claim to ship".into(),
        ));
    }
    if manifest.source.tarball_sha256.len() != 64 {
        return Err(VerifyError::Manifest(
            "the source SHA-256 is malformed".into(),
        ));
    }
    let listed: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    let present: Vec<&str> = contents
        .keys()
        .copied()
        .filter(|name| *name != MANIFEST)
        .collect();
    let mut sorted_listed = listed.clone();
    sorted_listed.sort_unstable();
    let mut sorted_present = present;
    sorted_present.sort_unstable();
    if sorted_listed != sorted_present {
        return Err(VerifyError::Manifest(
            "the files listed differ from the files present".into(),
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
        } else if file.path.ends_with(".msh") {
            // Binary blob: checked structurally below, not as text.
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
    let textures = listed.iter().filter(|p| p.ends_with(".png")).count();
    if textures != manifest.counts.textures {
        return Err(VerifyError::Manifest("texture count differs".into()));
    }
    let (vertices, triangles, mesh_bytes, mesh_ids) = check_meshes(&contents, &manifest)?;
    check_placements(&contents, &manifest, &mesh_ids)?;
    Ok(Verified {
        placements: manifest.counts.placements,
        materials: manifest.counts.materials,
        textures,
        files: listed.len(),
        meshes: manifest.counts.meshes,
        vertices,
        triangles,
        mesh_bytes,
        tarball_sha256: manifest.source.tarball_sha256,
        tarball_size: manifest.source.tarball_size,
    })
}

/// The sanity gate over every mesh; failures are summarised by reason, not
/// reported one at a time. Returns the totals read from the blobs.
fn check_meshes(
    contents: &BTreeMap<&str, &[u8]>,
    manifest: &Manifest,
) -> Result<(u64, u64, u64, std::collections::BTreeSet<String>), VerifyError> {
    let file = |name: &str| -> Result<&[u8], VerifyError> {
        contents
            .get(name)
            .copied()
            .ok_or_else(|| VerifyError::Manifest(format!("`{name}` is missing")))
    };
    let meshes: MeshesFile = serde_json::from_slice(file("meshes.json")?)
        .map_err(|error| VerifyError::Manifest(format!("meshes.json: {error}")))?;
    let materials: MaterialsIds = serde_json::from_slice(file("materials.json")?)
        .map_err(|error| VerifyError::Manifest(format!("materials.json: {error}")))?;
    if meshes.schema_version != manifest.schema_version {
        return Err(VerifyError::OldVersion(meshes.schema_version));
    }
    let known: std::collections::BTreeSet<&str> =
        materials.materials.iter().map(|m| m.id.as_str()).collect();
    let listed_blobs = contents.keys().filter(|n| n.ends_with(".msh")).count();
    if meshes.meshes.len() != manifest.counts.meshes || listed_blobs != meshes.meshes.len() {
        return Err(VerifyError::Manifest("mesh count differs".into()));
    }
    let mut summary: BTreeMap<String, usize> = BTreeMap::new();
    let mut failed = 0usize;
    let (mut vertices, mut triangles, mut bytes) = (0u64, 0u64, 0u64);
    let mut seen = std::collections::BTreeSet::new();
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
            bytes += mesh.bytes;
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
    if (vertices, triangles, bytes)
        != (
            manifest.counts.vertices,
            manifest.counts.triangles,
            manifest.counts.mesh_bytes,
        )
    {
        return Err(VerifyError::Manifest(
            "the mesh totals differ from the manifest".into(),
        ));
    }
    let ids = meshes.meshes.iter().map(|m| m.id.clone()).collect();
    Ok((vertices, triangles, bytes, ids))
}

/// Position limit of a placement, in metres.
const MAX_POSITION: f64 = 100_000.0;
/// Per-axis scale of a placement must lie in `[1 / MAX_SCALE, MAX_SCALE]`.
const MAX_SCALE: f64 = 1_000.0;

#[derive(Debug, Deserialize)]
struct PlacementLevel {
    id: String,
    placements: usize,
}

#[derive(Debug, Deserialize)]
struct Placement {
    mesh: String,
    level: String,
    kind: String,
    position: [f64; 3],
    rotation: [f64; 4],
    scale: [f64; 3],
    #[serde(default)]
    materials: Vec<Option<String>>,
}

#[derive(Debug, Deserialize)]
struct PlacementsFile {
    schema_version: u32,
    levels: Vec<PlacementLevel>,
    placements: Vec<Placement>,
}

/// The sanity gate over `placements.json`: every mesh and material exists,
/// every number is finite, positions and scales are inside their bounds and the
/// rotation is a unit quaternion. Failures are summarised by reason.
fn check_placements(
    contents: &BTreeMap<&str, &[u8]>,
    manifest: &Manifest,
    mesh_ids: &std::collections::BTreeSet<String>,
) -> Result<(), VerifyError> {
    let file = |name: &str| -> Result<&[u8], VerifyError> {
        contents
            .get(name)
            .copied()
            .ok_or_else(|| VerifyError::Manifest(format!("`{name}` is missing")))
    };
    let parsed: PlacementsFile = serde_json::from_slice(file("placements.json")?)
        .map_err(|error| VerifyError::Manifest(format!("placements.json: {error}")))?;
    if parsed.schema_version != manifest.schema_version {
        return Err(VerifyError::OldVersion(parsed.schema_version));
    }
    let materials: MaterialsIds = serde_json::from_slice(file("materials.json")?)
        .map_err(|error| VerifyError::Manifest(format!("materials.json: {error}")))?;
    let known: std::collections::BTreeSet<&str> =
        materials.materials.iter().map(|m| m.id.as_str()).collect();
    if parsed.placements.len() != manifest.counts.placements {
        return Err(VerifyError::Manifest("placement count differs".into()));
    }
    let levels: BTreeMap<&str, usize> = parsed
        .levels
        .iter()
        .map(|l| (l.id.as_str(), l.placements))
        .collect();
    let mut per_level: BTreeMap<&str, usize> = BTreeMap::new();
    let mut summary: BTreeMap<String, usize> = BTreeMap::new();
    let mut failed = 0usize;
    for p in &parsed.placements {
        let verdict = (|| -> Result<(), &'static str> {
            if !mesh_ids.contains(&p.mesh) {
                return Err("unknown_mesh");
            }
            if !levels.contains_key(p.level.as_str()) {
                return Err("unknown_level");
            }
            if !matches!(
                p.kind.as_str(),
                "static_actor" | "instanced" | "blueprint" | "foliage"
            ) {
                return Err("unknown_kind");
            }
            let numbers = p.position.iter().chain(&p.rotation).chain(&p.scale);
            if numbers.clone().any(|v| !v.is_finite()) {
                return Err("not_finite");
            }
            if p.position.iter().any(|v| v.abs() > MAX_POSITION) {
                return Err("position_out_of_range");
            }
            if p.scale
                .iter()
                .any(|v| v.abs() > MAX_SCALE || v.abs() < 1.0 / MAX_SCALE)
            {
                return Err("scale_out_of_range");
            }
            let norm = p.rotation.iter().map(|v| v * v).sum::<f64>().sqrt();
            if (norm - 1.0).abs() > 1e-4 {
                return Err("rotation_not_unit");
            }
            if p.materials
                .iter()
                .flatten()
                .any(|id| !known.contains(id.as_str()))
            {
                return Err("unknown_material");
            }
            Ok(())
        })();
        match verdict {
            Ok(()) => *per_level.entry(p.level.as_str()).or_default() += 1,
            Err(reason) => {
                failed += 1;
                *summary.entry(reason.to_string()).or_default() += 1;
            }
        }
    }
    if failed > 0 {
        return Err(VerifyError::Placements {
            failed,
            total: parsed.placements.len(),
            summary,
        });
    }
    for (id, count) in &levels {
        if per_level.get(id).copied().unwrap_or(0) != *count {
            return Err(VerifyError::Manifest(
                "the placements of a level differ from its count".into(),
            ));
        }
    }
    Ok(())
}

/// A mesh read back from a package (for the dev export helper).
#[derive(Debug)]
pub struct ReadMesh {
    pub info: MeshInfo,
    pub mesh: PackedMesh,
}

/// Reads the meshes with the given ids (all of them when `ids` is empty) from a
/// package that has already been verified.
pub fn read_meshes(bytes: &[u8], ids: &[String]) -> Result<Vec<ReadMesh>, VerifyError> {
    let entries = container::read(bytes, &ReadLimits::default())?;
    let find = |name: &str| {
        entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_slice())
            .ok_or_else(|| VerifyError::Manifest(format!("`{name}` is missing")))
    };
    let meshes: MeshesFile = serde_json::from_slice(find("meshes.json")?)
        .map_err(|error| VerifyError::Manifest(format!("meshes.json: {error}")))?;
    let mut out = Vec::new();
    for info in meshes.meshes {
        if !ids.is_empty() && !ids.contains(&info.id) {
            continue;
        }
        let mesh = PackedMesh::decode(find(&info.file)?).map_err(|error| VerifyError::File {
            path: info.file.clone(),
            problem: match error {
                crate::meshpack::PackError::Limit(_) => "mesh above the limits",
                _ => "damaged mesh blob",
            },
        })?;
        out.push(ReadMesh { info, mesh });
    }
    Ok(out)
}
