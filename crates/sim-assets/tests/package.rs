//! What a map package accepts and, above all, what it refuses.

use sim_assets::{AssetError, Package, PackageLimits};

const MANIFEST: &str = include_str!("../../../tests/fixtures/packages/hill/manifest.json");
const XODR: &str = include_str!("../../../tests/fixtures/packages/hill/map.xodr");
const LICENSES: &str = include_str!("../../../tests/fixtures/packages/hill/LICENSES");

fn limits() -> PackageLimits {
    PackageLimits::default()
}

fn build_with(manifest: &str) -> Result<Package, AssetError> {
    Package::build(manifest, XODR.into(), LICENSES.into(), &limits())
}

fn package() -> Package {
    build_with(MANIFEST).unwrap()
}

/// A ustar entry written independently of the crate.
fn entry(name: &str, kind: u8, mode: u32, data: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].copy_from_slice(b"        ");
    header[156] = kind;
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut out = header.to_vec();
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}

fn file(name: &str, data: &[u8]) -> Vec<u8> {
    entry(name, b'0', 0o644, data)
}

fn archive(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut out = entries.concat();
    out.resize(out.len() + 1024, 0);
    out
}

/// The manifest as the package writes it, with hashes and bounds.
fn full_manifest() -> serde_json::Value {
    serde_json::to_value(package().manifest()).unwrap()
}

fn with_manifest(manifest: &serde_json::Value) -> Vec<u8> {
    archive(&[
        file("manifest.json", manifest.to_string().as_bytes()),
        file("map.xodr", XODR.as_bytes()),
        file("LICENSES", LICENSES.as_bytes()),
    ])
}

fn refused(bytes: &[u8]) -> AssetError {
    match Package::read(bytes, &limits()) {
        Ok(_) => panic!("the package was accepted"),
        Err(error) => error,
    }
}

#[test]
fn a_package_round_trips_and_is_reproducible() {
    let built = package();
    let bytes = built.to_bytes();
    assert_eq!(bytes, package().to_bytes());
    let read = Package::read(&bytes, &limits()).unwrap();
    assert_eq!(read.manifest(), built.manifest());
    assert_eq!(read.xodr(), XODR);
    assert_eq!(read.licenses(), LICENSES);
    let manifest = read.manifest();
    assert_eq!(manifest.id, "hill-junction");
    assert_eq!(manifest.spawn_points[0].name, "salida");
    // Bounds are those of the road surface: the fixture climbs from 0 to 4.8 m.
    assert!(manifest.bounds.min[2].abs() < 0.05, "{manifest:?}");
    assert!((manifest.bounds.max[2] - 4.8).abs() < 0.05, "{manifest:?}");
    let paths: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["map.xodr", "LICENSES"]);
    assert_eq!(manifest.files[0].bytes, XODR.len() as u64);
    assert_eq!(manifest.files[0].sha256.len(), 64);
}

#[test]
fn the_hand_written_archive_of_the_tests_is_readable() {
    Package::read(&with_manifest(&full_manifest()), &limits()).unwrap();
}

#[test]
fn a_changed_file_is_refused_by_its_hash() {
    let manifest = full_manifest().to_string();
    let tampered = XODR.replace("a=\"4\"", "a=\"3\"");
    assert_eq!(tampered.len(), XODR.len());
    let bytes = archive(&[
        file("manifest.json", manifest.as_bytes()),
        file("map.xodr", tampered.as_bytes()),
        file("LICENSES", LICENSES.as_bytes()),
    ]);
    assert!(matches!(refused(&bytes), AssetError::Hash { .. }));
}

