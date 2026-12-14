//! From what the pass collected to an art package: choose the closure of the
//! map (levels and map-named assets, their meshes and their materials, parent
//! chains and textures), give everything generated names, check the deny-list over every
//! generated name and text, and write the package and the local mapping.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;

use carla_inventory::sha256_hex;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::container::{self, Source, WriteError};
use crate::deny::denied_word;
use crate::material::{MaterialRecord, Slot};
use crate::meshpack::PackedMesh;
use crate::pass::PassData;
use crate::placement::{self, Resolved};

/// Format version of the art package. 1 was stage 1 (textures and materials
/// only); 2 added the meshes (`meshes.json`, `meshes/*.msh`); 3 adds the
/// placements (`placements.json`). A package of an older version is refused by
/// [`crate::verify`] with a typed error (the format is unpublished).
pub const SCHEMA_VERSION: u32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("a generated name or text contains the denied word `{word}` ({what})")]
    Denied { word: &'static str, what: String },
    #[error("the package would hold {0} bytes of textures, above the limit of {1}")]
    TooBig(u64, u64),
    #[error("cannot write the package: {0}")]
    Write(#[from] WriteError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot encode JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// The effective, flattened look of a material (its own values over its parents').
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Effective {
    pub textures: BTreeMap<Slot, String>,
    pub roughness: Option<f64>,
    pub metallic: Option<f64>,
    pub base_color: Option<[f64; 4]>,
    pub two_sided: Option<bool>,
    pub blend_mode: Option<String>,
}

/// What the closure of the map contains and what it had to leave out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionStats {
    pub seed_packages: usize,
    pub seed_meshes: usize,
    pub materials_referenced: usize,
    pub materials_missing: usize,
    pub materials_denied: usize,
    pub parents_folded: usize,
    pub textures_referenced: usize,
    pub textures_missing: usize,
    pub textures_engine: usize,
    pub textures_denied: usize,
    pub texture_assets_without_png: usize,
    pub unique_pngs: usize,
    pub other_slot_bindings_dropped: usize,
    /// Seed meshes whose geometry was packed.
    pub meshes_packed: usize,
    /// Seed meshes whose geometry was read but could not be packed, by reason.
    pub mesh_skips: BTreeMap<&'static str, usize>,
    /// Seed meshes the levels place that are denied by the deny-list.
    pub meshes_denied: usize,
    /// Seed meshes the levels place that are not in the tarball or did not parse.
    pub meshes_missing: usize,
    /// Packed meshes that have more than one level of detail (level 0 is used).
    pub meshes_multi_lod: usize,
    /// Packed meshes whose source has polygons with more than three sides.
    pub meshes_with_ngons: usize,
}

#[derive(Debug, Default)]
pub struct Selection {
    /// Material package to its effective look, sorted by package.
    pub materials: BTreeMap<String, Effective>,
    /// Texture package of every kept texture.
    pub textures: BTreeSet<String>,
    /// Package of every seed mesh that has packed geometry.
    pub meshes: BTreeSet<String>,
    /// Where the levels place the meshes, before the meshes have ids.
    pub placements: Resolved,
    pub stats: SelectionStats,
}

pub(crate) fn flatten(
    start: &str,
    all: &BTreeMap<String, MaterialRecord>,
    folded: &mut BTreeSet<String>,
) -> Option<Effective> {
    let mut effective = Effective::default();
    let mut current = start.to_string();
    let mut seen = BTreeSet::new();
    for depth in 0..16 {
        let record = all.get(&current)?;
        if !seen.insert(current.clone()) {
            break;
        }
        if depth > 0 {
            folded.insert(current.clone());
        }
        for (slot, texture) in &record.textures {
            // A master's default emissive texture is not part of an instance's look.
            let inherited_default = depth > 0 && !record.is_instance && *slot == Slot::Emissive;
            if *slot != Slot::Other && !inherited_default {
                effective
                    .textures
                    .entry(*slot)
                    .or_insert_with(|| texture.clone());
            }
        }
        effective.roughness = effective.roughness.or(record.roughness);
        effective.metallic = effective.metallic.or(record.metallic);
        effective.base_color = effective.base_color.or(record.base_color);
        effective.two_sided = effective.two_sided.or(record.two_sided);
        if effective.blend_mode.is_none() {
            effective.blend_mode.clone_from(&record.blend_mode);
        }
        match &record.parent {
            Some(parent) => current = parent.clone(),
            None => break,
        }
    }
    Some(effective)
}

/// The closure of the map in `data`.
pub fn select(data: &PassData) -> Selection {
    let mut selection = Selection::default();
    let stats = &mut selection.stats;
    let seeds: BTreeSet<&String> = data
        .map_packages
        .iter()
        .chain(data.level_meshes.iter())
        .collect();
    stats.seed_packages = seeds.len();
    for placed in &data.level_meshes {
        if data.meshes.contains_key(placed) {
            continue;
        }
        if data.denied_packages.contains(placed) {
            stats.meshes_denied += 1;
        } else {
            stats.meshes_missing += 1;
        }
    }
    selection.placements =
        placement::resolve(&data.levels, &data.blueprints, &data.denied_packages);
    let stats = &mut selection.stats;
    let mut material_seeds: BTreeSet<String> = BTreeSet::new();
    // Materials that placements put over the slots of a mesh.
    material_seeds.extend(
        selection
            .placements
            .override_materials
            .iter()
            .filter(|m| data.materials.contains_key(*m) || data.denied_packages.contains(*m))
            .cloned(),
    );
    let mut texture_seeds: BTreeSet<String> = BTreeSet::new();
    for seed in &seeds {
        if let Some(materials) = data.meshes.get(*seed) {
            stats.seed_meshes += 1;
            material_seeds.extend(materials.iter().cloned());
            if let Some(record) = data.mesh_blobs.get(*seed) {
                stats.meshes_packed += 1;
                stats.meshes_multi_lod += usize::from(record.multi_lod);
                stats.meshes_with_ngons += usize::from(record.has_ngons);
                selection.meshes.insert((*seed).clone());
            } else if let Some((reason, _)) = data.mesh_skipped.get(*seed) {
                *stats.mesh_skips.entry(reason).or_default() += 1;
            }
        }
        if data.materials.contains_key(*seed) {
            material_seeds.insert((*seed).clone());
        }
        if data.textures.contains_key(*seed) {
            texture_seeds.insert((*seed).clone());
        }
    }
    stats.materials_referenced = material_seeds.len();
    let mut folded = BTreeSet::new();
    let mut wanted_textures = texture_seeds;
    for material in &material_seeds {
        if data.denied_packages.contains(material) {
            stats.materials_denied += 1;
            continue;
        }
        let Some(mut effective) = flatten(material, &data.materials, &mut folded) else {
            stats.materials_missing += 1;
            continue;
        };
        effective.textures.retain(|_, texture| {
            if data.denied_packages.contains(texture) {
                stats.textures_denied += 1;
                false
            } else if texture.starts_with("/Engine/") {
                stats.textures_engine += 1;
                false
            } else if !data.textures.contains_key(texture) {
                stats.textures_missing += 1;
                false
            } else {
                true
            }
        });
        wanted_textures.extend(effective.textures.values().cloned());
        selection.materials.insert(material.clone(), effective);
    }
    stats.parents_folded = folded.len();
    stats.textures_referenced = wanted_textures.len();
    selection.textures = wanted_textures;
    // Other-slot bindings are not carried; count them for the report.
    stats.other_slot_bindings_dropped = material_seeds
        .iter()
        .filter_map(|m| data.materials.get(m))
        .map(|r| r.textures.iter().filter(|(s, _)| *s == Slot::Other).count())
        .sum();
    selection
}

#[derive(Serialize)]
struct TextureOut<'a> {
    id: &'a str,
    file: String,
    width: u32,
    height: u32,
    bytes: u64,
    sha256: &'a str,
}

