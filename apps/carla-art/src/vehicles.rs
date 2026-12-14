//! Complete vehicle art (H3-10), LOCAL USE ONLY.
//!
//! The owner decided, under their own responsibility and for personal local
//! use, to extract the CARLA vehicles complete: no emblem or brand removal.
//! That is a deliberate exception to the deny-list of the map package, and the
//! consequence is containment, enforced here and in `ci/check-assets-manifest.py`:
//!
//! - the package kind is `vehicles` (`MANIFEST.json`, schema version 4), its
//!   file name must be `vehicles*.carsymart` and it is written only below a
//!   `data/raw/` directory (git-ignored);
//! - `carla-art extract-vehicles` needs the explicit flag `--i-accept-local-only`;
//! - the manifest says `redistribution: restricted`, `ships_in_distribution: false`,
//!   `third_party_content: yes_trademarks`, and `LICENSES` says the manufacturers'
//!   trademarks are not covered by the permission of the CARLA project;
//! - the CI check fails if such a file could enter an export, the Godot project,
//!   an export preset or the packaging script.
//!
//! The geometry is the editor's skeletal mesh of each vehicle (see
//! [`crate::skeletal`]), baked at the reference pose: one body mesh (glass,
//! lights, interior and the rest as material slots of that mesh) and one mesh
//! per wheel, with the wheel's pivot in the body frame so a presentation layer
//! can spin and steer it. The frame is the project's vehicle frame: metres, X
//! forward, Y left, Z up (right-handed), origin at the centre of the bounding
//! box of the whole vehicle (the point the catalogue sizes are measured around).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use carla_inventory::{TarEntry, TarEntryKind, TarError, TarReader, sha256_hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::build::{Effective, flatten};
use crate::container::{self, Source};
use crate::deny::denied_word;
use crate::material::{MaterialClass, MaterialRecord, read_material};
use crate::mesh::{MeshLod, to_frame, to_metres};
use crate::meshpack::{self, Encoded, PackedMesh};
use crate::pass::{Limits, TextureRecord, package_path, read_exact_data};
use crate::skeletal::{SkelError, SkeletalLod, read_skeletal};
use crate::texture::{TextureError, source_png};
use crate::uasset::{Package, PackageError, PropertyReader, Summary, Value};
use crate::vehicle_table::blueprint_of;

/// `schema_version` of a vehicle package (map packages are version 3).
pub const VEHICLE_SCHEMA_VERSION: u32 = 4;
/// The `kind` of a vehicle package manifest.
pub const KIND: &str = "vehicles";
/// A deviation of the measured size from the catalogue above this is flagged.
pub const FLAG_DEVIATION_PCT: f64 = 15.0;
/// ... and above this the vehicle is rejected (wrong Blueprint or wrong frame).
pub const REJECT_DEVIATION_PCT: f64 = 50.0;
/// How many axes (length, width, height) can reject a vehicle: all for four wheels, only the
/// length for two.
pub const fn gated_axes(wheel_count: usize) -> usize {
    if wheel_count == 2 { 1 } else { 3 }
}

const SCOPES: [&str; 7] = [
    "Blueprints/Vehicles/",
    "Static/Car/",
    "Static/Truck/",
    "Static/Bus/",
    "Static/Bicycle/",
    "Static/Motorcycle/",
    "Static/GenericMaterials/",
];
/// Folders of the shared materials whose textures the vehicles use.
const SHARED_TEXTURE_FOLDERS: [&str; 5] = [
    "Static/GenericMaterials/Vehicles/",
    "Static/GenericMaterials/Licenseplates/",
    "Static/GenericMaterials/Metal/",
    "Static/GenericMaterials/Glass/",
    "Static/GenericMaterials/Emission/",
];

