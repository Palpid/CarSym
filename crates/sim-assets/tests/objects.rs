//! The optional `map.objects.json`: signals and objects as neutral data.

use sim_assets::{AssetError, OBJECTS_FILE, Package, PackageLimits};
use sim_map::{
    Facing, MapObjects, MapSignal, OBJECTS_FORMAT, ObjectKind, RoadObject, SignalController,
    SignalKind, SignalReference,
};

const MANIFEST: &str = include_str!("../../../tests/fixtures/packages/hill/manifest.json");
const XODR: &str = include_str!("../../../tests/fixtures/packages/hill/map.xodr");
const LICENSES: &str = include_str!("../../../tests/fixtures/packages/hill/LICENSES");

fn limits() -> PackageLimits {
    PackageLimits::default()
}

fn plain() -> Package {
    Package::build(MANIFEST, XODR.into(), LICENSES.into(), &limits()).unwrap()
}

/// A road of the fixture and its length.
fn road() -> (String, f64) {
    let plain = plain();
    let road = plain.graph().roads().next().unwrap();
    (road.id.clone(), road.length)
}

fn objects() -> MapObjects {
    let (road, length) = road();
    let signal = |n: u32, kind, dynamic| MapSignal {
        id: format!("sg{n}"),
        source_id: Some(100 + u64::from(n)),
        road: road.clone(),
        s: length / 2.0,
        t: -3.0,
        z_offset: 2.0,
        heading: 0.0,
        facing: Facing::Forward,
        dynamic,
        kind,
        signal_type: "1000001".into(),
        subtype: "-1".into(),
        country: "OpenDRIVE".into(),
        value: None,
    };
    MapObjects {
        format: OBJECTS_FORMAT,
        signals: vec![
            signal(0, SignalKind::TrafficLight, true),
            signal(1, SignalKind::Stop, false),
        ],
        signal_references: vec![SignalReference {
            signal: "sg0".into(),
            road: road.clone(),
            s: 1.0,
            t: 0.0,
            facing: Facing::Both,
            turn: None,
        }],
        controllers: vec![SignalController {
            id: "ct0".into(),
            source_id: None,
            sequence: 1,
            signals: vec!["sg0".into()],
        }],
        objects: vec![RoadObject {
            id: "ob0".into(),
            source_id: None,
            road,
            s: 2.0,
            t: 1.0,
            z_offset: 0.0,
            heading: 0.5,
            facing: Facing::Backward,
            kind: ObjectKind::Crosswalk,
            length: 3.0,
            width: 2.0,
            height: None,
            radius: None,
        }],
    }
}

fn with(objects: &MapObjects) -> Result<Package, AssetError> {
    Package::build_with_objects(
        MANIFEST,
        XODR.into(),
        LICENSES.into(),
        Some(objects),
        &limits(),
    )
}

#[test]
fn a_package_with_objects_round_trips_byte_for_byte() {
    let built = with(&objects()).unwrap();
    let bytes = built.to_bytes();
    assert_eq!(bytes, with(&objects()).unwrap().to_bytes(), "reproducible");
    let read = Package::read(&bytes, &limits()).unwrap();
    assert_eq!(read.map_objects(), Some(&objects()));
    assert_eq!(read.graph().map_objects(), Some(&objects()));
    assert_eq!(read.to_bytes(), bytes);
    let files: Vec<_> = read
        .manifest()
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(files, ["map.xodr", "LICENSES", OBJECTS_FILE]);
    assert_eq!(
        read.manifest().schema_version,
        built.manifest().schema_version
    );
}

#[test]
fn a_package_without_objects_is_exactly_what_it_was() {
    let bytes = plain().to_bytes();
    let empty = Package::build_with_objects(
        MANIFEST,
        XODR.into(),
        LICENSES.into(),
        Some(&MapObjects {
            format: OBJECTS_FORMAT,
            ..MapObjects::default()
        }),
        &limits(),
    )
    .unwrap();
    assert_eq!(empty.to_bytes(), bytes, "an empty set adds no entry");
    let read = Package::read(&bytes, &limits()).unwrap();
    assert!(read.map_objects().is_none());
    assert_eq!(read.manifest().files.len(), 2);
}

fn entry(name: &str, data: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].copy_from_slice(b"        ");
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut out = header.to_vec();
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}