#[derive(Serialize)]
struct MaterialOut {
    id: String,
    blend_mode: &'static str,
    two_sided: bool,
    base_color_factor: Option<[f64; 4]>,
    roughness: Option<f64>,
    metallic: Option<f64>,
    textures: BTreeMap<&'static str, String>,
}

#[derive(Serialize)]
struct MaterialsFile<'a> {
    schema_version: u32,
    materials: Vec<MaterialOut>,
    textures: Vec<TextureOut<'a>>,
}

#[derive(Serialize)]
struct MeshOut {
    id: String,
    file: String,
    vertices: usize,
    triangles: usize,
    bytes: u64,
    sha256: String,
    bbox_min: [f32; 3],
    bbox_max: [f32; 3],
    /// The material id of each slot of the mesh, `null` when the material was
    /// not extracted (denied, missing or outside the content).
    slots: Vec<Option<String>>,
}

#[derive(Serialize)]
struct MeshesFile {
    schema_version: u32,
    meshes: Vec<MeshOut>,
}

#[derive(Serialize)]
struct PlacementOut {
    mesh: String,
    level: String,
    kind: &'static str,
    /// Metres, project frame.
    position: [f64; 3],
    /// Unit quaternion `[x, y, z, w]`.
    rotation: [f64; 4],
    /// Per-axis scale; a negative component is a mirror.
    scale: [f64; 3],
    /// Material id of each slot that a placement overrides, `null` where the
    /// slot keeps the mesh's own material or the override was not extracted.
    #[serde(skip_serializing_if = "Option::is_none")]
    materials: Option<Vec<Option<String>>>,
}

