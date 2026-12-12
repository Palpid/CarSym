//! From what the pass collected to an art package: choose the closure of the
//! map (levels and map-named assets, their meshes' materials, parent chains and
//! textures), give everything generated names, check the deny-list over every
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
use crate::pass::PassData;

pub const SCHEMA_VERSION: u32 = 1;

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
}

#[derive(Debug, Default)]
pub struct Selection {
    /// Material package to its effective look, sorted by package.
    pub materials: BTreeMap<String, Effective>,
    /// Texture package of every kept texture.
    pub textures: BTreeSet<String>,
    pub stats: SelectionStats,
}

fn flatten(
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
    let mut material_seeds: BTreeSet<String> = BTreeSet::new();
    let mut texture_seeds: BTreeSet<String> = BTreeSet::new();
    for seed in &seeds {
        if let Some(materials) = data.meshes.get(*seed) {
            stats.seed_meshes += 1;
            material_seeds.extend(materials.iter().cloned());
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

const GENERIC_LICENCE: &str = "Textures and materials extracted from the CARLA content tarball.\n\
Declared licence of the content: Creative Commons Attribution 4.0 International.\n\
Attribution: CARLA Simulator, CVC/UAB, https://carla.org\n\
Third-party content inside the tarball keeps its own licence and has not been verified.\n\
This package is pending verification and must not be redistributed until it has been reviewed.\n";

/// Where the local mapping of generated ids to original paths goes.
#[derive(Debug, Serialize)]
struct Mapping<'a> {
    textures: Vec<MappingTexture<'a>>,
    materials: Vec<MappingMaterial<'a>>,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub materials: usize,
    pub textures: usize,
    pub texture_bytes: u64,
    pub package_bytes: u64,
    pub package_sha256: String,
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
        stage: "textures_materials",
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
    })
}