fn archive(manifest: &serde_json::Value, objects: Option<&[u8]>) -> Vec<u8> {
    let mut out = [
        entry("manifest.json", manifest.to_string().as_bytes()),
        entry("map.xodr", XODR.as_bytes()),
        entry("LICENSES", LICENSES.as_bytes()),
    ]
    .concat();
    if let Some(objects) = objects {
        out.extend(entry(OBJECTS_FILE, objects));
    }
    out.resize(out.len() + 1024, 0);
    out
}

fn hashed(manifest: &serde_json::Value, objects: Option<&[u8]>) -> serde_json::Value {
    use sha2::{Digest, Sha256};
    let mut manifest = manifest.clone();
    let entry = |path: &str, data: &[u8]| {
        let sha: String = Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        serde_json::json!({"path": path, "bytes": data.len(), "sha256": sha})
    };
    let mut files = vec![
        entry("map.xodr", XODR.as_bytes()),
        entry("LICENSES", LICENSES.as_bytes()),
    ];
    files.extend(objects.map(|data| entry(OBJECTS_FILE, data)));
    manifest["files"] = files.into();
    manifest
}

fn base_manifest() -> serde_json::Value {
    serde_json::to_value(plain().manifest()).unwrap()
}

fn refused(bytes: &[u8]) -> AssetError {
    match Package::read(bytes, &limits()) {
        Ok(_) => panic!("the package was accepted"),
        Err(error) => error,
    }
}

#[test]
fn the_entry_and_the_manifest_must_agree() {
    let json = serde_json::to_vec_pretty(&objects()).unwrap();
    // Accepted when declared with the right hash.
    let ok = archive(&hashed(&base_manifest(), Some(&json)), Some(&json));
    assert!(Package::read(&ok, &limits()).is_ok());
    // An entry the manifest does not list.
    let undeclared = archive(&hashed(&base_manifest(), None), Some(&json));
    assert!(matches!(refused(&undeclared), AssetError::Manifest(_)));
    // A declared entry that is not there.
    let missing = archive(&hashed(&base_manifest(), Some(&json)), None);
    assert!(matches!(refused(&missing), AssetError::Manifest(_)));
    // A changed byte.
    let mut tampered = json.clone();
    tampered.push(b' ');
    let wrong = archive(&hashed(&base_manifest(), Some(&json)), Some(&tampered));
    assert!(matches!(refused(&wrong), AssetError::Hash { .. }));
}

#[test]
fn the_objects_are_checked_against_the_map_and_the_limits() {
    let bad = |change: &dyn Fn(&mut MapObjects)| {
        let mut objects = objects();
        change(&mut objects);
        let json = serde_json::to_vec_pretty(&objects).unwrap();
        archive(&hashed(&base_manifest(), Some(&json)), Some(&json))
    };
    for bytes in [
        bad(&|o| o.signals[0].road = "nowhere".into()),
        bad(&|o| o.objects[0].s = 1e6),
        bad(&|o| o.signal_references[0].signal = "sg7".into()),
        bad(&|o| o.signals[0].subtype = "Some Brand Name".into()),
    ] {
        assert!(
            matches!(refused(&bytes), AssetError::Map(_)),
            "must be a map error"
        );
    }
    // Not JSON of the right shape, with an extra field, or not UTF-8.
    for junk in [&b"not json"[..], br#"{"format":1,"signals":[],"signal_references":[],"controllers":[],"objects":[],"names":["x"]}"#, &[0xff, 0xfe][..]] {
        let bytes = archive(&hashed(&base_manifest(), Some(junk)), Some(junk));
        assert!(matches!(
            refused(&bytes),
            AssetError::Manifest(_) | AssetError::Entry { .. }
        ));
    }
    let small = PackageLimits {
        max_objects_bytes: 100,
        ..limits()
    };
    assert!(matches!(
        with_limits(&small),
        AssetError::Limit {
            what: "bytes in map.objects.json",
            limit: 100
        }
    ));
}

fn with_limits(small: &PackageLimits) -> AssetError {
    let built = with(&objects()).unwrap().to_bytes();
    match Package::read(&built, small) {
        Ok(_) => panic!("accepted"),
        Err(error) => error,
    }
}

#[test]
fn counts_over_the_limits_are_refused() {
    let mut small = limits();
    small.objects.max_objects = 0;
    let built = with(&objects()).unwrap().to_bytes();
    assert!(matches!(
        Package::read(&built, &small),
        Err(AssetError::Map(sim_map::MapError::TooLarge {
            what: "objects",
            limit: 0
        }))
    ));
}