#[derive(Serialize)]
struct PlacementLevelOut {
    id: String,
    placements: usize,
}

#[derive(Serialize)]
struct PlacementsFile {
    schema_version: u32,
    frame: &'static str,
    levels: Vec<PlacementLevelOut>,
    placements: Vec<PlacementOut>,
}

/// The convention of `placements.json`, written into the file.
const PLACEMENT_FRAME: &str = "project frame: metres, Z up, right-handed. A placement maps a point p of the mesh blob to \
position + R(rotation) * (scale * p), with scale applied per axis first (a negative component is a mirror, which turns the \
triangle winding around) and rotation a unit quaternion [x, y, z, w].";

fn r4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4 + 0.0
}

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6 + 0.0
}

#[derive(Serialize)]
struct FileEntry {
    path: String,
    bytes: u64,
    sha256: String,
}

#[derive(Serialize)]
struct Counts {
    materials: usize,
    textures: usize,
    texture_bytes: u64,
    meshes: usize,
    vertices: u64,
    triangles: u64,
    mesh_bytes: u64,
    placements: usize,
}

#[derive(Serialize)]
struct SourceOut<'a> {
    description: &'static str,
    tarball_sha256: &'a str,
    tarball_size: u64,
}

#[derive(Serialize)]
struct ManifestOut<'a> {
    schema_version: u32,
    format: &'static str,
    stage: &'static str,
    map: &'a str,
    source: SourceOut<'a>,
    licence: &'static str,
    redistribution: &'static str,
    ships_in_distribution: bool,
    counts: Counts,
    files: Vec<FileEntry>,
}

fn neutral_blend(mode: Option<&str>) -> &'static str {
    match mode {
        None | Some("BLEND_Opaque") => "opaque",
        Some("BLEND_Masked") => "masked",
        Some("BLEND_Translucent") => "translucent",
        Some("BLEND_Additive") => "additive",
        Some("BLEND_Modulate") => "modulate",
        Some(_) => "unknown",
    }
}

const GENERIC_LICENCE: &str = "Textures, materials, meshes and placements extracted from the CARLA content tarball.\n\
Declared licence of the content: Creative Commons Attribution 4.0 International.\n\
Attribution: CARLA Simulator, CVC/UAB, https://carla.org\n\
Third-party content inside the tarball keeps its own licence and has not been verified.\n\
This package is pending verification and must not be redistributed until it has been reviewed.\n";

/// Where the local mapping of generated ids to original paths goes.
#[derive(Debug, Serialize)]
struct Mapping<'a> {
    textures: Vec<MappingTexture<'a>>,
    materials: Vec<MappingMaterial<'a>>,
    meshes: Vec<MappingMesh<'a>>,
    /// The original package of each generated level id of `placements.json`.
    levels: Vec<MappingLevel<'a>>,
    /// Blueprint classes that a level places and whose package was not read.
    missing_blueprints: &'a BTreeMap<String, u64>,
    /// Seed meshes that were read but not packed, with the reason and the error.
    skipped_meshes: Vec<MappingSkipped<'a>>,
}

