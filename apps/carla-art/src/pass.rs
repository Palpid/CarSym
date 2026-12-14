//! The single streaming pass over the tarball. For every package it reads the
//! header, decides what it is and keeps only what the later steps need:
//!
//! * static meshes: the packages of their materials and, for the meshes the map
//!   places (its levels come before the meshes in the tarball; see
//!   [`Options::all_meshes`]), the geometry of level of detail 0 in the compact
//!   blob of `meshpack.rs`, spilled to the cache like a texture;
//! * levels of the chosen map: the static meshes they place;
//! * materials and material instances: a [`MaterialRecord`];
//! * textures: the source PNG, spilled to a cache directory (the closure of the
//!   map is only known when the whole stream has been seen).
//!
//! Vehicles and anything the deny-list names are never read.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use carla_inventory::{TarEntry, TarEntryKind, TarError, TarReader, sha256_hex};
use sha2::{Digest, Sha256};

use crate::blueprint::{Blueprint, is_blueprint, read_blueprint};
use crate::deny::deny_reason;
use crate::level::{Level, LevelError, MeshRef, read_level};
use crate::material::{MaterialClass, MaterialRecord, read_material};
use crate::mesh::{MeshError, first_source_model, material_slots};
use crate::meshpack::{self, PackError};
use crate::texture::{TextureError, source_png};
use crate::uasset::{Package, PackageError, Summary};

#[derive(Debug, thiserror::Error)]
pub enum PassError {
    #[error("bad tar archive: {0}")]
    Tar(#[from] TarError),
    #[error("cannot use the cache directory: {0}")]
    Cache(#[from] std::io::Error),
    #[error("the texture cache would exceed {0} bytes")]
    CacheFull(u64),
    #[error("the mesh cache would exceed {0} bytes")]
    MeshCacheFull(u64),
    #[error("cannot read a level: {0}")]
    Level(#[from] LevelError),
    #[error(
        "{0} meshes placed by a level of the map were seen before that level and not read; \
         run again with --all-meshes"
    )]
    LevelAfterMesh(usize),
}

#[derive(Debug, Clone)]
pub struct Limits {
    /// Largest header (names, imports, exports) read from a package.
    pub max_header: usize,
    /// Largest material package read whole.
    pub max_material: usize,
    /// Largest texture package read whole.
    pub max_texture_file: usize,
    /// Largest source PNG kept.
    pub max_png: usize,
    /// Total bytes of source PNGs spilled to the cache.
    pub max_cache: u64,
    /// Largest mesh package read whole.
    pub max_mesh_file: usize,
    /// Total bytes of mesh blobs spilled to the cache.
    pub max_mesh_cache: u64,
    /// Largest level read whole.
    pub max_level: usize,
    /// Largest Blueprint package read whole.
    pub max_blueprint: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_header: 16 << 20,
            max_material: 64 << 20,
            max_texture_file: 512 << 20,
            max_png: 256 << 20,
            max_cache: 24 << 30,
            max_mesh_file: 256 << 20,
            max_mesh_cache: 8 << 30,
            max_level: 256 << 20,
            max_blueprint: 64 << 20,
        }
    }
}

/// Which levels of the map place meshes. CARLA ships Town05 twice: as the
/// streaming levels of `Town05_Opt` (buildings, props, walls, layout, ... in
/// separate sublevels) and as one unified `Town05` level that holds nearly the
/// same actors; placing both would put every mesh there twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LevelSet {
    /// The `<map>_Opt` sublevels and their persistent level.
    #[default]
    Streaming,
    /// The unified `<map>` level only.
    Full,
    /// Every level of the map (placements are duplicated).
    All,
}