#[derive(Debug, thiserror::Error)]
pub enum VehicleError {
    #[error("bad tar archive: {0}")]
    Tar(#[from] TarError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the texture cache would exceed {0} bytes")]
    CacheFull(u64),
    #[error("cannot encode JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cannot write the package: {0}")]
    Write(#[from] container::WriteError),
    #[error("refused: {0}")]
    Containment(String),
    #[error("a generated name or text contains the denied word `{word}` ({what})")]
    Denied { word: &'static str, what: String },
    #[error("the vehicle catalogue cannot be read: {0}")]
    Catalogue(String),
}

/// One row of `assets/vehicles/carla-vehicles.json` (only what is compared).
#[derive(Debug, Clone, Deserialize)]
pub struct CatalogueRow {
    pub id: String,
    pub wheels: usize,
    pub length_m: f64,
    pub width_m: f64,
    pub height_m: f64,
    pub wheelbase_m: f64,
}

#[derive(Debug, Deserialize)]
struct CatalogueFile {
    vehicles: Vec<CatalogueRow>,
}

pub fn read_catalogue(path: &Path) -> Result<Vec<CatalogueRow>, VehicleError> {
    let bytes = fs::read(path).map_err(|e| VehicleError::Catalogue(e.to_string()))?;
    let file: CatalogueFile =
        serde_json::from_slice(&bytes).map_err(|e| VehicleError::Catalogue(e.to_string()))?;
    Ok(file.vehicles)
}

// ---------------------------------------------------------------------------
// The containment gates.

/// The hard gate on where a vehicle package (or its mapping or cache) may be
/// written: below a `data/raw/` directory, which is git-ignored.
pub fn check_local_path(path: &Path) -> Result<(), VehicleError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let parts: Vec<String> = absolute
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.iter().any(|p| p == "..") {
        return Err(VehicleError::Containment(format!(
            "`{}` contains `..`",
            path.display()
        )));
    }
    let under_raw = parts.windows(2).any(|w| w[0] == "data" && w[1] == "raw");
    if !under_raw {
        return Err(VehicleError::Containment(format!(
            "`{}` is not below a `data/raw/` directory; vehicle art is local-only and \
             must stay in git-ignored storage",
            path.display()
        )));
    }
    Ok(())
}

/// The package file name must match `vehicles*.carsymart`, the pattern the CI
/// check looks for in every place a file could be distributed from.
pub fn check_package_name(path: &Path) -> Result<(), VehicleError> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.starts_with("vehicles") && name.ends_with(".carsymart") {
        Ok(())
    } else {
        Err(VehicleError::Containment(format!(
            "the package file name must match `vehicles*.carsymart`, not `{name}`"
        )))
    }
}

const LICENCE_TEXT: &str = "LOCAL USE ONLY. NOT FOR REDISTRIBUTION.\n\
This package holds complete vehicle models (meshes, materials and textures) extracted from the CARLA content tarball, for the personal local use of its owner.\n\
The CARLA content is declared Creative Commons Attribution 4.0 International. Attribution: CARLA Simulator, CVC/UAB, https://carla.org\n\
The vehicles carry the trademarks, emblems and designs of vehicle manufacturers. Those third-party rights are NOT covered by the permission of the CARLA project and are NOT licensed here.\n\
The package must never be committed, bundled, exported, published or shared.\n";

// ---------------------------------------------------------------------------
// The pass over the tarball.

#[derive(Debug, Clone, Default)]
pub struct VehicleCounts {
    pub entries: u64,
    pub packages_in_scope: u64,
    pub unparsed: u64,
    pub blueprints_read: u64,
    pub skeletal_meshes: u64,
    pub skeletal_skips: BTreeMap<&'static str, u64>,
    pub materials: u64,
    pub instances: u64,
    pub textures: u64,
    pub textures_without_png: BTreeMap<&'static str, u64>,
    pub textures_out_of_scope: u64,
    pub too_large: u64,
    pub cache_bytes: u64,
}

/// What a vehicle Blueprint says.
#[derive(Debug, Clone, Default)]
pub struct BlueprintInfo {
    pub tar_path: String,
    /// Package of the mesh of the `SkeletalMeshComponent`.
    pub skeletal: Option<String>,
    /// Bone name and whether steering is disabled, per `WheelSetups` entry.
    pub wheel_setups: Vec<(String, bool)>,
}

#[derive(Debug)]
pub struct SkeletalEntry {
    pub tar_path: String,
    pub lod: Result<SkeletalLod, (&'static str, String)>,
}

#[derive(Debug, Default)]
pub struct VehiclePass {
    pub tarball_sha256: String,
    pub tarball_size: u64,
    pub counts: VehicleCounts,
    /// Vehicle Blueprints of the table, by tarball path without extension.
    pub blueprints: BTreeMap<String, BlueprintInfo>,
    pub skeletals: BTreeMap<String, SkeletalEntry>,
    pub materials: BTreeMap<String, MaterialRecord>,
    pub textures: BTreeMap<String, TextureRecord>,
}

fn skel_reason(error: &SkelError) -> &'static str {
    match error {
        SkelError::NotASkeletalMesh => "not_a_mesh",
        SkelError::Truncated => "truncated_source",
        SkelError::Limit(_) => "limit",
        SkelError::Unsupported(_) => "unsupported_layout",
        SkelError::Inconsistent(_) => "inconsistent_source",
        SkelError::Package(_) => "bad_package",
    }
}

fn bump(map: &mut BTreeMap<&'static str, u64>, key: &'static str) {
    *map.entry(key).or_default() += 1;
}

/// The `SkeletalMesh` package and the wheel setups of a vehicle Blueprint.
pub fn read_vehicle_blueprint(
    package: &Package,
    data: &[u8],
) -> Result<BlueprintInfo, PackageError> {
    let mut info = BlueprintInfo::default();
    for export in &package.exports {
        let class = package.export_class(export).unwrap_or("");
        let is_mesh = class == "SkeletalMeshComponent" && export.name == "VehicleMesh";
        let is_movement = class.contains("VehicleMovementComponent");
        if !(is_mesh || is_movement) {
            continue;
        }
        let end = export
            .serial_offset
            .checked_add(export.serial_size)
            .filter(|&e| e <= data.len())
            .ok_or(PackageError::Table("export range"))?;
        let (props, _) = PropertyReader::new(package, data).read(export.serial_offset, end)?;
        if is_mesh {
            if let Some(index) = props.object("SkeletalMesh")
                && let Some(owner) = package.import_package(index)
            {
                info.skeletal = Some(owner.to_string());
            }
        } else {
            for item in props.array("WheelSetups") {
                let Value::Struct(setup) = item else { continue };
                if let Some(bone) = setup.name("BoneName") {
                    info.wheel_setups.push((
                        bone.to_string(),
                        setup.boolean("bDisableSteering").unwrap_or(false),
                    ));
                }
            }
        }
    }
    if info.skeletal.is_none() {
        // The mesh of the vehicle itself is set by a template that is not a
        // `VehicleMesh` export of this package (a bicycle's rig): the one skeletal
        // mesh it imports that is not a rider.
        info.skeletal = package
            .imports
            .iter()
            .enumerate()
            .filter(|(_, import)| import.class_name == "SkeletalMesh")
            .filter_map(|(slot, _)| package.import_package(-(slot as i32) - 1))
            .find(|owner| !owner.contains("/Pedestrian/"))
            .map(str::to_string);
    }
    Ok(info)
}

struct Pass<'a> {
    limits: &'a Limits,
    cache_dir: &'a Path,
    wanted_blueprints: BTreeSet<&'static str>,
    data: VehiclePass,
}