#[derive(Debug, Serialize)]
struct MappingLevel<'a> {
    id: String,
    package: &'a str,
}

#[derive(Debug, Serialize)]
struct MappingSkipped<'a> {
    package: &'a str,
    reason: &'static str,
    detail: &'a str,
}

#[derive(Debug, Serialize)]
struct MappingMesh<'a> {
    id: String,
    package: &'a str,
    tar_path: &'a str,
    slot_material_packages: &'a [Option<String>],
}

#[derive(Debug, Serialize)]
struct MappingTexture<'a> {
    id: &'a str,
    package: &'a str,
    tar_path: &'a str,
    aliases: Vec<&'a str>,
}

#[derive(Debug, Serialize)]
struct MappingMaterial<'a> {
    id: String,
    package: &'a str,
}

/// What a finished run reports.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub materials: usize,
    pub textures: usize,
    pub texture_bytes: u64,
    pub package_bytes: u64,
    pub package_sha256: String,
    pub meshes: usize,
    pub vertices: u64,
    pub triangles: u64,
    pub mesh_bytes: u64,
    /// Meshes dropped by the sanity gate while writing, by reason.
    pub meshes_rejected: BTreeMap<&'static str, usize>,
    pub slots: usize,
    /// Slots whose material was not extracted.
    pub slots_unresolved: usize,
    pub placements: PlacementSummary,
}

/// What was written to `placements.json` and what was left out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlacementSummary {
    pub placements: usize,
    pub bytes: u64,
    /// Written placements by kind.
    pub by_kind: BTreeMap<&'static str, usize>,
    /// Written placements by generated level id.
    pub by_level: BTreeMap<String, usize>,
    /// Placements dropped because their mesh is not in the package, by reason.
    pub dropped: BTreeMap<String, usize>,
    /// Slots of written placements that carry an override material id, and
    /// overrides whose material was not extracted.
    pub override_slots: usize,
    pub override_unresolved: usize,
    /// Bounding box of the written positions (metres).
    pub bbox: Option<([f64; 3], [f64; 3])>,
    /// Distinct meshes that at least one written placement uses.
    pub meshes_used: usize,
    /// Typed reasons components or instances were not placed, with counts.
    pub skips: BTreeMap<&'static str, u64>,
    pub components_seen: BTreeMap<&'static str, u64>,
    pub other_components: BTreeMap<String, u64>,
    pub sheared: u64,
    pub defaulted_to_root: u64,
    pub level_transforms: u64,
    pub missing_blueprint_classes: usize,
}

fn check_text(what: &str, text: &str) -> Result<(), BuildError> {
    match denied_word(text) {
        Some(word) => Err(BuildError::Denied {
            word,
            what: what.to_string(),
        }),
        None => Ok(()),
    }
}

fn hash_file(path: &Path) -> Result<String, std::io::Error> {
    use std::io::Read;
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(sha256_hex(hasher.finalize()));
        }
        hasher.update(&buffer[..n]);
    }
}

