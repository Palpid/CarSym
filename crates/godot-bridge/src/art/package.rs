//! A `.carsymart` package opened for presentation: the manifest and the JSON
//! tables are parsed at open time, the mesh blobs and textures on demand.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::blob::{self, MeshBlob};
use super::container::{Container, Entry, Limits, MANIFEST};
use super::error::ArtError;
use super::transform::{godot_matrix, is_mirrored};

/// The only format version this reader understands.
pub const FORMAT_VERSION: i64 = 3;

#[derive(Debug, Deserialize)]
struct Header {
    schema_version: i64,
}

#[derive(Debug, Deserialize)]
struct FileRecord {
    path: String,
    bytes: u64,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct ManifestDoc {
    format: String,
    map: String,
    #[serde(default)]
    licence: String,
    #[serde(default)]
    redistribution: String,
    files: Vec<FileRecord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Material {
    pub id: String,
    pub blend_mode: String,
    #[serde(default)]
    pub two_sided: bool,
    #[serde(default)]
    pub base_color_factor: Option<[f32; 4]>,
    #[serde(default)]
    pub roughness: Option<f32>,
    #[serde(default)]
    pub metallic: Option<f32>,
    #[serde(default)]
    pub textures: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Texture {
    pub id: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Deserialize)]
struct MaterialsDoc {
    schema_version: i64,
    materials: Vec<Material>,
    textures: Vec<Texture>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MeshInfo {
    pub id: String,
    pub file: String,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub slots: Vec<Option<String>>,
}

#[derive(Debug, Deserialize)]
struct MeshesDoc {
    schema_version: i64,
    meshes: Vec<MeshInfo>,
}

#[derive(Debug, Deserialize)]
struct PlacementRecord {
    mesh: String,
    kind: String,
    position: [f64; 3],
    rotation: [f64; 4],
    scale: [f64; 3],
    #[serde(default)]
    materials: Option<Vec<Option<String>>>,
}

#[derive(Debug, Deserialize)]
struct PlacementsDoc {
    schema_version: i64,
    placements: Vec<PlacementRecord>,
}

/// One placement with its mesh resolved to an index of [`Package::meshes`].
#[derive(Debug, Clone)]
pub struct Placement {
    pub mesh: usize,
    pub kind: String,
    pub position: [f64; 3],
    pub rotation: [f64; 4],
    pub scale: [f64; 3],
    /// Material overrides by slot; empty when the placement has none.
    pub materials: Vec<Option<String>>,
}

/// Which placements to take: those within `radius` metres of `center` (project
/// frame X and Y, the extent of the mesh included), or all of them.
#[derive(Debug, Clone, Copy)]
pub struct Selection {
    pub center: [f64; 2],
    pub radius: Option<f64>,
    /// Side of the square cells that split a group so that far parts can be culled; 0 for none.
    pub cell: f64,
}

/// Instances that share a mesh, a winding and material overrides, within one cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub mesh: String,
    pub mirrored: bool,
    pub overrides: Vec<Option<String>>,
    pub cell: (i64, i64),
    /// 12 floats per instance, see [`godot_matrix`].
    pub transforms: Vec<f32>,
    /// Distance from the selection center to the cell center, for ordering.
    pub distance: f64,
}

impl Group {
    pub fn count(&self) -> usize {
        self.transforms.len() / 12
    }
}

pub struct Package<R> {
    container: Container<R>,
    manifest: ManifestDoc,
    hashes: HashMap<String, (u64, String)>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    pub meshes: Vec<MeshInfo>,
    pub placements: Vec<Placement>,
    mesh_index: HashMap<String, usize>,
    texture_index: HashMap<String, usize>,
}

fn json_error(entry: &str, error: impl std::fmt::Display) -> ArtError {
    ArtError::Json {
        entry: entry.to_string(),
        message: error.to_string(),
    }
}

fn parse<T: for<'de> Deserialize<'de>>(entry: &str, bytes: &[u8]) -> Result<T, ArtError> {
    serde_json::from_slice(bytes).map_err(|e| json_error(entry, e))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

impl<R: Read + Seek> Package<R> {
    pub fn open(reader: R, limits: Limits) -> Result<Self, ArtError> {
        let mut container = Container::open(reader, limits)?;
        let manifest_bytes = container.read(MANIFEST)?;
        let version: Header = parse(MANIFEST, &manifest_bytes)?;
        if version.schema_version != FORMAT_VERSION {
            return Err(ArtError::Version {
                found: version.schema_version,
                expected: FORMAT_VERSION,
            });
        }
        let manifest: ManifestDoc = parse(MANIFEST, &manifest_bytes)?;
        if manifest.format != "carsymart" {
            return Err(json_error(MANIFEST, "the format is not `carsymart`"));
        }
        let hashes: HashMap<String, (u64, String)> = manifest
            .files
            .iter()
            .map(|f| (f.path.clone(), (f.bytes, f.sha256.clone())))
            .collect();
        let mut package = Self {
            container,
            manifest,
            hashes,
            materials: Vec::new(),
            textures: Vec::new(),
            meshes: Vec::new(),
            placements: Vec::new(),
            mesh_index: HashMap::new(),
            texture_index: HashMap::new(),
        };
        package.load_tables()?;
        Ok(package)
    }

    /// Reads an entry and checks it against the size and hash of the manifest.
    fn verified(&mut self, name: &str) -> Result<Vec<u8>, ArtError> {
        let bytes = self.container.read(name)?;
        let (size, hash) = self
            .hashes
            .get(name)
            .ok_or_else(|| ArtError::Missing(format!("{name} in MANIFEST.json")))?;
        if bytes.len() as u64 != *size || hex(&Sha256::digest(&bytes)) != *hash {
            return Err(ArtError::Hash(name.to_string()));
        }
        Ok(bytes)
    }

    fn load_tables(&mut self) -> Result<(), ArtError> {
        let check = |entry: &str, found: i64| {
            if found == FORMAT_VERSION {
                Ok(())
            } else {
                Err(json_error(
                    entry,
                    "the schema version of this table is not 3",
                ))
            }
        };
        let bytes = self.verified("materials.json")?;
        let doc: MaterialsDoc = parse("materials.json", &bytes)?;
        check("materials.json", doc.schema_version)?;
        self.materials = doc.materials;
        self.textures = doc.textures;
        let bytes = self.verified("meshes.json")?;
        let doc: MeshesDoc = parse("meshes.json", &bytes)?;
        check("meshes.json", doc.schema_version)?;
        self.meshes = doc.meshes;
        let bytes = self.verified("placements.json")?;
        let doc: PlacementsDoc = parse("placements.json", &bytes)?;
        check("placements.json", doc.schema_version)?;

        for (i, texture) in self.textures.iter().enumerate() {
            if self.texture_index.insert(texture.id.clone(), i).is_some() {
                return Err(ArtError::Inconsistent(format!(
                    "texture `{}` twice",
                    texture.id
                )));
            }
            if self.container.entry(&texture.file).is_none() {
                return Err(ArtError::Missing(texture.file.clone()));
            }
        }
        let materials: HashMap<&str, ()> =
            self.materials.iter().map(|m| (m.id.as_str(), ())).collect();
        for material in &self.materials {
            for texture in material.textures.values() {
                if !self.texture_index.contains_key(texture) {
                    return Err(ArtError::Unknown {
                        kind: "texture",
                        id: texture.clone(),
                    });
                }
            }
        }
        for (i, mesh) in self.meshes.iter().enumerate() {
            if self.mesh_index.insert(mesh.id.clone(), i).is_some() {
                return Err(ArtError::Inconsistent(format!("mesh `{}` twice", mesh.id)));
            }
            if self.container.entry(&mesh.file).is_none() {
                return Err(ArtError::Missing(mesh.file.clone()));
            }
            for slot in mesh.slots.iter().flatten() {
                if !materials.contains_key(slot.as_str()) {
                    return Err(ArtError::Unknown {
                        kind: "material",
                        id: slot.clone(),
                    });
                }
            }
        }
        let mut placements = Vec::with_capacity(doc.placements.len());
        for record in doc.placements {
            let mesh = *self
                .mesh_index
                .get(&record.mesh)
                .ok_or_else(|| ArtError::Unknown {
                    kind: "mesh",
                    id: record.mesh.clone(),
                })?;
            let finite = record
                .position
                .iter()
                .chain(&record.rotation)
                .chain(&record.scale)
                .all(|v| v.is_finite());
            if !finite || record.scale.iter().any(|s| s.abs() < 1e-6) {
                return Err(ArtError::Inconsistent(format!(
                    "a placement of `{}` has a bad transform",
                    record.mesh
                )));
            }
            let overrides = record.materials.unwrap_or_default();
            for id in overrides.iter().flatten() {
                if !materials.contains_key(id.as_str()) {
                    return Err(ArtError::Unknown {
                        kind: "material",
                        id: id.clone(),
                    });
                }
            }
            placements.push(Placement {
                mesh,
                kind: record.kind,
                position: record.position,
                rotation: record.rotation,
                scale: record.scale,
                materials: overrides,
            });
        }
        self.placements = placements;
        Ok(())
    }

    pub fn map(&self) -> &str {
        &self.manifest.map
    }

    pub fn licence(&self) -> &str {
        &self.manifest.licence
    }

    pub fn redistribution(&self) -> &str {
        &self.manifest.redistribution
    }

    /// The `Attribution:` line of the `LICENSES` entry, when it has one.
    pub fn attribution(&mut self) -> Option<String> {
        let text = self.verified("LICENSES").ok()?;
        String::from_utf8_lossy(&text)
            .lines()
            .find_map(|l| l.strip_prefix("Attribution:").map(|a| a.trim().to_string()))
    }

    pub fn mesh_info(&self, id: &str) -> Result<&MeshInfo, ArtError> {
        self.mesh_index
            .get(id)
            .map(|&i| &self.meshes[i])
            .ok_or_else(|| ArtError::Unknown {
                kind: "mesh",
                id: id.to_string(),
            })
    }

    /// Decodes one mesh blob after checking its hash and its slot table.
    pub fn mesh(&mut self, id: &str) -> Result<MeshBlob, ArtError> {
        let info = self.mesh_info(id)?.clone();
        let bytes = self.verified(&info.file)?;
        let blob = blob::decode(&bytes).map_err(|reason| ArtError::Blob {
            id: id.to_string(),
            reason,
        })?;
        if blob
            .ranges
            .iter()
            .any(|r| r.slot as usize >= info.slots.len())
        {
            return Err(ArtError::Blob {
                id: id.to_string(),
                reason: "a range names a slot the mesh does not have",
            });
        }
        Ok(blob)
    }

    /// Where the PNG of a texture is: its offset and size in the file.
    pub fn texture_entry(&self, id: &str) -> Result<Entry, ArtError> {
        let index = *self
            .texture_index
            .get(id)
            .ok_or_else(|| ArtError::Unknown {
                kind: "texture",
                id: id.to_string(),
            })?;
        self.container
            .entry(&self.textures[index].file)
            .ok_or_else(|| ArtError::Missing(self.textures[index].file.clone()))
    }

    /// The placements of the selection, grouped for instancing, nearest cell first.
    pub fn groups(&self, selection: &Selection) -> Vec<Group> {
        type Key = (usize, bool, Vec<Option<String>>, (i64, i64));
        let mut groups: BTreeMap<Key, Vec<f32>> = BTreeMap::new();
        for p in &self.placements {
            let info = &self.meshes[p.mesh];
            if let Some(radius) = selection.radius {
                let extent = (0..3)
                    .map(|a| (f64::from(info.bbox_max[a]) - f64::from(info.bbox_min[a])).abs())
                    .fold(0.0f64, |acc, v| acc + v * v)
                    .sqrt()
                    * p.scale.iter().fold(0.0f64, |m, s| m.max(s.abs()));
                let (dx, dy) = (
                    p.position[0] - selection.center[0],
                    p.position[1] - selection.center[1],
                );
                if dx.hypot(dy) > radius + extent {
                    continue;
                }
            }
            let cell = if selection.cell > 0.0 {
                (
                    (p.position[0] / selection.cell).floor() as i64,
                    (p.position[1] / selection.cell).floor() as i64,
                )
            } else {
                (0, 0)
            };
            let key = (p.mesh, is_mirrored(p.scale), p.materials.clone(), cell);
            groups
                .entry(key)
                .or_default()
                .extend_from_slice(&godot_matrix(p.position, p.rotation, p.scale));
        }
        let mut out: Vec<Group> = groups
            .into_iter()
            .map(|((mesh, mirrored, overrides, cell), transforms)| {
                let distance = if selection.cell > 0.0 {
                    let cx = (cell.0 as f64 + 0.5) * selection.cell;
                    let cy = (cell.1 as f64 + 0.5) * selection.cell;
                    (cx - selection.center[0]).hypot(cy - selection.center[1])
                } else {
                    0.0
                };
                Group {
                    mesh: self.meshes[mesh].id.clone(),
                    mirrored,
                    overrides,
                    cell,
                    transforms,
                    distance,
                }
            })
            .collect();
        out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        out
    }

    /// The box of all placement positions (project frame), if there are any.
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let mut it = self.placements.iter().map(|p| p.position);
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
            )
        }))
    }
}

/// Inverts the green channel of RGBA8 pixels in place: Unreal normal maps point
/// the green axis down, Godot's up.
pub fn flip_green(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[1] = 255 - pixel[1];
    }
}
