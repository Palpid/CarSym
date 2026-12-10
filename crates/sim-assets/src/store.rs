//! Installed maps live in `<data directory>/maps/<id>.carsymmap`, each one file,
//! so that replacing a map is a single rename.

use std::ffi::OsString;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::package::{included_summaries, read_manifest, valid_id};
use crate::{AssetError, EXTENSION, Package, PackageLimits, Summary, included};

/// Most installed maps listed.
const MAX_LISTED: usize = 1_000;
/// Age after which a temporary file of an installation is taken to be abandoned.
/// A younger one may belong to an installation running in another process.
const STALE_PARTIAL: Duration = Duration::from_secs(3600);

/// The user data directory of the application: `CARSYM_DATA_DIR`, or the
/// platform's. Only absolute directories count. `variable` reads the
/// environment.
pub fn data_directory(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name: &str| {
        variable(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if let Some(chosen) = variable("CARSYM_DATA_DIR") {
        return Some(PathBuf::from(chosen)).filter(|path| path.is_absolute());
    }
    let base = if cfg!(windows) {
        absolute("APPDATA")
    } else if cfg!(target_os = "macos") {
        absolute("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
    };
    base.map(|base| base.join("carsym"))
}

/// One map that can be asked for.
#[derive(Debug)]
pub struct Listing {
    pub id: String,
    /// Part of the application rather than installed by the user.
    pub included: bool,
    /// An installed file that is damaged is listed with the reason. A listed map
    /// can still be refused when loaded: listing does not import maps.
    pub summary: Result<Summary, AssetError>,
}

/// The included maps plus those of one data directory.
#[derive(Debug, Clone)]
pub struct MapStore {
    maps: Option<PathBuf>,
}

impl MapStore {
    pub fn new(data_directory: &Path) -> Self {
        Self {
            maps: Some(data_directory.join("maps")),
        }
    }

    /// Only the included maps.
    pub fn unavailable() -> Self {
        Self { maps: None }
    }

    /// The store of the current user.
    pub fn from_environment() -> Self {
        data_directory(|name| std::env::var_os(name))
            .map_or_else(Self::unavailable, |directory| Self::new(&directory))
    }

    /// Ordered by id, included maps first. Cheap: it checks each container,
    /// manifest and hash, and imports nothing.
    pub fn list(&self, limits: &PackageLimits) -> Result<Vec<Listing>, AssetError> {
        let mut listed: Vec<Listing> = included_summaries()?
            .into_iter()
            .map(|(id, summary)| Listing {
                id,
                included: true,
                summary: Ok(summary),
            })
            .collect();
        let mut installed: Vec<String> = Vec::new();
        if let Some(maps) = &self.maps {
            let entries = match std::fs::read_dir(maps) {
                Ok(entries) => Some(entries),
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(error) => return Err(io("list the installed maps", &error)),
            };
            for entry in entries.into_iter().flatten() {
                let entry = entry.map_err(|error| io("list the installed maps", &error))?;
                let name = entry.file_name();
                let id = name
                    .to_str()
                    .and_then(|name| name.strip_suffix(EXTENSION))
                    .and_then(|name| name.strip_suffix('.'));
                if let Some(id) = id.filter(|id| valid_id(id)) {
                    installed.push(id.to_string());
                }
            }
        }
        installed.sort();
        installed.retain(|id| !listed.iter().any(|map| map.id == *id));
        installed.truncate(MAX_LISTED);
        listed.extend(installed.into_iter().map(|id| Listing {
            summary: self.summarize(&id, limits),
            included: false,
            id,
        }));
        Ok(listed)
    }

    /// The validated package of `id`; installed files are checked on every load.
    pub fn load(&self, id: &str, limits: &PackageLimits) -> Result<Package, AssetError> {
        if !valid_id(id) {
            return Err(AssetError::NotFound(id.to_string()));
        }
        if !is_included(id)? {
            return self.load_installed(id, limits);
        }
        included(limits)?
            .into_iter()
            .find(|p| p.manifest().id == id)
            .ok_or_else(|| AssetError::NotFound(id.to_string()))
    }

    /// Installs `package`, replacing atomically an installed map of the same id,
    /// whose version is returned. A failure leaves what was there.
    pub fn install(
        &self,
        package: &Package,
        limits: &PackageLimits,
    ) -> Result<Option<String>, AssetError> {
        let id = &package.manifest().id;
        if is_included(id)? {
            return Err(AssetError::Reserved(id.clone()));
        }
        let maps = self.maps.as_ref().ok_or(AssetError::NoDataDirectory)?;
        std::fs::create_dir_all(maps).map_err(|error| io("create the map directory", &error))?;
        remove_stale_partials(maps);
        let replaced = self
            .summarize(id, limits)
            .ok()
            .map(|previous| previous.version);

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let partial = maps.join(format!(
            ".{id}.{}.{}.partial",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let written = write_new(&partial, &package.to_bytes())
            .and_then(|()| std::fs::rename(&partial, maps.join(file_name(id))));
        if let Err(error) = written {
            let _ = std::fs::remove_file(&partial);
            return Err(io("install the map", &error));
        }
        // Makes the rename durable; not every platform allows opening a directory.
        let _ = File::open(maps).and_then(|directory| directory.sync_all());
        Ok(replaced)
    }

    fn summarize(&self, id: &str, limits: &PackageLimits) -> Result<Summary, AssetError> {
        let manifest = read_manifest(&self.installed_bytes(id, limits)?, limits)?;
        same_id(id, &manifest.id)?;
        Ok(Summary::new(
            manifest.version,
            manifest.license,
            &manifest.spawn_points,
        ))
    }

    fn load_installed(&self, id: &str, limits: &PackageLimits) -> Result<Package, AssetError> {
        let package = Package::read(&self.installed_bytes(id, limits)?, limits)?;
        same_id(id, &package.manifest().id)?;
        Ok(package)
    }

    fn installed_bytes(&self, id: &str, limits: &PackageLimits) -> Result<Vec<u8>, AssetError> {
        let missing = || AssetError::NotFound(id.to_string());
        let path = self.maps.as_ref().ok_or_else(missing)?.join(file_name(id));
        let metadata = std::fs::symlink_metadata(&path).map_err(|error| match error.kind() {
            ErrorKind::NotFound => missing(),
            _ => io("read the installed map", &error),
        })?;
        if !metadata.is_file() {
            return Err(AssetError::Archive(
                "the installed map is not a file".into(),
            ));
        }
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|file| {
                file.take(limits.max_package_bytes as u64 + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|error| io("read the installed map", &error))?;
        Ok(bytes)
    }
}

fn is_included(id: &str) -> Result<bool, AssetError> {
    Ok(included_summaries()?.iter().any(|(name, _)| name == id))
}

/// A package must be filed under its own id.
fn same_id(file: &str, declared: &str) -> Result<(), AssetError> {
    if file == declared {
        return Ok(());
    }
    Err(AssetError::Manifest(format!(
        "the file of `{file}` holds the map `{declared}`"
    )))
}

/// Removes what interrupted installations left behind. Best effort: a file that
/// cannot be removed does not stop an installation.
fn remove_stale_partials(maps: &Path) {
    let Ok(entries) = std::fs::read_dir(maps) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry.file_name().to_str().is_some_and(is_partial);
        // `metadata` of an entry does not follow links.
        let stale = || {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some(modified.elapsed().ok()? > STALE_PARTIAL)
        };
        if ours && stale() == Some(true) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// `.<id>.<process>.<count>.partial`, as [`MapStore::install`] names them.
fn is_partial(name: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let Some(name) = name
        .strip_prefix('.')
        .and_then(|name| name.strip_suffix(".partial"))
    else {
        return false;
    };
    let parts: Vec<&str> = name.split('.').collect();
    matches!(parts[..], [id, process, count] if valid_id(id) && digits(process) && digits(count))
}

fn file_name(id: &str) -> String {
    format!("{id}.{EXTENSION}")
}

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn io(action: &'static str, error: &std::io::Error) -> AssetError {
    AssetError::Io {
        action,
        kind: error.kind(),
    }
}
