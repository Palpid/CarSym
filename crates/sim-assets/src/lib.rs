//! Map packages: one versioned file per map, validated before anything is used
//! from it, and the user's directory where they are installed.
//!
//! A package is data only. Nothing in it is executed, and reading one touches no
//! file other than the package itself. `docs/MAP_FORMAT.md` is the format.

mod archive;
mod error;
mod package;
mod store;

pub use error::AssetError;
pub use package::{
    Bounds, FileEntry, Manifest, Package, PackageLimits, SpawnPoint, Summary, included,
};
pub use store::{Listing, MapStore, data_directory};

/// Version of the manifest and of the archive layout.
pub const SCHEMA_VERSION: u32 = 1;
/// File name extension of a package.
pub const EXTENSION: &str = "carsymmap";
/// What `min_app_version` is compared with.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
