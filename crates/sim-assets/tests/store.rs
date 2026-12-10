//! The user's map directory: atomic installs, listing and loading.

use std::path::PathBuf;

use sim_assets::{AssetError, MapStore, Package, PackageLimits};

const MANIFEST: &str = include_str!("../../../tests/fixtures/packages/hill/manifest.json");
const XODR: &str = include_str!("../../../tests/fixtures/packages/hill/map.xodr");
const LICENSES: &str = include_str!("../../../tests/fixtures/packages/hill/LICENSES");

fn package(version: &str) -> Package {
    let manifest = MANIFEST.replace(
        "\"version\": \"1.0.0\"",
        &format!("\"version\": \"{version}\""),
    );
    Package::build(
        &manifest,
        XODR.into(),
        LICENSES.into(),
        &PackageLimits::default(),
    )
    .unwrap()
}

/// A data directory that does not exist yet.
fn data(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    path
}

fn ids(store: &MapStore) -> Vec<(String, String, bool)> {
    store
        .list(&PackageLimits::default())
        .unwrap()
        .into_iter()
        .map(|entry| {
            let version = entry
                .summary
                .map_or_else(|_| "broken".into(), |summary| summary.version);
            (entry.id, version, entry.included)
        })
        .collect()
}

fn entry(id: &str, version: &str, included: bool) -> (String, String, bool) {
    (id.into(), version.into(), included)
}

#[test]
fn installing_replaces_the_whole_package_and_leaves_no_partial_files() {
    let directory = data("install");
    let store = MapStore::new(&directory);
    let limits = PackageLimits::default();
    assert_eq!(ids(&store), [entry("carsym-circuit", "1.1.0", true)]);

    assert_eq!(store.install(&package("1.0.0"), &limits).unwrap(), None);
    let replaced = store.install(&package("1.1.0"), &limits).unwrap();
    assert_eq!(replaced.as_deref(), Some("1.0.0"));

    assert_eq!(
        ids(&store),
        [
            entry("carsym-circuit", "1.1.0", true),
            entry("hill-junction", "1.1.0", false)
        ]
    );
    let loaded = store.load("hill-junction", &limits).unwrap();
    assert_eq!(loaded.to_bytes(), package("1.1.0").to_bytes());
    let files: Vec<String> = std::fs::read_dir(directory.join("maps"))
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(files, ["hill-junction.carsymmap"]);
}

#[test]
fn a_damaged_or_foreign_installed_file_is_reported_not_trusted() {
    let directory = data("damaged");
    let store = MapStore::new(&directory);
    let limits = PackageLimits::default();
    store.install(&package("1.0.0"), &limits).unwrap();
    let maps = directory.join("maps");
    let installed = maps.join("hill-junction.carsymmap");
    // A package filed under another id.
    std::fs::copy(&installed, maps.join("other.carsymmap")).unwrap();
    std::fs::write(&installed, b"truncated").unwrap();
    // Left behind by an interrupted install, and unrelated files.
    std::fs::write(maps.join(".hill-junction.1.partial"), b"half").unwrap();
    std::fs::write(maps.join("notes.txt"), b"x").unwrap();

    assert_eq!(
        ids(&store),
        [
            entry("carsym-circuit", "1.1.0", true),
            entry("hill-junction", "broken", false),
            entry("other", "broken", false)
        ]
    );
    assert!(store.load("hill-junction", &limits).is_err());
    assert!(store.load("other", &limits).is_err());
    // Installing again repairs it.
    store.install(&package("1.0.0"), &limits).unwrap();
    store.load("hill-junction", &limits).unwrap();
}

#[cfg(unix)]
#[test]
fn a_symlink_in_the_store_is_not_followed() {
    let directory = data("symlink");
    let maps = directory.join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    let outside = directory.join("outside.carsymmap");
    std::fs::write(&outside, package("1.0.0").to_bytes()).unwrap();
    std::os::unix::fs::symlink(&outside, maps.join("hill-junction.carsymmap")).unwrap();
    let store = MapStore::new(&directory);
    assert!(
        store
            .load("hill-junction", &PackageLimits::default())
            .is_err()
    );
}

#[test]
fn unknown_and_unsafe_ids_are_not_looked_up() {
    let store = MapStore::new(&data("unknown"));
    let limits = PackageLimits::default();
    for id in ["nothing", "../carsym-circuit", "/etc/passwd", ""] {
        let error = store.load(id, &limits).unwrap_err();
        assert!(matches!(error, AssetError::NotFound(_)), "{id}: {error}");
    }
}