/// Writes the art package to `out` and the local mapping to `mapping_out`.
/// Both are written to a temporary file first and renamed.
pub fn write_package(
    data: &PassData,
    selection: &Selection,
    map: &str,
    max_texture_bytes: u64,
    out: &Path,
    mapping_out: &Path,
) -> Result<Summary, BuildError> {
    // Texture ids: unique PNG contents, in package order.
    let mut by_sha: BTreeMap<&str, String> = BTreeMap::new();
    let mut unique: Vec<(String, &str)> = Vec::new();
    let mut ids: BTreeMap<&str, String> = BTreeMap::new();
    let mut aliases: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for package in &selection.textures {
        let Some(record) = data.textures.get(package) else {
            continue;
        };
        let id = match by_sha.get(record.png_sha256.as_str()) {
            Some(id) => {
                aliases.entry(id.clone()).or_default().push(package);
                id.clone()
            }
            None => {
                let id = format!("t{:04}", unique.len() + 1);
                by_sha.insert(&record.png_sha256, id.clone());
                unique.push((id.clone(), package));
                id
            }
        };
        ids.insert(package, id);
    }
    let texture_bytes: u64 = unique
        .iter()
        .filter_map(|(_, p)| data.textures.get(*p))
        .map(|r| r.png_size)
        .sum();
    if texture_bytes > max_texture_bytes {
        return Err(BuildError::TooBig(texture_bytes, max_texture_bytes));
    }

    let mut files: BTreeMap<String, Source> = BTreeMap::new();
    let mut entries: Vec<FileEntry> = Vec::new();
    let mut texture_out = Vec::new();
    for (id, package) in &unique {
        let record = &data.textures[*package];
        let name = format!("textures/{id}.png");
        entries.push(FileEntry {
            path: name.clone(),
            bytes: record.png_size,
            sha256: hash_file(&record.cache_file)?,
        });
        if entries
            .last()
            .is_some_and(|e| e.sha256 != record.png_sha256)
        {
            return Err(BuildError::Io(std::io::Error::other(
                "a cached texture changed on disk",
            )));
        }
        files.insert(name.clone(), Source::File(record.cache_file.clone()));
        texture_out.push((id.clone(), name, record));
    }
    let mut material_out = Vec::new();
    let mut mapping_materials = Vec::new();
    for (index, (package, effective)) in selection.materials.iter().enumerate() {
        let id = format!("m{:04}", index + 1);
        let mut textures = BTreeMap::new();
        for (slot, texture) in &effective.textures {
            if let Some(texture_id) = ids.get(texture.as_str()) {
                textures.insert(slot.key(), texture_id.clone());
            }
        }
        material_out.push(MaterialOut {
            id: id.clone(),
            blend_mode: neutral_blend(effective.blend_mode.as_deref()),
            two_sided: effective.two_sided.unwrap_or(false),
            base_color_factor: effective.base_color,
            roughness: effective.roughness,
            metallic: effective.metallic,
            textures,
        });
        mapping_materials.push(MappingMaterial { id, package });
    }
    // Meshes: the sanity gate over every blob, ids in package order, slots
    // pointing to the generated material ids.
    let material_ids: BTreeMap<&str, &str> = mapping_materials
        .iter()
        .map(|m| (m.package, m.id.as_str()))
        .collect();
    let mut mesh_out: Vec<MeshOut> = Vec::new();
    let mut mapping_meshes: Vec<MappingMesh> = Vec::new();
    let mut meshes_rejected: BTreeMap<&'static str, usize> = BTreeMap::new();
    let (mut vertices, mut triangles, mut mesh_bytes) = (0u64, 0u64, 0u64);
    let (mut slots_total, mut slots_unresolved) = (0usize, 0usize);
    for package in &selection.meshes {
        let record = &data.mesh_blobs[package];
        let bytes = fs::read(&record.cache_file)?;
        if sha256_hex(Sha256::digest(&bytes)) != record.sha256 {
            return Err(BuildError::Io(std::io::Error::other(
                "a cached mesh changed on disk",
            )));
        }
        let verdict = PackedMesh::decode(&bytes)
            .map_err(|_| "undecodable")
            .and_then(|mesh| mesh.sanity(record.slots.len()));
        if let Err(reason) = verdict {
            *meshes_rejected.entry(reason).or_default() += 1;
            continue;
        }
        let id = format!("g{:04}", mesh_out.len() + 1);
        let name = format!("meshes/{id}.msh");
        let slots: Vec<Option<String>> = record
            .slots
            .iter()
            .map(|slot| {
                slot.as_deref()
                    .and_then(|p| material_ids.get(p))
                    .map(|id| (*id).to_string())
            })
            .collect();
        slots_total += slots.len();
        slots_unresolved += slots.iter().filter(|s| s.is_none()).count();
        vertices += record.vertices as u64;
        triangles += record.triangles as u64;
        mesh_bytes += bytes.len() as u64;
        entries.push(FileEntry {
            path: name.clone(),
            bytes: bytes.len() as u64,
            sha256: record.sha256.clone(),
        });
        mesh_out.push(MeshOut {
            id: id.clone(),
            file: name.clone(),
            vertices: record.vertices,
            triangles: record.triangles,
            bytes: bytes.len() as u64,
            sha256: record.sha256.clone(),
            bbox_min: record.bbox_min,
            bbox_max: record.bbox_max,
            slots,
        });
        mapping_meshes.push(MappingMesh {
            id,
            package,
            tar_path: &record.tar_path,
            slot_material_packages: &record.slots,
        });
        files.insert(name, Source::Bytes(bytes));
    }
    // Placements: the mesh ids and material ids are known now.
    let mesh_ids: BTreeMap<&str, &str> = mapping_meshes
        .iter()
        .map(|m| (m.package, m.id.as_str()))
        .collect();
    let level_ids: Vec<String> = (0..selection.placements.levels.len())
        .map(|i| format!("l{:02}", i + 1))
        .collect();
    let mut placement_summary = PlacementSummary {
        skips: selection.placements.skips.clone(),
        components_seen: selection.placements.components_seen.clone(),
        other_components: selection.placements.other_components.clone(),
        sheared: selection.placements.sheared,
        defaulted_to_root: selection.placements.defaulted_to_root,
        level_transforms: selection.placements.level_transforms,
        missing_blueprint_classes: selection.placements.missing_blueprints.len(),
        ..PlacementSummary::default()
    };
    let mut placement_out: Vec<PlacementOut> = Vec::new();
    let mut used_meshes: BTreeSet<&str> = BTreeSet::new();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for placement in &selection.placements.placements {
        let Some(mesh_id) = mesh_ids.get(placement.mesh.as_str()) else {
            let reason = if data.denied_packages.contains(&placement.mesh) {
                "mesh_denied".to_string()
            } else if !data.meshes.contains_key(&placement.mesh) {
                "mesh_not_in_tarball".to_string()
            } else if let Some((reason, _)) = data.mesh_skipped.get(&placement.mesh) {
                format!("mesh_skipped_{reason}")
            } else if data.mesh_deferred.contains(&placement.mesh) {
                "mesh_not_read".to_string()
            } else {
                "mesh_rejected".to_string()
            };
            *placement_summary.dropped.entry(reason).or_default() += 1;
            continue;
        };
        let materials: Vec<Option<String>> = placement
            .materials
            .iter()
            .map(|slot| {
                slot.as_deref().and_then(|p| {
                    let found = material_ids.get(p).map(|id| (*id).to_string());
                    if found.is_none() {
                        placement_summary.override_unresolved += 1;
                    }
                    found
                })
            })
            .collect();
        let resolved_slots = materials.iter().flatten().count();
        placement_summary.override_slots += resolved_slots;
        let t = &placement.transform;
        let position = t.position.map(r4);
        for axis in 0..3 {
            lo[axis] = lo[axis].min(position[axis]);
            hi[axis] = hi[axis].max(position[axis]);
        }
        used_meshes.insert(mesh_id);
        *placement_summary
            .by_kind
            .entry(placement.kind.key())
            .or_default() += 1;
        *placement_summary
            .by_level
            .entry(level_ids[placement.level].clone())
            .or_default() += 1;
        placement_out.push(PlacementOut {
            mesh: (*mesh_id).to_string(),
            level: level_ids[placement.level].clone(),
            kind: placement.kind.key(),
            position,
            rotation: t.rotation.map(r6),
            scale: t.scale.map(r6),
            materials: (resolved_slots > 0).then_some(materials),
        });
    }
    placement_summary.placements = placement_out.len();
    placement_summary.meshes_used = used_meshes.len();
    placement_summary.bbox = (!placement_out.is_empty()).then_some((lo, hi));
    let placements_json = serde_json::to_vec(&PlacementsFile {
        schema_version: SCHEMA_VERSION,
        frame: PLACEMENT_FRAME,
        levels: level_ids
            .iter()
            .map(|id| PlacementLevelOut {
                id: id.clone(),
                placements: placement_summary.by_level.get(id).copied().unwrap_or(0),
            })
            .collect(),
        placements: placement_out,
    })?;
    placement_summary.bytes = placements_json.len() as u64;
    let meshes_json = serde_json::to_vec_pretty(&MeshesFile {
        schema_version: SCHEMA_VERSION,
        meshes: mesh_out,
    })?;
    let materials_json = serde_json::to_vec_pretty(&MaterialsFile {
        schema_version: SCHEMA_VERSION,
        materials: material_out,
        textures: texture_out
            .iter()
            .map(|(id, name, record)| TextureOut {
                id,
                file: name.clone(),
                width: record.width,
                height: record.height,
                bytes: record.png_size,
                sha256: &record.png_sha256,
            })
            .collect(),
    })?;
    let licences = data
        .licence_text
        .as_deref()
        .map(|text| format!("{GENERIC_LICENCE}\nLicence file of the source:\n{text}\n"))
        .unwrap_or_else(|| GENERIC_LICENCE.to_string());
    for (name, bytes) in [
        ("materials.json", materials_json.as_slice()),
        ("meshes.json", meshes_json.as_slice()),
        ("placements.json", placements_json.as_slice()),
        ("LICENSES", licences.as_bytes()),
    ] {
        entries.push(FileEntry {
            path: name.to_string(),
            bytes: bytes.len() as u64,
            sha256: sha256_hex(Sha256::digest(bytes)),
        });
        files.insert(name.to_string(), Source::Bytes(bytes.to_vec()));
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let manifest = ManifestOut {
        schema_version: SCHEMA_VERSION,
        format: "carsymart",
        stage: "textures_materials_meshes_placements",
        map,
        source: SourceOut {
            description: "CARLA 0.9.15 content tarball 20231108_c5101a5.tar.gz",
            tarball_sha256: &data.tarball_sha256,
            tarball_size: data.tarball_size,
        },
        licence: "CC-BY-4.0 (declared by the source; third-party content unverified)",
        redistribution: "pending_verification",
        ships_in_distribution: false,
        counts: Counts {
            materials: selection.materials.len(),
            textures: unique.len(),
            texture_bytes,
            meshes: mapping_meshes.len(),
            vertices,
            triangles,
            mesh_bytes,
            placements: placement_summary.placements,
        },
        files: entries,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;
    // The deny-list over everything generated: names, manifest and materials.
    for name in files.keys() {
        check_text("file name", name)?;
    }
    check_text(
        "MANIFEST.json",
        std::str::from_utf8(&manifest_json).unwrap_or(""),
    )?;
    check_text(
        "materials.json",
        std::str::from_utf8(&materials_json).unwrap_or(""),
    )?;
    check_text(
        "meshes.json",
        std::str::from_utf8(&meshes_json).unwrap_or(""),
    )?;
    check_text(
        "placements.json",
        std::str::from_utf8(&placements_json).unwrap_or(""),
    )?;
    check_text("LICENSES", &licences)?;

    let temporary = out.with_extension("carsymart.tmp");
    {
        let mut writer = BufWriter::new(fs::File::create(&temporary)?);
        container::write_to(&mut writer, &files, &manifest_json)?;
        writer.flush()?;
    }
    fs::rename(&temporary, out)?;
    let mapping = Mapping {
        textures: unique
            .iter()
            .map(|(id, package)| MappingTexture {
                id,
                package,
                tar_path: &data.textures[*package].tar_path,
                aliases: aliases.get(id).cloned().unwrap_or_default(),
            })
            .collect(),
        materials: mapping_materials,
        meshes: mapping_meshes,
        levels: selection
            .placements
            .levels
            .iter()
            .zip(&level_ids)
            .map(|(package, id)| MappingLevel {
                id: id.clone(),
                package,
            })
            .collect(),
        missing_blueprints: &selection.placements.missing_blueprints,
        skipped_meshes: data
            .mesh_skipped
            .iter()
            .filter(|(package, _)| {
                data.level_meshes.contains(*package) || data.map_packages.contains(*package)
            })
            .map(|(package, (reason, detail))| MappingSkipped {
                package,
                reason,
                detail,
            })
            .collect(),
    };
    let temporary = mapping_out.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(&mapping)?)?;
    fs::rename(&temporary, mapping_out)?;
    Ok(Summary {
        materials: selection.materials.len(),
        textures: unique.len(),
        texture_bytes,
        package_bytes: fs::metadata(out)?.len(),
        package_sha256: hash_file(out)?,
        meshes: mapping.meshes.len(),
        vertices,
        triangles,
        mesh_bytes,
        meshes_rejected,
        slots: slots_total,
        slots_unresolved,
        placements: placement_summary,
    })
}