#[test]
fn paths_links_executables_and_unknown_files_are_refused() {
    let good = |name: &str| match name {
        "manifest.json" => file(name, full_manifest().to_string().as_bytes()),
        "map.xodr" => file(name, XODR.as_bytes()),
        _ => file(name, LICENSES.as_bytes()),
    };
    let with = |extra: Vec<u8>| {
        archive(&[
            good("manifest.json"),
            good("map.xodr"),
            good("LICENSES"),
            extra,
        ])
    };
    for name in ["../evil", "/etc/passwd", "sub/file", "a\\b", ".hidden"] {
        let error = refused(&with(file(name, b"x")));
        assert!(matches!(error, AssetError::Entry { .. }), "{name}: {error}");
    }
    for name in ["preview.png", "run.sh"] {
        let error = refused(&with(file(name, b"x")));
        assert!(matches!(error, AssetError::Entry { .. }), "{name}: {error}");
    }
    // Symlink, hard link, character device, directory, pax header.
    for kind in *b"2135x" {
        let bytes = archive(&[
            good("manifest.json"),
            entry("map.xodr", kind, 0o644, b""),
            good("LICENSES"),
        ]);
        let error = refused(&bytes);
        assert!(matches!(error, AssetError::Entry { .. }), "{kind}: {error}");
    }
    let bytes = archive(&[
        good("manifest.json"),
        entry("map.xodr", b'0', 0o755, XODR.as_bytes()),
        good("LICENSES"),
    ]);
    assert!(matches!(refused(&bytes), AssetError::Entry { .. }));
    // A second copy of a file would shadow the checked one.
    assert!(matches!(
        refused(&with(good("map.xodr"))),
        AssetError::Entry { .. }
    ));
}