impl LevelSet {
    fn places(self, tar_path: &str, map_lower: &str) -> bool {
        let streaming = tar_path
            .to_ascii_lowercase()
            .contains(&format!("{map_lower}_opt"));
        match self {
            LevelSet::Streaming => streaming,
            LevelSet::Full => !streaming,
            LevelSet::All => true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    /// Case-insensitive word that marks the map's own assets and levels.
    pub map: String,
    /// Directory for the spilled source PNGs; created if missing.
    pub cache_dir: PathBuf,
    pub limits: Limits,
    /// Read the geometry of every non-denied static mesh, not only of the ones
    /// the map places. The default (`false`) reads a mesh only when its path
    /// names the map or a level of the map already listed it, which holds when
    /// the levels come first in the tarball (they do in the pinned one); a mesh
    /// that a later level places is then a typed error, never a silent loss.
    pub all_meshes: bool,
    /// Which levels contribute placements.
    pub level_set: LevelSet,
}

#[derive(Debug, Clone)]
pub struct TextureRecord {
    pub tar_path: String,
    pub width: u32,
    pub height: u32,
    pub png_sha256: String,
    pub png_size: u64,
    pub cache_file: PathBuf,
}

/// A mesh whose geometry was read and packed; the blob is in `cache_file`.
#[derive(Debug, Clone)]
pub struct MeshRecord {
    pub tar_path: String,
    pub cache_file: PathBuf,
    pub vertices: usize,
    pub triangles: usize,
    pub bytes: u64,
    pub sha256: String,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    /// The material package of each slot (polygon group) when it could be
    /// resolved.
    pub slots: Vec<Option<String>>,
    /// The package holds more than one level of detail; only level 0 is read.
    pub multi_lod: bool,
    /// The source has polygons with more than three sides (already
    /// triangulated by the editor).
    pub has_ngons: bool,
}

/// Counts of everything the pass saw; the report prints them.
#[derive(Debug, Clone, Default)]
pub struct Counts {
    pub entries: u64,
    pub packages: u64,
    pub unparsed: u64,
    pub meshes: u64,
    pub levels_of_map: u64,
    pub materials: u64,
    pub instances: u64,
    pub textures: u64,
    pub textures_without_png: BTreeMap<&'static str, u64>,
    pub too_large: u64,
    pub denied: BTreeMap<&'static str, u64>,
    pub cache_bytes: u64,
    /// Static meshes whose geometry was read and packed.
    pub meshes_packed: u64,
    /// Static meshes not read because no level of the map placed them.
    pub meshes_deferred: u64,
    /// Static meshes that could not be packed, by reason (typed, never silent).
    pub mesh_skips: BTreeMap<&'static str, u64>,
    pub mesh_cache_bytes: u64,
    /// Blueprint packages read (every non-denied one).
    pub blueprints: u64,
    /// Levels of the map that were read whole; the ones above the limit are
    /// counted in `levels_unread`.
    pub levels_read: u64,
    pub levels_unread: u64,
    /// Levels of the map left out of the placements by [`LevelSet`].
    pub levels_not_placed: u64,
    /// Meshes read by the second stream (see [`PassData::late_meshes`]).
    pub meshes_read_late: u64,
    pub blueprints_unread: u64,
}

/// Everything collected by the pass.
#[derive(Debug, Default)]
pub struct PassData {
    pub tarball_sha256: String,
    pub tarball_size: u64,
    /// The root `LICENSE` of the tarball, when present and small.
    pub licence_text: Option<String>,
    pub counts: Counts,
    /// Package paths of the packages read or skipped as denied.
    pub denied_packages: BTreeSet<String>,
    /// Packages whose path names the map.
    pub map_packages: BTreeSet<String>,
    /// Static meshes placed by the map's levels.
    pub level_meshes: BTreeSet<String>,
    /// Mesh package to the packages of its materials.
    pub meshes: BTreeMap<String, Vec<String>>,
    pub materials: BTreeMap<String, MaterialRecord>,
    pub textures: BTreeMap<String, TextureRecord>,
    /// Packed geometry of the static meshes that were read.
    pub mesh_blobs: BTreeMap<String, MeshRecord>,
    /// Why a read mesh could not be packed: a reason code and the error text.
    pub mesh_skipped: BTreeMap<String, (&'static str, String)>,
    /// Static meshes not read (not placed by any level seen so far).
    pub mesh_deferred: BTreeSet<String>,
    /// The levels of the map as read, by package.
    pub levels: BTreeMap<String, Level>,
    /// Component templates of every non-denied Blueprint package, by package.
    pub blueprints: BTreeMap<String, Blueprint>,
    /// Blueprint classes placed by a level (and their parents).
    pub wanted_blueprints: BTreeSet<String>,
    /// Meshes a level or a Blueprint places that were seen before the level
    /// or Blueprint that needs them, so their geometry was not read; [`read_late`]
    /// reads them with a second stream of the tarball.
    pub late_meshes: BTreeSet<String>,
}

/// `Static/Foo/Bar.uasset` is the package `/Game/Carla/Static/Foo/Bar`.
pub fn package_path(tar_path: &str) -> String {
    let stem = tar_path.rsplit_once('.').map_or(tar_path, |(stem, _)| stem);
    format!("/Game/Carla/{stem}")
}

pub(crate) fn read_exact_data<R: Read>(
    reader: &mut TarReader<R>,
    count: usize,
) -> Result<Vec<u8>, TarError> {
    let mut out = Vec::with_capacity(count.min(1 << 24));
    let mut buffer = [0u8; 1 << 16];
    while out.len() < count {
        let want = buffer.len().min(count - out.len());
        let n = reader.read_data(&mut buffer[..want])?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buffer[..n]);
    }
    Ok(out)
}

/// The typed reason a mesh could not be read.
fn mesh_reason(error: MeshError) -> (&'static str, String) {
    let reason = match &error {
        MeshError::NoSource => "no_source",
        MeshError::Unsupported(_) => "unsupported_layout",
        MeshError::Limit(_) => "limit",
        MeshError::NotAMesh => "not_a_mesh",
        MeshError::Truncated => "truncated_source",
        MeshError::Inconsistent(_) => "inconsistent_source",
        MeshError::Text => "bad_text",
        MeshError::Bulk(_) | MeshError::Inflate(_) => "bad_bulk_data",
        MeshError::Package(_) => "bad_package",
    };
    (reason, error.to_string())
}

fn pack_reason(error: PackError) -> (&'static str, String) {
    let reason = match &error {
        PackError::Limit(_) => "limit",
        PackError::Encode(_) | PackError::Damaged(_) => "unencodable",
    };
    (reason, error.to_string())
}

fn bump(map: &mut BTreeMap<&'static str, u64>, key: &'static str) {
    *map.entry(key).or_default() += 1;
}

/// What the main export of a package says it is.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    StaticMesh,
    Texture,
    Material,
    Instance,
    Blueprint,
    Other,
}

fn kind_of(package: &Package) -> Kind {
    for export in &package.exports {
        match package.export_class(export) {
            Some("StaticMesh") => return Kind::StaticMesh,
            Some("Texture2D") => return Kind::Texture,
            Some("Material") => return Kind::Material,
            Some("MaterialInstanceConstant") => return Kind::Instance,
            _ => {}
        }
    }
    if is_blueprint(package) {
        return Kind::Blueprint;
    }
    Kind::Other
}

/// Packages of the imports of the given classes.
fn imported_packages(package: &Package, classes: &[&str]) -> BTreeSet<String> {
    package
        .imports
        .iter()
        .enumerate()
        .filter(|(_, import)| classes.contains(&import.class_name.as_str()))
        .filter_map(|(slot, _)| package.import_package(-(slot as i32) - 1))
        .filter(|path| path.starts_with("/Game/"))
        .map(str::to_string)
        .collect()
}

struct Pass<'a> {
    options: &'a Options,
    data: PassData,
    map_lower: String,
}