impl Pass<'_> {
    fn entry<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        entry: &TarEntry,
    ) -> Result<(), VehicleError> {
        self.data.counts.entries += 1;
        if entry.kind != TarEntryKind::File || !entry.path.ends_with(".uasset") {
            return Ok(());
        }
        let path = entry.path.as_str();
        if !SCOPES.iter().any(|scope| path.starts_with(scope)) {
            return Ok(());
        }
        let stem = path.strip_suffix(".uasset").unwrap_or(path);
        let is_blueprint_path = path.starts_with("Blueprints/Vehicles/");
        if is_blueprint_path && !self.wanted_blueprints.contains(stem) {
            return Ok(());
        }
        self.data.counts.packages_in_scope += 1;
        let size = usize::try_from(entry.size).unwrap_or(usize::MAX);
        let mut bytes = read_exact_data(reader, size.min(1 << 16))?;
        let Ok(summary) = Summary::parse(&bytes) else {
            self.data.counts.unparsed += 1;
            return Ok(());
        };
        let header = summary.total_header_size;
        if header > self.limits.max_header || header > size {
            self.data.counts.unparsed += 1;
            return Ok(());
        }
        if header > bytes.len() {
            bytes.extend(read_exact_data(reader, header - bytes.len())?);
        }
        let Ok(package) = Package::parse(&bytes[..header.max(1).min(bytes.len())]) else {
            self.data.counts.unparsed += 1;
            return Ok(());
        };
        let package_name = package_path(path);
        let class = package
            .exports
            .iter()
            .filter_map(|e| package.export_class(e))
            .find(|c| {
                matches!(
                    *c,
                    "SkeletalMesh" | "Texture2D" | "Material" | "MaterialInstanceConstant"
                )
            })
            .unwrap_or("");
        match class {
            "SkeletalMesh" => {
                if size > self.limits.max_mesh_file {
                    self.data.counts.too_large += 1;
                    return Ok(());
                }
                bytes.extend(read_exact_data(reader, size - bytes.len())?);
                self.data.counts.skeletal_meshes += 1;
                let lod = read_skeletal(&package, &bytes).map_err(|error| {
                    let reason = skel_reason(&error);
                    bump(&mut self.data.counts.skeletal_skips, reason);
                    (reason, error.to_string())
                });
                self.data.skeletals.insert(
                    package_name,
                    SkeletalEntry {
                        tar_path: entry.path.clone(),
                        lod,
                    },
                );
            }
            "Material" | "MaterialInstanceConstant" => {
                let kind = if class == "Material" {
                    MaterialClass::Material
                } else {
                    MaterialClass::Instance
                };
                if size > self.limits.max_material {
                    self.data.counts.too_large += 1;
                    return Ok(());
                }
                bytes.extend(read_exact_data(reader, size - bytes.len())?);
                match read_material(&package, &bytes, kind) {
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
            "Texture2D" => {
                let shared = path.starts_with("Static/GenericMaterials/");
                if shared && !SHARED_TEXTURE_FOLDERS.iter().any(|f| path.starts_with(f)) {
                    self.data.counts.textures_out_of_scope += 1;
                    return Ok(());
                }
                self.texture(reader, entry, &package, bytes, package_name, size)?;
            }
            _ if is_blueprint_path => {
                if size > self.limits.max_blueprint {
                    self.data.counts.too_large += 1;
                    return Ok(());
                }
                bytes.extend(read_exact_data(reader, size - bytes.len())?);
                self.data.counts.blueprints_read += 1;
                match read_vehicle_blueprint(&package, &bytes) {
                    Ok(mut info) => {
                        info.tar_path = entry.path.clone();
                        self.data.blueprints.insert(stem.to_string(), info);
                    }
                    Err(_) => self.data.counts.unparsed += 1,
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn texture<R: Read>(
        &mut self,
        reader: &mut TarReader<R>,
        entry: &TarEntry,
        package: &Package,
        mut bytes: Vec<u8>,
        package_name: String,
        size: usize,
    ) -> Result<(), VehicleError> {
        self.data.counts.textures += 1;
        if size > self.limits.max_texture_file {
            self.data.counts.too_large += 1;
            return Ok(());
        }
        bytes.extend(read_exact_data(reader, size - bytes.len())?);
        let image = match source_png(package, &bytes, self.limits.max_png) {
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
        if self.data.counts.cache_bytes + size > self.limits.max_cache {
            return Err(VehicleError::CacheFull(self.limits.max_cache));
        }
        let index = self.data.textures.len();
        let cache_file = self.cache_dir.join(format!("{index:06}.png"));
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

/// Streams the tarball once and keeps the vehicle packages, the materials they
/// can reach and their textures (spilled to `cache_dir`).
pub fn run_pass<R: Read>(
    reader: &mut TarReader<R>,
    limits: &Limits,
    cache_dir: &Path,
) -> Result<VehiclePass, VehicleError> {
    fs::create_dir_all(cache_dir)?;
    crate::pass::clear_cache(cache_dir)?;
    let wanted = crate::vehicle_table::VEHICLE_BLUEPRINTS
        .iter()
        .map(|(_, path)| *path)
        .collect();
    let mut pass = Pass {
        limits,
        cache_dir,
        wanted_blueprints: wanted,
        data: VehiclePass::default(),
    };
    while let Some(entry) = reader.next_entry()? {
        pass.entry(reader, &entry)?;
    }
    Ok(pass.data)
}

// ---------------------------------------------------------------------------
// Geometry: the body and the wheels of one vehicle.

/// A mesh blob with the material package of each of its slots.
#[derive(Debug, Clone)]
pub struct AssembledMesh {
    pub encoded: Encoded,
    pub slots: Vec<Option<String>>,
}

#[derive(Debug, Clone)]
pub struct AssembledWheel {
    /// `FL`, `FR`, `RL`, `RR` for four wheels, `F` and `R` for two.
    pub role: &'static str,
    pub bone: String,
    pub mesh: AssembledMesh,
    /// The pivot in the body frame, metres.
    pub position_m: [f64; 3],
    pub radius_m: f64,
    pub width_m: f64,
    pub steered: bool,
    /// Distance between the pivot (centre of the wheel's box) and the bone, cm.
    pub bone_offset_cm: f64,
}

#[derive(Debug, Clone)]
pub struct Assembled {
    pub body: AssembledMesh,
    pub wheels: Vec<AssembledWheel>,
    /// Size of the bounding box of the whole vehicle: length (X), width (Y), height (Z), metres.
    pub size_m: [f64; 3],
    pub flipped_winding: bool,
    pub winding_agreement: f64,
    pub mixed_triangles: usize,
    pub wheelbase_m: f64,
    pub track_m: Option<f64>,
}

/// Catalogue id, measured size, catalogue size and the deviation in percent per axis.
pub type Deviation = (String, [f64; 3], [f64; 3], [f64; 3]);

pub type Skip = (&'static str, String);

fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    // v + 2w (q x v) + 2 q x (q x v)
    let (qv, w) = ([q[0], q[1], q[2]], q[3]);
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let t = cross(qv, v);
    let u = cross(qv, t);
    std::array::from_fn(|k| v[k] + 2.0 * (w * t[k] + u[k]))
}

fn multiply(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// Component-space position of every bone (centimetres, editor frame).
fn bone_positions(lod: &SkeletalLod) -> Vec<[f32; 3]> {
    let mut world: Vec<([f32; 3], [f32; 4])> = Vec::with_capacity(lod.bones.len());
    for bone in &lod.bones {
        let entry = match usize::try_from(bone.parent).ok().and_then(|p| world.get(p)) {
            Some((pos, rot)) => {
                let offset = rotate(*rot, bone.translation);
                (
                    std::array::from_fn(|k| pos[k] + offset[k]),
                    multiply(*rot, bone.rotation),
                )
            }
            None => (bone.translation, bone.rotation),
        };
        world.push(entry);
    }
    world.into_iter().map(|(p, _)| p).collect()
}

fn wheel_bone(name: &str) -> bool {
    name.to_ascii_lowercase().contains("wheel")
}

/// Builds one mesh from a set of triangles (`tris` are triangle numbers), moved
/// by `-offset` (centimetres, editor frame).
fn submesh(
    lod: &SkeletalLod,
    tri_material: &[u16],
    tris: &[usize],
    offset: [f32; 3],
    flip: bool,
) -> Result<AssembledMesh, Skip> {
    let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let used: BTreeSet<u16> = tris.iter().map(|&t| tri_material[t]).collect();
    let used: Vec<u16> = used.into_iter().collect();
    let mut triangles = Vec::with_capacity(tris.len());
    let mut groups = Vec::with_capacity(tris.len());
    for &t in tris {
        let mut corner = [0u32; 3];
        for (k, slot) in corner.iter_mut().enumerate() {
            let original = lod.indices[t * 3 + k];
            let next = remap.len() as u32;
            *slot = *remap.entry(original).or_insert_with(|| {
                let v = &lod.vertices[original as usize];
                positions.push(std::array::from_fn(|c| v.position[c] - offset[c]));
                normals.push(v.normal);
                uvs.push(v.uv);
                next
            });
        }
        if flip {
            corner.swap(1, 2);
        }
        triangles.push(corner);
        groups.push(used.binary_search(&tri_material[t]).unwrap_or(0) as u32);
    }
    let count = positions.len() as u32;
    let mesh = MeshLod {
        positions,
        instance_vertex: (0..count).collect(),
        triangles,
        triangle_group: groups,
        polygon_count: tris.len(),
        max_polygon_sides: 3,
        group_names: used
            .iter()
            .map(|&m| lod.materials[usize::from(m)].slot_name.clone())
            .collect(),
        uv_sets: vec![uvs],
        normals: Some(normals),
    };
    let encoded = meshpack::encode(&mesh).map_err(|e| ("unencodable", e.to_string()))?;
    let slots = used
        .iter()
        .map(|&m| lod.materials[usize::from(m)].material.clone())
        .collect();
    Ok(AssembledMesh { encoded, slots })
}

fn extent(points: impl Iterator<Item = [f32; 3]>) -> Option<([f32; 3], [f32; 3])> {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for p in points {
        any = true;
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    any.then_some((lo, hi))
}

fn project_point(p: [f32; 3]) -> [f64; 3] {
    let m = to_metres(p);
    [f64::from(m[0]), f64::from(m[1]), f64::from(m[2])]
}

/// Splits a skeletal mesh into the body and its wheels and checks it against
/// the catalogue row.
pub fn assemble(
    lod: &SkeletalLod,
    row: &CatalogueRow,
    setups: &[(String, bool)],
) -> Result<Assembled, Skip> {
    let triangle_total = lod.indices.len() / 3;
    // The material of every triangle, from the section it belongs to.
    let mut tri_material = vec![0u16; triangle_total];
    for s in &lod.sections {
        let first = s.first_index as usize / 3;
        for slot in tri_material
            .iter_mut()
            .skip(first)
            .take(s.triangles as usize)
        {
            *slot = s.material_index;
        }
    }
    // The bone each triangle follows.
    let mut mixed = 0usize;
    let mut tri_bone = Vec::with_capacity(triangle_total);
    for t in 0..triangle_total {
        let b: [u16; 3] =
            std::array::from_fn(|k| lod.vertices[lod.indices[t * 3 + k] as usize].bone);
        // A triangle belongs to a wheel only when all three corners follow the same bone; the few
        // that bridge two bones (a seam of the wheel with the body) stay with the body.
        let bone = if b[0] == b[1] && b[1] == b[2] {
            b[0]
        } else {
            mixed += 1;
            u16::MAX
        };
        tri_bone.push(bone);
    }
    let positions: Vec<[f32; 3]> = lod
        .indices
        .iter()
        .map(|&i| lod.vertices[i as usize].position)
        .collect();
    let (lo, hi) = extent(positions.iter().copied()).ok_or(("no_body", "no triangles".into()))?;
    let centre: [f32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
    // Winding: in the project frame the geometric normal of a front face agrees
    // with the stored vertex normals.
    let (mut agree, mut checked) = (0usize, 0usize);
    for t in 0..triangle_total {
        let c: [usize; 3] = std::array::from_fn(|k| lod.indices[t * 3 + k] as usize);
        let p: [[f64; 3]; 3] = std::array::from_fn(|k| project_point(lod.vertices[c[k]].position));
        let n: [f64; 3] = std::array::from_fn(|a| {
            (0..3)
                .map(|k| f64::from(to_frame(lod.vertices[c[k]].normal)[a]))
                .sum()
        });
        let (u, v) = (
            [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]],
            [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]],
        );
        let g = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let dot = g[0] * n[0] + g[1] * n[1] + g[2] * n[2];
        if dot.abs() > 1e-12 {
            checked += 1;
            agree += usize::from(dot > 0.0);
        }
    }
    let agreement = if checked == 0 {
        0.0
    } else {
        agree as f64 / checked as f64
    };
    let flip = if agreement >= 0.9 {
        false
    } else if agreement <= 0.1 {
        true
    } else {
        return Err((
            "winding",
            format!(
                "only {:.1} % of the triangles agree with the normals",
                agreement * 100.0
            ),
        ));
    };
    // Wheels: the bones named after a wheel that own triangles.
    let mut wheel_tris: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    let mut body_tris: Vec<usize> = Vec::new();
    for (t, &bone) in tri_bone.iter().enumerate() {
        if lod
            .bones
            .get(usize::from(bone))
            .is_some_and(|b| wheel_bone(&b.name))
        {
            wheel_tris.entry(bone).or_default().push(t);
        } else {
            body_tris.push(t);
        }
    }
    if body_tris.is_empty() {
        return Err(("no_body", "every triangle follows a wheel bone".into()));
    }
    if wheel_tris.len() != row.wheels {
        return Err((
            "wheel_count",
            format!(
                "{} wheel bones with geometry, the catalogue says {}",
                wheel_tris.len(),
                row.wheels
            ),
        ));
    }
    let bones = bone_positions(lod);
    // Pivots and roles from the geometry.
    struct Raw {
        bone: u16,
        tris: Vec<usize>,
        pivot_ue: [f32; 3],
        lo: [f32; 3],
        hi: [f32; 3],
    }
    let mut raws = Vec::new();
    for (bone, tris) in wheel_tris {
        let (wlo, whi) = extent(tris.iter().flat_map(|&t| {
            (0..3).map(move |k| lod.vertices[lod.indices[t * 3 + k] as usize].position)
        }))
        .ok_or(("no_body", "empty wheel".into()))?;
        raws.push(Raw {
            bone,
            tris,
            pivot_ue: std::array::from_fn(|k| (wlo[k] + whi[k]) / 2.0),
            lo: wlo,
            hi: whi,
        });
    }
    // Roles come from the bone positions: the bones of one axle are symmetric, whereas the
    // geometry of a wheel (a hub, a brake disc, a wide tyre) is not always centred on its bone.
    let key = |r: &Raw| bones[usize::from(r.bone)];
    let mean_x = raws.iter().map(|r| f64::from(key(r)[0])).sum::<f64>() / raws.len() as f64;
    let mean_y = raws.iter().map(|r| f64::from(key(r)[1])).sum::<f64>() / raws.len() as f64;
    let mut roles: Vec<&'static str> = Vec::new();
    for r in &raws {
        let front = f64::from(key(r)[0]) > mean_x;
        // The editor's Y points right; the project's Y points left.
        let left = f64::from(key(r)[1]) < mean_y;
        roles.push(match (row.wheels, front, left) {
            (4, true, true) => "FL",
            (4, true, false) => "FR",
            (4, false, true) => "RL",
            (4, false, false) => "RR",
            (_, true, _) => "F",
            _ => "R",
        });
    }
    let distinct: BTreeSet<&str> = roles.iter().copied().collect();
    if distinct.len() != raws.len() {
        return Err((
            "wheel_roles",
            format!("the wheel roles are not distinct: {roles:?}"),
        ));
    }
    let body = submesh(lod, &tri_material, &body_tris, centre, flip)?;
    let mut wheels = Vec::new();
    for (raw, role) in raws.iter().zip(&roles) {
        let mesh = submesh(lod, &tri_material, &raw.tris, raw.pivot_ue, flip)?;
        let bone_name = lod.bones[usize::from(raw.bone)].name.clone();
        let position = project_point(std::array::from_fn(|k| raw.pivot_ue[k] - centre[k]));
        let bone_pos = bones[usize::from(raw.bone)];
        let offset = (0..3)
            .map(|k| f64::from(raw.pivot_ue[k] - bone_pos[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let front = role.starts_with('F');
        let steered = setups
            .iter()
            .find(|(name, _)| *name == bone_name)
            .map_or(front, |(_, disabled)| !disabled);
        wheels.push(AssembledWheel {
            role,
            bone: bone_name,
            mesh,
            position_m: position,
            radius_m: f64::from(raw.hi[2] - raw.lo[2]) * 0.005,
            width_m: f64::from(raw.hi[1] - raw.lo[1]) * 0.01,
            steered,
            bone_offset_cm: offset,
        });
    }
    wheels.sort_by_key(|w| w.role);
    let size_m = [
        f64::from(hi[0] - lo[0]) * 0.01,
        f64::from(hi[1] - lo[1]) * 0.01,
        f64::from(hi[2] - lo[2]) * 0.01,
    ];
    let catalogue = [row.length_m, row.width_m, row.height_m];
    // The width and height of a two-wheeler in the catalogue are estimates that include the
    // rider and the handlebars, so only its length can reject it; the rest is reported.
    let gated = gated_axes(row.wheels);
    let worst = (0..gated)
        .map(|k| ((size_m[k] - catalogue[k]) / catalogue[k] * 100.0).abs())
        .fold(0.0f64, f64::max);
    if worst > REJECT_DEVIATION_PCT {
        return Err((
            "bbox_mismatch",
            format!(
                "size {:.2} x {:.2} x {:.2} m against the catalogue {:.2} x {:.2} x {:.2} m",
                size_m[0], size_m[1], size_m[2], catalogue[0], catalogue[1], catalogue[2]
            ),
        ));
    }
    let front_x: Vec<f64> = wheels
        .iter()
        .filter(|w| w.role.starts_with('F'))
        .map(|w| w.position_m[0])
        .collect();
    let rear_x: Vec<f64> = wheels
        .iter()
        .filter(|w| w.role.starts_with('R'))
        .map(|w| w.position_m[0])
        .collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let wheelbase_m = mean(&front_x) - mean(&rear_x);
    let track_m = (row.wheels == 4).then(|| {
        let left: Vec<f64> = wheels
            .iter()
            .filter(|w| w.role.ends_with('L'))
            .map(|w| w.position_m[1])
            .collect();
        let right: Vec<f64> = wheels
            .iter()
            .filter(|w| w.role.ends_with('R'))
            .map(|w| w.position_m[1])
            .collect();
        mean(&left) - mean(&right)
    });
    Ok(Assembled {
        body,
        wheels,
        size_m,
        flipped_winding: flip,
        winding_agreement: agreement,
        mixed_triangles: mixed,
        wheelbase_m,
        track_m,
    })
}

// ---------------------------------------------------------------------------
// The package.

#[derive(Serialize)]
struct WheelOut {
    wheel: &'static str,
    mesh: String,
    /// Pivot in the body frame, metres.
    position: [f64; 3],
    radius_m: f64,
    width_m: f64,
    steered: bool,
}

#[derive(Serialize)]
struct VehicleOut {
    id: String,
    wheel_count: usize,
    body: String,
    wheels: Vec<WheelOut>,
    /// Measured size of the whole vehicle: length, width, height (m).
    size_m: [f64; 3],
    catalogue_size_m: [f64; 3],
    deviation_pct: [f64; 3],
    flagged: bool,
    wheelbase_m: f64,
    track_m: Option<f64>,
}

#[derive(Serialize)]
struct VehiclesFile {
    schema_version: u32,
    kind: &'static str,
    frame: &'static str,
    vehicles: Vec<VehicleOut>,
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
    slots: Vec<Option<String>>,
}

#[derive(Serialize)]
struct MeshesFile {
    schema_version: u32,
    kind: &'static str,
    meshes: Vec<MeshOut>,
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
    kind: &'static str,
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
    vehicles: usize,
    materials: usize,
    textures: usize,
    texture_bytes: u64,
    meshes: usize,
    vertices: u64,
    triangles: u64,
    mesh_bytes: u64,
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
    kind: &'static str,
    stage: &'static str,
    source: SourceOut<'a>,
    licence: &'static str,
    redistribution: &'static str,
    ships_in_distribution: bool,
    third_party_content: &'static str,
    licence_scope: &'static str,
    counts: Counts,
    files: Vec<FileEntry>,
}

const FRAME: &str = "vehicle body frame: metres, X forward, Y left, Z up (right-handed), \
counter-clockwise front faces. The origin is the centre of the bounding box of the whole vehicle \
(body and wheels at the reference pose). A wheel mesh is centred on its own pivot: it is drawn at \
`position` in the body frame, spins about the Y axis through that point and, when `steered`, turns \
about the vertical axis through it.";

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

fn hash_file(path: &Path) -> Result<String, std::io::Error> {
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

fn check_text(what: &str, text: &str) -> Result<(), VehicleError> {
    match denied_word(text) {
        Some(word) => Err(VehicleError::Denied {
            word,
            what: what.to_string(),
        }),
        None => Ok(()),
    }
}

#[derive(Debug, Clone, Default)]
pub struct VehicleSummary {
    pub vehicles: usize,
    pub meshes: usize,
    pub vertices: u64,
    pub triangles: u64,
    pub mesh_bytes: u64,
    pub materials: usize,
    pub textures: usize,
    pub texture_bytes: u64,
    pub package_bytes: u64,
    pub package_sha256: String,
    pub slots: usize,
    pub slots_unresolved: usize,
    pub textures_missing: usize,
    pub materials_missing: usize,
    /// Catalogue id and the typed reason it was left out.
    pub skipped: Vec<(String, &'static str, String)>,
    /// Rows: id, size, catalogue size, deviation per axis, flagged.
    pub deviations: Vec<Deviation>,
    pub flipped: Vec<String>,
    pub mixed_triangles: usize,
    pub max_wheel_bone_offset_cm: f64,
}

#[derive(Serialize)]
struct MappingVehicle<'a> {
    id: &'a str,
    blueprint: &'a str,
    skeletal_package: &'a str,
    skeletal_tar_path: &'a str,
    wheel_bones: Vec<(&'a str, &'a str)>,
}

#[derive(Serialize)]
struct Mapping<'a> {
    vehicles: Vec<MappingVehicle<'a>>,
    skipped: Vec<(&'a str, &'a str, &'a str)>,
    materials: Vec<(String, &'a str)>,
    textures: Vec<(String, &'a str, &'a str)>,
}

/// Resolves every catalogue row, packs the package and writes the local
/// mapping. Both are written to a temporary file first and renamed.
pub fn write_vehicle_package(
    pass: &VehiclePass,
    catalogue: &[CatalogueRow],
    out: &Path,
    mapping_out: &Path,
) -> Result<VehicleSummary, VehicleError> {
    check_local_path(out)?;
    check_local_path(mapping_out)?;
    check_package_name(out)?;
    let mut summary = VehicleSummary::default();
    struct Done<'a> {
        row: &'a CatalogueRow,
        blueprint: &'static str,
        skeletal: String,
        assembled: Assembled,
    }
    let mut done: Vec<Done> = Vec::new();
    for row in catalogue {
        let Some(stem) = blueprint_of(&row.id) else {
            summary
                .skipped
                .push((row.id.clone(), "not_in_table", String::new()));
            continue;
        };
        let Some(blueprint) = pass.blueprints.get(stem) else {
            summary
                .skipped
                .push((row.id.clone(), "no_blueprint", stem.to_string()));
            continue;
        };
        let Some(skeletal) = blueprint
            .skeletal
            .clone()
            .or_else(|| crate::vehicle_table::skeletal_override(&row.id).map(str::to_string))
        else {
            summary
                .skipped
                .push((row.id.clone(), "no_mesh_reference", stem.to_string()));
            continue;
        };
        let Some(entry) = pass.skeletals.get(&skeletal) else {
            summary
                .skipped
                .push((row.id.clone(), "mesh_not_in_tarball", skeletal));
            continue;
        };
        let lod = match &entry.lod {
            Ok(lod) => lod,
            Err((reason, detail)) => {
                summary
                    .skipped
                    .push((row.id.clone(), reason, detail.clone()));
                continue;
            }
        };
        match assemble(lod, row, &blueprint.wheel_setups) {
            Ok(assembled) => done.push(Done {
                row,
                blueprint: stem,
                skeletal,
                assembled,
            }),
            Err((reason, detail)) => summary.skipped.push((row.id.clone(), reason, detail)),
        }
    }
    // Materials of every slot, flattened with their parents.
    let mut material_packages: BTreeSet<String> = BTreeSet::new();
    for d in &done {
        let meshes =
            std::iter::once(&d.assembled.body).chain(d.assembled.wheels.iter().map(|w| &w.mesh));
        for mesh in meshes {
            material_packages.extend(mesh.slots.iter().flatten().cloned());
        }
    }
    let mut folded = BTreeSet::new();
    let mut effective: BTreeMap<String, Effective> = BTreeMap::new();
    let mut wanted_textures: BTreeSet<String> = BTreeSet::new();
    for package in &material_packages {
        let Some(mut eff) = flatten(package, &pass.materials, &mut folded) else {
            summary.materials_missing += 1;
            continue;
        };
        eff.textures.retain(|_, texture| {
            if pass.textures.contains_key(texture) {
                true
            } else {
                summary.textures_missing += 1;
                false
            }
        });
        wanted_textures.extend(eff.textures.values().cloned());
        effective.insert(package.clone(), eff);
    }
    // Texture ids over unique PNG contents.
    let mut by_sha: BTreeMap<&str, String> = BTreeMap::new();
    let mut unique: Vec<(String, &str)> = Vec::new();
    let mut texture_ids: BTreeMap<&str, String> = BTreeMap::new();
    let mut aliases: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for package in &wanted_textures {
        let record = &pass.textures[package];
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
        texture_ids.insert(package, id);
    }
    let mut files: BTreeMap<String, Source> = BTreeMap::new();
    let mut entries: Vec<FileEntry> = Vec::new();
    let mut texture_out = Vec::new();
    let mut texture_bytes = 0u64;
    for (id, package) in &unique {
        let record = &pass.textures[*package];
        let name = format!("textures/{id}.png");
        let sha256 = hash_file(&record.cache_file)?;
        if sha256 != record.png_sha256 {
            return Err(VehicleError::Io(std::io::Error::other(
                "a cached texture changed on disk",
            )));
        }
        texture_bytes += record.png_size;
        entries.push(FileEntry {
            path: name.clone(),
            bytes: record.png_size,
            sha256,
        });
        files.insert(name.clone(), Source::File(record.cache_file.clone()));
        texture_out.push((id.clone(), name, record));
    }
    let mut material_ids: BTreeMap<&str, String> = BTreeMap::new();
    let mut material_out = Vec::new();
    for (index, (package, eff)) in effective.iter().enumerate() {
        let id = format!("m{:04}", index + 1);
        let textures = eff
            .textures
            .iter()
            .filter_map(|(slot, texture)| {
                texture_ids
                    .get(texture.as_str())
                    .map(|t| (slot.key(), t.clone()))
            })
            .collect();
        material_out.push(MaterialOut {
            id: id.clone(),
            blend_mode: neutral_blend(eff.blend_mode.as_deref()),
            two_sided: eff.two_sided.unwrap_or(false),
            base_color_factor: eff.base_color,
            roughness: eff.roughness,
            metallic: eff.metallic,
            textures,
        });
        material_ids.insert(package, id);
    }
    // Meshes, vehicles.
    let mut mesh_out: Vec<MeshOut> = Vec::new();
    let mut vehicles_out: Vec<VehicleOut> = Vec::new();
    let mut mapping_vehicles: Vec<MappingVehicle> = Vec::new();
    let mut add_mesh = |mesh: &AssembledMesh,
                        files: &mut BTreeMap<String, Source>,
                        entries: &mut Vec<FileEntry>,
                        summary: &mut VehicleSummary|
     -> Result<String, VehicleError> {
        let id = format!("v{:04}", mesh_out.len() + 1);
        let name = format!("meshes/{id}.msh");
        let bytes = mesh.encoded.bytes.clone();
        let verdict = PackedMesh::decode(&bytes)
            .map_err(|_| "undecodable")
            .and_then(|m| m.sanity(mesh.slots.len()));
        if let Err(reason) = verdict {
            return Err(VehicleError::Io(std::io::Error::other(format!(
                "a generated mesh fails the sanity gate: {reason}"
            ))));
        }
        let slots: Vec<Option<String>> = mesh
            .slots
            .iter()
            .map(|p| p.as_deref().and_then(|p| material_ids.get(p)).cloned())
            .collect();
        summary.slots += slots.len();
        summary.slots_unresolved += slots.iter().filter(|s| s.is_none()).count();
        summary.vertices += mesh.encoded.vertices as u64;
        summary.triangles += mesh.encoded.triangles as u64;
        summary.mesh_bytes += bytes.len() as u64;
        let sha256 = sha256_hex(Sha256::digest(&bytes));
        entries.push(FileEntry {
            path: name.clone(),
            bytes: bytes.len() as u64,
            sha256: sha256.clone(),
        });
        mesh_out.push(MeshOut {
            id: id.clone(),
            file: name.clone(),
            vertices: mesh.encoded.vertices,
            triangles: mesh.encoded.triangles,
            bytes: bytes.len() as u64,
            sha256,
            bbox_min: mesh.encoded.bbox_min,
            bbox_max: mesh.encoded.bbox_max,
            slots,
        });
        files.insert(name, Source::Bytes(bytes));
        Ok(id)
    };
    for d in &done {
        let a = &d.assembled;
        let body = add_mesh(&a.body, &mut files, &mut entries, &mut summary)?;
        let mut wheels = Vec::new();
        for w in &a.wheels {
            let mesh = add_mesh(&w.mesh, &mut files, &mut entries, &mut summary)?;
            summary.max_wheel_bone_offset_cm =
                summary.max_wheel_bone_offset_cm.max(w.bone_offset_cm);
            wheels.push(WheelOut {
                wheel: w.role,
                mesh,
                position: w.position_m.map(r5),
                radius_m: r5(w.radius_m),
                width_m: r5(w.width_m),
                steered: w.steered,
            });
        }
        let catalogue_size = [d.row.length_m, d.row.width_m, d.row.height_m];
        let deviation: [f64; 3] =
            std::array::from_fn(|k| (a.size_m[k] - catalogue_size[k]) / catalogue_size[k] * 100.0);
        summary
            .deviations
            .push((d.row.id.clone(), a.size_m, catalogue_size, deviation));
        if a.flipped_winding {
            summary.flipped.push(d.row.id.clone());
        }
        summary.mixed_triangles += a.mixed_triangles;
        vehicles_out.push(VehicleOut {
            id: d.row.id.clone(),
            wheel_count: d.row.wheels,
            body,
            wheels,
            size_m: a.size_m.map(r5),
            catalogue_size_m: catalogue_size,
            deviation_pct: deviation.map(|v| (v * 10.0).round() / 10.0),
            flagged: deviation.iter().any(|v| v.abs() > FLAG_DEVIATION_PCT),
            wheelbase_m: r5(a.wheelbase_m),
            track_m: a.track_m.map(r5),
        });
        mapping_vehicles.push(MappingVehicle {
            id: &d.row.id,
            blueprint: d.blueprint,
            skeletal_package: &d.skeletal,
            skeletal_tar_path: &pass.skeletals[&d.skeletal].tar_path,
            wheel_bones: a.wheels.iter().map(|w| (w.role, w.bone.as_str())).collect(),
        });
    }
    drop(add_mesh);
    summary.vehicles = vehicles_out.len();
    summary.meshes = mesh_out.len();
    summary.materials = material_out.len();
    summary.textures = unique.len();
    summary.texture_bytes = texture_bytes;
    let vehicles_json = serde_json::to_vec_pretty(&VehiclesFile {
        schema_version: VEHICLE_SCHEMA_VERSION,
        kind: KIND,
        frame: FRAME,
        vehicles: vehicles_out,
    })?;
    let meshes_json = serde_json::to_vec_pretty(&MeshesFile {
        schema_version: VEHICLE_SCHEMA_VERSION,
        kind: KIND,
        meshes: mesh_out,
    })?;
    let materials_json = serde_json::to_vec_pretty(&MaterialsFile {
        schema_version: VEHICLE_SCHEMA_VERSION,
        kind: KIND,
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
    for (name, bytes) in [
        ("materials.json", materials_json.as_slice()),
        ("meshes.json", meshes_json.as_slice()),
        ("vehicles.json", vehicles_json.as_slice()),
        ("LICENSES", LICENCE_TEXT.as_bytes()),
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
        schema_version: VEHICLE_SCHEMA_VERSION,
        format: "carsymart",
        kind: KIND,
        stage: "vehicles",
        source: SourceOut {
            description: "CARLA 0.9.15 content tarball 20231108_c5101a5.tar.gz",
            tarball_sha256: &pass.tarball_sha256,
            tarball_size: pass.tarball_size,
        },
        licence: "LOCAL USE ONLY. CC-BY-4.0 declared by the source; manufacturers' trademarks are not covered",
        redistribution: "restricted",
        ships_in_distribution: false,
        third_party_content: "yes_trademarks",
        licence_scope: "local_use_only",
        counts: Counts {
            vehicles: summary.vehicles,
            materials: summary.materials,
            textures: summary.textures,
            texture_bytes,
            meshes: summary.meshes,
            vertices: summary.vertices,
            triangles: summary.triangles,
            mesh_bytes: summary.mesh_bytes,
        },
        files: entries,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;
    // Generated names and texts are clean (the catalogue ids of vehicles.json
    // are public and generic; they are not part of this check).
    for name in files.keys() {
        check_text("file name", name)?;
    }
    for (what, bytes) in [
        ("MANIFEST.json", &manifest_json),
        ("materials.json", &materials_json),
        ("meshes.json", &meshes_json),
    ] {
        check_text(what, std::str::from_utf8(bytes).unwrap_or(""))?;
    }
    check_text("LICENSES", LICENCE_TEXT)?;

    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = out.with_extension("carsymart.tmp");
    {
        let mut writer = std::io::BufWriter::new(fs::File::create(&temporary)?);
        container::write_to(&mut writer, &files, &manifest_json)?;
        writer.flush()?;
    }
    fs::rename(&temporary, out)?;
    let mapping = Mapping {
        vehicles: mapping_vehicles,
        skipped: summary
            .skipped
            .iter()
            .map(|(id, reason, detail)| (id.as_str(), *reason, detail.as_str()))
            .collect(),
        materials: material_ids
            .iter()
            .map(|(package, id)| (id.clone(), *package))
            .collect(),
        textures: unique
            .iter()
            .map(|(id, package)| {
                (
                    id.clone(),
                    *package,
                    pass.textures[*package].tar_path.as_str(),
                )
            })
            .collect(),
    };
    let _ = aliases;
    if let Some(parent) = mapping_out.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = mapping_out.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(&mapping)?)?;
    fs::rename(&temporary, mapping_out)?;
    summary.package_bytes = fs::metadata(out)?.len();
    summary.package_sha256 = hash_file(out)?;
    Ok(summary)
}

fn r5(v: f64) -> f64 {
    (v * 1e5).round() / 1e5 + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skeletal::{Bone, Section, SkelMaterial, Vertex};

    /// An axis-aligned box of 12 triangles with flat, outward normals, every
    /// corner following `bone`. Centimetres, editor frame.
    fn cube(centre: [f32; 3], half: [f32; 3], bone: u16, lod: &mut SkeletalLod) {
        // (normal axis, sign) of the six faces and the two other axes.
        for (axis, sign) in [
            (0usize, 1.0f32),
            (0, -1.0),
            (1, 1.0),
            (1, -1.0),
            (2, 1.0),
            (2, -1.0),
        ] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let corner = |a: f32, b: f32| {
                let mut p = centre;
                p[axis] += sign * half[axis];
                p[u] += a * half[u];
                p[v] += b * half[v];
                let mut normal = [0.0; 3];
                normal[axis] = sign;
                Vertex {
                    position: p,
                    normal,
                    uv: [0.0, 0.0],
                    bone,
                }
            };
            let base = lod.vertices.len() as u32;
            lod.vertices.extend([
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ]);
            // The corner order of a face turns the other way on the opposite face.
            if sign > 0.0 {
                lod.indices
                    .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            } else {
                lod.indices
                    .extend([base, base + 2, base + 1, base, base + 3, base + 2]);
            }
        }
    }

    fn bone(name: &str, parent: i32, translation: [f32; 3]) -> Bone {
        Bone {
            name: name.into(),
            parent,
            rotation: [0.0, 0.0, 0.0, 1.0],
            translation,
        }
    }

    /// A car: body on bone 0, a wheel box on each of four wheel bones. The editor's
    /// Y points right, so the left wheels sit at negative Y.
    fn car() -> SkeletalLod {
        let mut lod = SkeletalLod {
            materials: vec![SkelMaterial {
                material: None,
                slot_name: "body".into(),
            }],
            bones: vec![bone("Vehicle_Base", -1, [0.0; 3])],
            sections: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
        };
        cube([0.0, 0.0, 90.0], [200.0, 90.0, 60.0], 0, &mut lod);
        for (i, (name, x, y)) in [
            ("Wheel_Front_Left", 130.0, -80.0),
            ("Wheel_Front_Right", 130.0, 80.0),
            ("Wheel_Rear_Right", -130.0, 80.0),
            ("Wheel_Rear_Left", -130.0, -80.0),
        ]
        .into_iter()
        .enumerate()
        {
            lod.bones.push(bone(name, 0, [x, y, 35.0]));
            cube([x, y, 35.0], [35.0, 12.0, 35.0], (i + 1) as u16, &mut lod);
        }
        lod.sections.push(Section {
            material_index: 0,
            triangles: (lod.indices.len() / 3) as u32,
            first_index: 0,
            base_vertex: 0,
            vertex_count: lod.vertices.len() as u32,
        });
        lod
    }

    fn row(wheels: usize) -> CatalogueRow {
        CatalogueRow {
            id: "test-car".into(),
            wheels,
            length_m: 4.0,
            width_m: 1.84,
            height_m: 1.5,
            wheelbase_m: 2.6,
        }
    }

    #[test]
    fn a_car_is_split_into_a_body_and_four_wheels_with_distinct_roles() {
        let a = assemble(&car(), &row(4), &[]).unwrap();
        let roles: BTreeSet<&str> = a.wheels.iter().map(|w| w.role).collect();
        assert_eq!(roles, BTreeSet::from(["FL", "FR", "RL", "RR"]));
        assert!((a.size_m[0] - 4.0).abs() < 1e-3 && (a.size_m[1] - 1.84).abs() < 1e-3);
        assert!((a.wheelbase_m - 2.6).abs() < 1e-3, "{}", a.wheelbase_m);
        assert!((a.track_m.unwrap() - 1.6).abs() < 1e-3);
        for w in &a.wheels {
            // The project frame: X forward, Y left (the editor's negative Y).
            let left = w.role.ends_with('L');
            assert_eq!(w.position_m[1] > 0.0, left, "{}", w.role);
            assert_eq!(w.position_m[0] > 0.0, w.role.starts_with('F'));
            assert!((w.radius_m - 0.35).abs() < 1e-3 && (w.width_m - 0.24).abs() < 1e-3);
            assert!(w.bone_offset_cm < 0.01);
        }
        // Each mesh has its own blob: three triangles share nothing with the body.
        assert_eq!(a.body.encoded.triangles, 12);
        assert!(a.wheels.iter().all(|w| w.mesh.encoded.triangles == 12));
    }

    #[test]
    fn a_triangle_bridging_a_wheel_and_the_body_stays_with_the_body() {
        let mut lod = car();
        // One stray triangle from the body to the far end of the front-left wheel.
        lod.indices.extend([0, 1, 30]);
        lod.sections[0].triangles += 1;
        let a = assemble(&lod, &row(4), &[]).unwrap();
        assert_eq!(a.mixed_triangles, 1);
        assert!((a.wheelbase_m - 2.6).abs() < 1e-3, "{}", a.wheelbase_m);
        assert_eq!(a.body.encoded.triangles, 13);
    }

    #[test]
    fn assembling_is_deterministic() {
        let (a, b) = (
            assemble(&car(), &row(4), &[]).unwrap(),
            assemble(&car(), &row(4), &[]).unwrap(),
        );
        assert_eq!(a.body.encoded, b.body.encoded);
        assert_eq!(a.wheels.len(), b.wheels.len());
        for (x, y) in a.wheels.iter().zip(&b.wheels) {
            assert_eq!((x.role, &x.mesh.encoded), (y.role, &y.mesh.encoded));
        }
    }

    #[test]
    fn a_wrong_catalogue_row_is_a_typed_skip_not_a_guess() {
        // Two wheels expected, four found.
        assert_eq!(assemble(&car(), &row(2), &[]).unwrap_err().0, "wheel_count");
        // A catalogue size far from the geometry.
        let mut far = row(4);
        far.length_m = 12.0;
        assert_eq!(assemble(&car(), &far, &[]).unwrap_err().0, "bbox_mismatch");
        // Nothing but wheels.
        let mut wheels_only = car();
        wheels_only.vertices.clear();
        wheels_only.indices.clear();
        for (i, b) in (1..=4u16).enumerate() {
            cube(
                [i as f32 * 100.0, 0.0, 0.0],
                [35.0, 12.0, 35.0],
                b,
                &mut wheels_only,
            );
        }
        assert_eq!(
            assemble(&wheels_only, &row(4), &[]).unwrap_err().0,
            "no_body"
        );
    }

    #[test]
    fn a_vehicle_with_a_missing_wheel_bone_name_is_a_wheel_count_skip() {
        let mut lod = car();
        lod.bones[2].name = "Axle".into();
        assert_eq!(assemble(&lod, &row(4), &[]).unwrap_err().0, "wheel_count");
    }

    #[test]
    fn inverted_winding_is_flipped_and_reported() {
        let mut lod = car();
        for tri in lod.indices.as_chunks_mut::<3>().0 {
            tri.swap(1, 2);
        }
        let flipped = assemble(&lod, &row(4), &[]).unwrap();
        let normal = assemble(&car(), &row(4), &[]).unwrap();
        assert_ne!(flipped.flipped_winding, normal.flipped_winding);
        // Either way the packed triangles end up with the same orientation.
        let (a, b) = (
            PackedMesh::decode(&flipped.body.encoded.bytes).unwrap(),
            PackedMesh::decode(&normal.body.encoded.bytes).unwrap(),
        );
        assert_eq!(a.sanity(1), Ok(()));
        assert_eq!(a.triangle_count(), b.triangle_count());
    }

    #[test]
    fn only_the_bones_named_wheel_become_wheels() {
        assert!(
            wheel_bone("Wheel_Front_Left")
                && wheel_bone("FrontWheelGeo")
                && wheel_bone("RearWheelGeo")
        );
        assert!(!wheel_bone("Vehicle_Base") && !wheel_bone("Handler") && !wheel_bone("Seat"));
    }
}