#[test]
fn damaged_archives_are_refused_without_panicking() {
    let bytes = package().to_bytes();
    for length in [0, 100, 512, 700, bytes.len() / 2, bytes.len() - 1024] {
        let error = refused(&bytes[..length]);
        assert!(matches!(error, AssetError::Archive(_)), "{length}: {error}");
    }
    let mut checksum = bytes.clone();
    checksum[0] ^= 1;
    assert!(matches!(refused(&checksum), AssetError::Archive(_)));
    let mut trailing = bytes.clone();
    trailing.extend_from_slice(&[7; 512]);
    assert!(matches!(refused(&trailing), AssetError::Archive(_)));
    assert!(matches!(refused(&[0xff; 4096]), AssetError::Archive(_)));
    // A size that points far beyond the data.
    let mut huge = entry("map.xodr", b'0', 0o644, b"");
    huge[124..136].copy_from_slice(b"77777777777\0");
    huge[148..156].copy_from_slice(b"        ");
    let sum: u32 = huge.iter().map(|&b| u32::from(b)).sum();
    huge[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    refused(&archive(&[huge]));
}

#[test]
fn a_missing_file_is_refused() {
    let bytes = archive(&[
        file("manifest.json", full_manifest().to_string().as_bytes()),
        file("map.xodr", XODR.as_bytes()),
    ]);
    assert!(matches!(refused(&bytes), AssetError::Entry { .. }));
}

#[test]
fn sizes_and_counts_are_limited() {
    let bytes = package().to_bytes();
    let small = PackageLimits {
        max_package_bytes: 1024,
        ..limits()
    };
    assert!(matches!(
        Package::read(&bytes, &small),
        Err(AssetError::Limit { .. })
    ));
    let small = PackageLimits {
        max_map_bytes: 100,
        ..limits()
    };
    assert!(matches!(
        Package::read(&bytes, &small),
        Err(AssetError::Limit { .. })
    ));
    let mut manifest = full_manifest();
    let point = manifest["spawn_points"][0].clone();
    let many: Vec<_> = (0..limits().max_spawn_points + 1)
        .map(|index| {
            let mut point = point.clone();
            point["name"] = format!("p{index}").into();
            point
        })
        .collect();
    manifest["spawn_points"] = many.into();
    assert!(matches!(
        refused(&with_manifest(&manifest)),
        AssetError::Limit { .. }
    ));
}

#[test]
fn the_default_limits_are_the_documented_ones() {
    let limits = limits();
    assert_eq!(limits.max_map_bytes, 16 << 20);
    assert_eq!(limits.max_package_bytes, 32 << 20);
    assert_eq!(limits.max_manifest_bytes, 64 << 10);
    assert_eq!(limits.max_licenses_bytes, 256 << 10);
}

#[test]
fn a_map_exactly_at_the_size_limit_is_accepted_and_one_byte_more_is_refused() {
    let limit = limits().max_map_bytes;
    // Whitespace after the root element is valid XML and changes nothing else.
    let padded = |size: usize| {
        let mut xodr = String::from(XODR);
        xodr.push_str(&" ".repeat(size - xodr.len()));
        xodr
    };
    let at_limit = Package::build(MANIFEST, padded(limit), LICENSES.into(), &limits()).unwrap();
    let bytes = at_limit.to_bytes();
    assert!(bytes.len() > limit && bytes.len() <= limits().max_package_bytes);
    Package::read(&bytes, &limits()).unwrap();
    let over = Package::build(MANIFEST, padded(limit + 1), LICENSES.into(), &limits());
    assert!(matches!(over, Err(AssetError::Limit { limit: l, .. }) if l == limit));
}

#[test]
fn the_manifest_is_checked_against_the_schema_and_the_map() {
    let reject = |key: &str, value: serde_json::Value| {
        let mut manifest = full_manifest();
        manifest[key] = value;
        refused(&with_manifest(&manifest))
    };
    for id in ["", "Mapa", "a/b", "..", "a.b", "-a", &"a".repeat(65)] {
        let error = reject("id", id.into());
        assert!(matches!(error, AssetError::Manifest(_)), "{id}: {error}");
    }
    assert!(matches!(
        reject("version", "1.0".into()),
        AssetError::Manifest(_)
    ));
    assert!(matches!(
        reject("license", "".into()),
        AssetError::Manifest(_)
    ));
    assert!(matches!(
        reject("on_load", "rm -rf".into()),
        AssetError::Manifest(_)
    ));
    assert!(matches!(
        reject("schema_version", 3.into()),
        AssetError::Unsupported(_)
    ));
    assert!(matches!(
        reject("min_app_version", "999.0.0".into()),
        AssetError::Unsupported(_)
    ));
    assert!(matches!(
        reject("spawn_points", serde_json::json!([])),
        AssetError::Manifest(_)
    ));
    for (key, value) in [("road", "9"), ("name", "")] {
        let mut manifest = full_manifest();
        manifest["spawn_points"][0][key] = value.into();
        let error = refused(&with_manifest(&manifest));
        assert!(matches!(error, AssetError::Manifest(_)), "{key}: {error}");
    }
    let mut manifest = full_manifest();
    manifest["spawn_points"][0]["s"] = 4000.0.into();
    assert!(matches!(
        refused(&with_manifest(&manifest)),
        AssetError::Manifest(_)
    ));
    let mut manifest = full_manifest();
    let point = manifest["spawn_points"][0].clone();
    manifest["spawn_points"] = serde_json::json!([point, point]);
    assert!(matches!(
        refused(&with_manifest(&manifest)),
        AssetError::Manifest(_)
    ));
    let mut manifest = full_manifest();
    manifest["bounds"]["max"][0] = 1.0.into();
    assert!(matches!(
        refused(&with_manifest(&manifest)),
        AssetError::Manifest(_)
    ));
}

#[test]
fn a_map_the_importer_refuses_makes_no_package() {
    let broken = Package::build(MANIFEST, "<OpenDRIVE>".into(), LICENSES.into(), &limits());
    assert!(matches!(broken, Err(AssetError::Map(_))));
}

#[test]
fn the_included_package_is_valid() {
    let included = sim_assets::included(&limits()).unwrap();
    let manifest = included[0].manifest();
    assert_eq!(manifest.id, "carsym-circuit");
    assert!((manifest.bounds.max[2] - 8.0).abs() < 0.05, "{manifest:?}");
    assert!(manifest.spawn_points.len() >= 3);
    let graph = included[0].graph();
    assert_eq!(graph.junctions().count(), 1);
    let surface = graph.surface(sim_map::SurfaceLimits::default()).unwrap();
    assert!(surface.unfilled_junctions.is_empty());
    // The loop closes: following lane -1 returns to where it started.
    let start = sim_map::LaneId::new("1", 0, -1);
    let mut lane = start.clone();
    for _ in 0..20 {
        let next = graph.successors(&lane).unwrap();
        // Straight through the junction rather than into the spur.
        lane = next
            .iter()
            .find(|id| id.road != "11")
            .unwrap_or_else(|| panic!("{lane} leads nowhere"))
            .clone();
        if lane == start {
            return;
        }
    }
    panic!("the loop does not close");
}

#[test]
fn device_names_of_windows_are_not_ids() {
    for id in ["con", "prn", "aux", "nul", "com1", "lpt9", "com0"] {
        let mut manifest = full_manifest();
        manifest["id"] = id.into();
        let error = refused(&with_manifest(&manifest));
        assert!(matches!(error, AssetError::Manifest(_)), "{id}: {error}");
    }
    // Only the exact names are devices.
    for id in ["console", "com10", "nul-1"] {
        let mut manifest = full_manifest();
        manifest["id"] = id.into();
        Package::read(&with_manifest(&manifest), &limits()).unwrap();
    }
}

/// The fixture manifest as schema 2 with the given barriers and obstacles.
fn furnished(
    barriers: serde_json::Value,
    obstacles: serde_json::Value,
) -> Result<Package, AssetError> {
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["schema_version"] = 2.into();
    manifest["barriers"] = barriers;
    manifest["obstacles"] = obstacles;
    build_with(&manifest.to_string())
}

#[test]
fn barriers_and_obstacles_follow_the_road() {
    let built = furnished(
        serde_json::json!([{"road": "1", "s_start": 0.0, "s_end": 10.0, "t": -6.0,
                            "height": 1.0, "width": 0.4}]),
        serde_json::json!([{"road": "1", "s": 5.0, "t": 6.0, "length": 1.0, "width": 2.0,
                            "height": 1.5}]),
    )
    .unwrap();
    let read = Package::read(&built.to_bytes(), &limits()).unwrap();
    let barriers = read.barriers();
    // Segments of at most 3 m that cover the 10 m without gaps.
    assert_eq!(barriers.len(), 4);
    let covered: f64 = barriers.iter().map(|b| 2.0 * b.half_extents[0]).sum();
    assert!(covered > 10.0 && covered < 10.6, "{covered}");
    assert!(
        barriers
            .iter()
            .all(|b| (b.half_extents[1] - 0.2).abs() < 1e-9)
    );
    let [obstacle] = read.obstacles() else {
        panic!("one obstacle");
    };
    assert_eq!(obstacle.half_extents, [0.5, 1.0, 0.75]);
}

#[test]
fn barriers_are_bounded_and_need_schema_2() {
    let barrier = |s_end: f64| {
        serde_json::json!([{"road": "1", "s_start": 0.0, "s_end": s_end, "t": -6.0,
                            "height": 1.0, "width": 0.4}])
    };
    let none = || serde_json::json!([]);
    let invalid = |result: Result<Package, AssetError>| {
        let error = result.unwrap_err();
        assert!(matches!(error, AssetError::Manifest(_)), "{error}");
    };
    invalid(furnished(barrier(1.0e6), none()));
    invalid(furnished(barrier(-1.0), none()));
    let mut unknown = barrier(5.0);
    unknown[0]["road"] = "99".into();
    invalid(furnished(unknown, none()));
    let mut flat = barrier(5.0);
    flat[0]["height"] = 0.0.into();
    invalid(furnished(flat, none()));
    // 200 copies of the whole road are more segments than a map may have.
    let mut many = Vec::new();
    for _ in 0..200 {
        many.push(barrier(40.0)[0].clone());
    }
    let error = furnished(many.into(), none()).unwrap_err();
    assert!(matches!(error, AssetError::Limit { .. }), "{error}");
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["barriers"] = barrier(5.0);
    invalid(build_with(&manifest.to_string()));
}