#[test]
fn the_included_id_cannot_be_taken_over() {
    let store = MapStore::new(&data("reserved"));
    let included = sim_assets::included(&PackageLimits::default()).unwrap();
    let error = store
        .install(&included[0], &PackageLimits::default())
        .unwrap_err();
    assert!(matches!(error, AssetError::Reserved(_)), "{error}");
}

#[test]
fn without_a_data_directory_only_the_included_maps_exist() {
    let store = MapStore::unavailable();
    let limits = PackageLimits::default();
    assert_eq!(ids(&store), [entry("carsym-circuit", "1.1.0", true)]);
    store.load("carsym-circuit", &limits).unwrap();
    let error = store.install(&package("1.0.0"), &limits).unwrap_err();
    assert!(matches!(error, AssetError::NoDataDirectory), "{error}");
}

#[cfg(target_os = "linux")]
#[test]
fn the_data_directory_follows_the_platform_convention() {
    let at = |variables: &[(&str, &str)]| {
        sim_assets::data_directory(|name| {
            let found = variables.iter().find(|(n, _)| *n == name);
            found.map(|(_, value)| value.into())
        })
    };
    let all = [
        ("CARSYM_DATA_DIR", "/data/mine"),
        ("XDG_DATA_HOME", "/home/u/.xdg"),
        ("HOME", "/home/u"),
    ];
    assert_eq!(at(&all), Some(PathBuf::from("/data/mine")));
    assert_eq!(at(&all[1..]), Some(PathBuf::from("/home/u/.xdg/carsym")));
    assert_eq!(
        at(&all[2..]),
        Some(PathBuf::from("/home/u/.local/share/carsym"))
    );
    assert_eq!(at(&[]), None);
    // A relative directory would depend on where the program was started.
    assert_eq!(at(&[("CARSYM_DATA_DIR", "maps"), ("HOME", "")]), None);
}

#[test]
fn installing_removes_old_partial_files_but_not_recent_ones() {
    let directory = data("partials");
    let maps = directory.join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    let old = maps.join(".hill-junction.4242.0.partial");
    let recent = maps.join(".hill-junction.4242.1.partial");
    let unrelated = maps.join("keep.partial");
    for path in [&old, &recent, &unrelated] {
        std::fs::write(path, b"half").unwrap();
    }
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 24 * 3600);
    for path in [&old, &unrelated] {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
    }
    MapStore::new(&directory)
        .install(&package("1.0.0"), &PackageLimits::default())
        .unwrap();
    assert!(!old.exists(), "the stale partial file stays");
    // It may belong to an installation running now.
    assert!(recent.exists());
    assert!(unrelated.exists(), "only the store's own files are removed");
}

/// A ustar entry written independently of the crate.
fn tar_entry(name: &str, data: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    header[148..156].copy_from_slice(b"        ");
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut out = header.to_vec();
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}

/// Listing reads the manifest and checks the hashes; the map is only imported,
/// and fully judged, when it is loaded.
#[test]
fn listing_does_not_import_maps_and_loading_still_does() {
    let directory = data("cheap");
    let maps = directory.join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    let broken_map = "<OpenDRIVE>";
    let mut manifest = serde_json::to_value(package("1.0.0").manifest()).unwrap();
    let digest: String = <sha2::Sha256 as sha2::Digest>::digest(broken_map)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    manifest["files"][0]["sha256"] = digest.into();
    manifest["files"][0]["bytes"] = broken_map.len().into();
    let mut bytes = [
        tar_entry("manifest.json", manifest.to_string().as_bytes()),
        tar_entry("map.xodr", broken_map.as_bytes()),
        tar_entry("LICENSES", LICENSES.as_bytes()),
    ]
    .concat();
    bytes.resize(bytes.len() + 1024, 0);
    std::fs::write(maps.join("hill-junction.carsymmap"), bytes).unwrap();

    let store = MapStore::new(&directory);
    assert_eq!(ids(&store)[1], entry("hill-junction", "1.0.0", false));
    let error = store
        .load("hill-junction", &PackageLimits::default())
        .unwrap_err();
    assert!(matches!(error, AssetError::Map(_)), "{error}");
}