impl Pass<'_> {
    fn entry<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        entry: &TarEntry,
    ) -> Result<(), PassError> {
        self.data.counts.entries += 1;
        if entry.kind != TarEntryKind::File {
            return Ok(());
        }
        let path = entry.path.as_str();
        if path == "LICENSE" && entry.size <= 4096 {
            let bytes = read_exact_data(reader, entry.size as usize)?;
            if bytes.is_ascii() {
                self.data.licence_text = String::from_utf8(bytes).ok();
            }
            return Ok(());
        }
        let is_level = path.ends_with(".umap");
        if !(path.ends_with(".uasset") || is_level) {
            return Ok(());
        }
        let package_name = package_path(path);
        if let Some(reason) = deny_reason(path) {
            bump(&mut self.data.counts.denied, reason);
            self.data.denied_packages.insert(package_name);
            return Ok(());
        }
        let size = usize::try_from(entry.size).unwrap_or(usize::MAX);
        let in_map = path.to_ascii_lowercase().contains(&self.map_lower);
        if is_level && !in_map {
            return Ok(());
        }
        self.data.counts.packages += 1;
        let max_header = self.options.limits.max_header;
        let mut bytes = read_exact_data(reader, size.min(1 << 16))?;
        let Ok(summary) = Summary::parse(&bytes) else {
            self.data.counts.unparsed += 1;
            return Ok(());
        };
        let header = summary.total_header_size;
        if header > max_header || header > size {
            self.data.counts.unparsed += 1;
            return Ok(());
        }
        if header > bytes.len() {
            bytes.extend(read_exact_data(reader, header - bytes.len())?);
        }
        let package = match Package::parse(&bytes[..header.max(1).min(bytes.len())]) {
            Ok(package) => package,
            Err(_) => {
                self.data.counts.unparsed += 1;
                return Ok(());
            }
        };
        if in_map {
            self.data.map_packages.insert(package_name.clone());
        }
        if is_level {
            self.data.counts.levels_of_map += 1;
            self.data
                .level_meshes
                .extend(imported_packages(&package, &["StaticMesh"]));
            return self.level(reader, &package, bytes, package_name, size, path);
        }
        match kind_of(&package) {
            Kind::StaticMesh => {
                self.data.counts.meshes += 1;
                let materials =
                    imported_packages(&package, &["Material", "MaterialInstanceConstant"]);
                self.data
                    .meshes
                    .insert(package_name.clone(), materials.into_iter().collect());
                let wanted = self.options.all_meshes
                    || in_map
                    || self.data.level_meshes.contains(&package_name);
                if wanted {
                    self.mesh(reader, entry, &package, bytes, package_name, size)?;
                } else {
                    self.data.counts.meshes_deferred += 1;
                    self.data.mesh_deferred.insert(package_name);
                }
            }
            Kind::Material | Kind::Instance => {
                let (class, limit) = if kind_of(&package) == Kind::Material {
                    (MaterialClass::Material, self.options.limits.max_material)
                } else {
                    (MaterialClass::Instance, self.options.limits.max_material)
                };
                if size > limit {
                    self.data.counts.too_large += 1;
                    return Ok(());
                }
                bytes.extend(read_exact_data(reader, size - bytes.len())?);
                match read_material(&package, &bytes, class) {
                    Ok(record) => {
                        if record.is_instance {
                            self.data.counts.instances += 1;
                        } else {
                            self.data.counts.materials += 1;
                        }
                        self.data.materials.insert(package_name, record);
                    }
                    Err(_) => self.data.counts.unparsed += 1,
                }
            }
            Kind::Blueprint => self.blueprint(reader, &package, bytes, package_name, size)?,
            Kind::Texture => self.texture(reader, entry, package, bytes, package_name, size)?,
            Kind::Other => {}
        }
        Ok(())
    }

    /// Reads a level of the map whole: its actors, components and instances.
    fn level<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        package: &Package,
        mut bytes: Vec<u8>,
        package_name: String,
        size: usize,
        tar_path: &str,
    ) -> Result<(), PassError> {
        if !self.options.level_set.places(tar_path, &self.map_lower) {
            self.data.counts.levels_not_placed += 1;
            return Ok(());
        }
        if size > self.options.limits.max_level {
            self.data.counts.levels_unread += 1;
            return Ok(());
        }
        bytes.extend(read_exact_data(reader, size - bytes.len())?);
        let level = read_level(package, &bytes)?;
        self.data.counts.levels_read += 1;
        let classes: Vec<String> = level
            .actors
            .values()
            .filter_map(|a| a.blueprint.clone())
            .collect();
        self.data.levels.insert(package_name, level);
        for class in classes {
            self.want_blueprint(class);
        }
        Ok(())
    }

    /// Reads the component templates of a Blueprint package.
    fn blueprint<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        package: &Package,
        mut bytes: Vec<u8>,
        package_name: String,
        size: usize,
    ) -> Result<(), PassError> {
        if size > self.options.limits.max_blueprint {
            self.data.counts.blueprints_unread += 1;
            return Ok(());
        }
        bytes.extend(read_exact_data(reader, size - bytes.len())?);
        match read_blueprint(package, &bytes) {
            Ok(blueprint) => {
                self.data.counts.blueprints += 1;
                self.data.blueprints.insert(package_name.clone(), blueprint);
                if self.data.wanted_blueprints.contains(&package_name) {
                    self.expand_blueprint(&package_name);
                }
            }
            Err(_) => self.data.counts.unparsed += 1,
        }
        Ok(())
    }

    /// A level places an actor of this Blueprint class: its template meshes and
    /// its parent classes are needed too.
    fn want_blueprint(&mut self, package: String) {
        if self.data.wanted_blueprints.insert(package.clone()) {
            self.expand_blueprint(&package);
        }
    }

    fn expand_blueprint(&mut self, package: &str) {
        let Some(blueprint) = self.data.blueprints.get(package) else {
            return;
        };
        let meshes: Vec<String> = blueprint
            .templates
            .values()
            .filter_map(|t| match &t.props.mesh {
                MeshRef::Game(m) => Some(m.clone()),
                _ => None,
            })
            .collect();
        let parent = blueprint.parent.clone();
        self.data.level_meshes.extend(meshes);
        if let Some(parent) = parent {
            self.want_blueprint(parent);
        }
    }

    /// Reads a mesh of [`PassData::late_meshes`] on the second stream.
    fn late_mesh<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        entry: &TarEntry,
        package_name: String,
    ) -> Result<(), PassError> {
        let size = usize::try_from(entry.size).unwrap_or(usize::MAX);
        let mut bytes = read_exact_data(reader, size.min(1 << 16))?;
        let header = Summary::parse(&bytes).ok().map(|s| s.total_header_size);
        let parsed = match header {
            Some(header) if header <= self.options.limits.max_header && header <= size => {
                if header > bytes.len() {
                    bytes.extend(read_exact_data(reader, header - bytes.len())?);
                }
                Package::parse(&bytes[..header.max(1).min(bytes.len())]).ok()
            }
            _ => None,
        };
        let Some(package) = parsed else {
            self.data.counts.unparsed += 1;
            return Ok(());
        };
        self.data.late_meshes.remove(&package_name);
        self.data.mesh_deferred.remove(&package_name);
        self.data.counts.meshes_deferred = self.data.counts.meshes_deferred.saturating_sub(1);
        self.data.counts.meshes_read_late += 1;
        self.mesh(reader, entry, &package, bytes, package_name, size)
    }

    fn skip_mesh(&mut self, package_name: String, reason: &'static str, detail: String) {
        bump(&mut self.data.counts.mesh_skips, reason);
        self.data
            .mesh_skipped
            .insert(package_name, (reason, detail));
    }

    /// Reads level of detail 0 of a static mesh, packs it and spills the blob.
    fn mesh<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        entry: &TarEntry,
        package: &Package,
        mut bytes: Vec<u8>,
        package_name: String,
        size: usize,
    ) -> Result<(), PassError> {
        if size > self.options.limits.max_mesh_file {
            self.skip_mesh(package_name, "too_large", format!("{size} bytes"));
            return Ok(());
        }
        bytes.extend(read_exact_data(reader, size - bytes.len())?);
        let packed = (|| -> Result<_, (&'static str, String)> {
            let (lod, multi_lod) = first_source_model(package, &bytes).map_err(mesh_reason)?;
            let slots = material_slots(package, &bytes).map_err(mesh_reason)?;
            let has_ngons = lod.max_polygon_sides > 3 || lod.polygon_count != lod.triangles.len();
            // A slot is the material of the group of the same imported name.
            let resolved: Vec<Option<String>> = lod
                .group_names
                .iter()
                .map(|name| {
                    slots
                        .iter()
                        .find(|s| s.imported_slot_name == *name)
                        .and_then(|s| s.material.as_deref())
                        .and_then(|m| m.rsplit_once('.').map(|(package, _)| package))
                        .filter(|p| p.starts_with("/Game/"))
                        .map(str::to_string)
                })
                .collect();
            let encoded = meshpack::encode(&lod).map_err(pack_reason)?;
            Ok((encoded, resolved, multi_lod, has_ngons))
        })();
        let (encoded, slots, multi_lod, has_ngons) = match packed {
            Ok(done) => done,
            Err((reason, detail)) => {
                self.skip_mesh(package_name, reason, detail);
                return Ok(());
            }
        };
        let blob = encoded.bytes.len() as u64;
        if self.data.counts.mesh_cache_bytes + blob > self.options.limits.max_mesh_cache {
            return Err(PassError::MeshCacheFull(self.options.limits.max_mesh_cache));
        }
        let cache_file = self
            .options
            .cache_dir
            .join(format!("{:06}.msh", self.data.mesh_blobs.len()));
        fs::write(&cache_file, &encoded.bytes)?;
        self.data.counts.mesh_cache_bytes += blob;
        self.data.counts.meshes_packed += 1;
        self.data.mesh_blobs.insert(
            package_name,
            MeshRecord {
                tar_path: entry.path.clone(),
                cache_file,
                vertices: encoded.vertices,
                triangles: encoded.triangles,
                bytes: blob,
                sha256: sha256_hex(Sha256::digest(&encoded.bytes)),
                bbox_min: encoded.bbox_min,
                bbox_max: encoded.bbox_max,
                slots,
                multi_lod,
                has_ngons,
            },
        );
        Ok(())
    }

    fn texture<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        entry: &TarEntry,
        package: Package,
        mut bytes: Vec<u8>,
        package_name: String,
        size: usize,
    ) -> Result<(), PassError> {
        self.data.counts.textures += 1;
        if size > self.options.limits.max_texture_file {
            self.data.counts.too_large += 1;
            return Ok(());
        }
        bytes.extend(read_exact_data(reader, size - bytes.len())?);
        let image = match source_png(&package, &bytes, self.options.limits.max_png) {
            Ok(image) => image,
            Err(error) => {
                let key = match error {
                    TextureError::SourceNotPng => "source_not_png",
                    TextureError::NoPng => "no_png_found",
                    TextureError::TooLarge(_) => "too_large",
                    TextureError::Inflate(_) | TextureError::Bulk(_) => "bad_bulk_data",
                    TextureError::Package(PackageError::Limit(_)) => "limit",
                    TextureError::Package(_) | TextureError::NotATexture => "bad_package",
                };
                bump(&mut self.data.counts.textures_without_png, key);
                return Ok(());
            }
        };
        let size = image.png.len() as u64;
        if self.data.counts.cache_bytes + size > self.options.limits.max_cache {
            return Err(PassError::CacheFull(self.options.limits.max_cache));
        }
        let index = self.data.textures.len();
        let cache_file = self.options.cache_dir.join(format!("{index:06}.png"));
        fs::write(&cache_file, &image.png)?;
        self.data.counts.cache_bytes += size;
        self.data.textures.insert(
            package_name,
            TextureRecord {
                tar_path: entry.path.clone(),
                width: image.info.width,
                height: image.info.height,
                png_sha256: sha256_hex(Sha256::digest(&image.png)),
                png_size: size,
                cache_file,
            },
        );
        Ok(())
    }
}

