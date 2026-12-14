//! Offline art extractor: stage 1 (textures and materials) and stage 2 (static
//! meshes).
//!
//! Streams the CARLA content tarball once (system `gzip -dc`, through the
//! reader of `carla-inventory`) and writes an optional, separate art package
//! (`.carsymart`, see `docs/ART_PACKAGE.md`) with the source PNGs of the
//! textures of one map, a neutral JSON of its materials, and the geometry of
//! the static meshes the map places (level of detail 0, compact blobs, a slot
//! table per mesh pointing to the materials). Vehicles and
//! anything the deny-list names never enter. No game code uses this crate and
//! the simulation never needs its output.
//!
//! Own readers are used for the zlib stream, PNG structure and the package
//! tables because the dependency allowlist has no compression or image crate.

pub mod blueprint;
pub mod build;
pub mod container;
pub mod deny;
pub mod inflate;
pub mod level;
pub mod material;
pub mod mesh;
pub mod meshpack;
pub mod pass;
pub mod placement;
pub mod png;
pub mod skeletal;
pub mod texture;
pub mod uasset;
pub mod vehicle_table;
pub mod vehicles;
pub mod verify;
pub mod vverify;
pub mod xform;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use carla_inventory::{InventoryError, with_tar_gz};

pub use build::{BuildError, Selection, Summary, select, write_package};
pub use pass::{Limits, Options, PassData, PassError};
pub use verify::{ReadMesh, read_meshes};

#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    #[error("cannot read the tarball: {0}")]
    Archive(#[from] InventoryError),
    #[error("{0}")]
    Pass(#[from] PassError),
    #[error("{0}")]
    Build(#[from] BuildError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Vehicle(#[from] vehicles::VehicleError),
    #[error("the tarball changed between the two streams (SHA-256 differs)")]
    TarballChanged,
}

/// Everything `extract` needs.
#[derive(Debug, Clone)]
pub struct ExtractJob {
    pub tarball: PathBuf,
    pub out: PathBuf,
    pub mapping: PathBuf,
    pub options: Options,
    pub max_texture_bytes: u64,
}

/// The report of a finished extraction.
#[derive(Debug)]
pub struct Report {
    pub data: PassData,
    pub selection: Selection,
    pub summary: Summary,
}

/// Streams the tarball once and writes the package and the mapping.
pub fn extract(job: &ExtractJob) -> Result<Report, ArtError> {
    let file = File::open(&job.tarball)?;
    let options = job.options.clone();
    let (data, tarball_sha256, tarball_size) =
        with_tar_gz(BufReader::with_capacity(1 << 20, file), |reader| {
            pass::run_lenient(reader, &options)
        })?;
    let mut data = data?;
    if !data.late_meshes.is_empty() && !options.all_meshes {
        // Meshes needed by a level or Blueprint that the stream had passed
        // already: read them with a second stream (decompress and skip).
        let file = File::open(&job.tarball)?;
        let (late, second_sha256, _) =
            with_tar_gz(BufReader::with_capacity(1 << 20, file), |reader| {
                pass::read_late(reader, &options, &mut data)
            })?;
        if second_sha256 != tarball_sha256 {
            return Err(ArtError::TarballChanged);
        }
        late?;
    } else if !data.late_meshes.is_empty() {
        return Err(PassError::LevelAfterMesh(data.late_meshes.len()).into());
    }
    data.tarball_sha256 = tarball_sha256;
    data.tarball_size = tarball_size;
    let selection = select(&data);
    let summary = write_package(
        &data,
        &selection,
        &job.options.map.to_ascii_lowercase(),
        job.max_texture_bytes,
        &job.out,
        &job.mapping,
    )?;
    pass::clear_cache(&job.options.cache_dir)?;
    Ok(Report {
        data,
        selection,
        summary,
    })
}

/// Reads and checks a package file; see [`verify::check_package`].
pub fn verify_file(path: &Path) -> Result<verify::Verified, verify::VerifyError> {
    verify::check_package(&std::fs::read(path)?)
}

/// Everything `extract-vehicles` needs. Vehicle art is local-only: every path
/// is checked by [`vehicles::check_local_path`].
#[derive(Debug, Clone)]
pub struct VehicleJob {
    pub tarball: PathBuf,
    pub out: PathBuf,
    pub mapping: PathBuf,
    pub cache: PathBuf,
    pub catalogue: PathBuf,
    pub limits: Limits,
}

/// The report of a finished vehicle extraction.
#[derive(Debug)]
pub struct VehicleReport {
    pub counts: vehicles::VehicleCounts,
    pub summary: vehicles::VehicleSummary,
}

/// Streams the tarball once and writes the local-only vehicle package and its
/// mapping.
pub fn extract_vehicles(job: &VehicleJob) -> Result<VehicleReport, ArtError> {
    vehicles::check_local_path(&job.out)?;
    vehicles::check_local_path(&job.mapping)?;
    vehicles::check_local_path(&job.cache)?;
    vehicles::check_package_name(&job.out)?;
    let catalogue = vehicles::read_catalogue(&job.catalogue)?;
    let file = File::open(&job.tarball)?;
    let (pass, tarball_sha256, tarball_size) =
        with_tar_gz(BufReader::with_capacity(1 << 20, file), |reader| {
            vehicles::run_pass(reader, &job.limits, &job.cache)
        })?;
    let mut pass = pass?;
    pass.tarball_sha256 = tarball_sha256;
    pass.tarball_size = tarball_size;
    let summary = vehicles::write_vehicle_package(&pass, &catalogue, &job.out, &job.mapping)?;
    pass::clear_cache(&job.cache)?;
    Ok(VehicleReport {
        counts: pass.counts,
        summary,
    })
}

/// What `verify` found: a map package or a vehicle package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifiedPackage {
    Map(verify::Verified),
    Vehicles(vverify::VehicleVerified),
}

/// Reads and checks a package file of either kind.
pub fn verify_any(path: &Path) -> Result<VerifiedPackage, verify::VerifyError> {
    let bytes = std::fs::read(path)?;
    if vverify::package_kind(&bytes).as_deref() == Some(vehicles::KIND) {
        vverify::check_vehicle_package(&bytes).map(VerifiedPackage::Vehicles)
    } else {
        verify::check_package(&bytes).map(VerifiedPackage::Map)
    }
}