/// Runs the pass over a tar stream. The cache directory is created and any
/// `*.png` files of an earlier run in it are removed first. A mesh that a level
/// or Blueprint places but that was seen before it is a typed error
/// ([`PassError::LevelAfterMesh`]); [`run_lenient`] and [`read_late`] read such
/// meshes with a second stream instead.
pub fn run<R: Read>(reader: &mut TarReader<R>, options: &Options) -> Result<PassData, PassError> {
    let data = run_lenient(reader, options)?;
    if data.late_meshes.is_empty() {
        Ok(data)
    } else {
        Err(PassError::LevelAfterMesh(data.late_meshes.len()))
    }
}

/// Like [`run`], but the meshes that were needed too late are listed in
/// [`PassData::late_meshes`] instead of being an error.
pub fn run_lenient<R: Read>(
    reader: &mut TarReader<R>,
    options: &Options,
) -> Result<PassData, PassError> {
    fs::create_dir_all(&options.cache_dir)?;
    clear_cache(&options.cache_dir)?;
    let mut pass = Pass {
        options,
        data: PassData::default(),
        map_lower: options.map.to_ascii_lowercase(),
    };
    while let Some(entry) = reader.next_entry()? {
        pass.entry(reader, &entry)?;
    }
    // A level or Blueprint that came after the meshes it places: those meshes
    // were not read.
    pass.data.late_meshes = pass
        .data
        .mesh_deferred
        .intersection(&pass.data.level_meshes)
        .cloned()
        .collect();
    Ok(pass.data)
}

/// Reads the geometry of the meshes in `data.late_meshes` from a second stream
/// of the same tarball and adds it to `data`; everything else is skipped. Ends
/// with [`PassError::LevelAfterMesh`] if some of them were not found.
pub fn read_late<R: Read>(
    reader: &mut TarReader<R>,
    options: &Options,
    data: &mut PassData,
) -> Result<(), PassError> {
    let mut pass = Pass {
        options,
        data: std::mem::take(data),
        map_lower: options.map.to_ascii_lowercase(),
    };
    let result = (|| -> Result<(), PassError> {
        while let Some(entry) = reader.next_entry()? {
            if entry.kind != TarEntryKind::File || !entry.path.ends_with(".uasset") {
                continue;
            }
            let package_name = package_path(&entry.path);
            if !pass.data.late_meshes.contains(&package_name) {
                continue;
            }
            pass.late_mesh(reader, &entry, package_name)?;
        }
        Ok(())
    })();
    *data = pass.data;
    result?;
    if data.late_meshes.is_empty() {
        Ok(())
    } else {
        Err(PassError::LevelAfterMesh(data.late_meshes.len()))
    }
}

/// Removes the spilled PNGs and mesh blobs (and nothing else) from `dir`.
pub fn clear_cache(dir: &Path) -> std::io::Result<()> {
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        if path.extension().is_some_and(|e| e == "png" || e == "msh") && path.is_file() {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
