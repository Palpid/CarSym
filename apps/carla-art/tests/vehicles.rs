//! The vehicle package: its containment gates, its checks and the read-back to
//! OBJ. Every byte is synthetic; the real-data test prints SKIPPED without
//! `data/raw`.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use carla_art::container::{self, Source};
use carla_art::mesh::MeshLod;
use carla_art::meshpack;
use carla_art::vehicles::{check_local_path, check_package_name};
use carla_art::vverify::{check_vehicle_package, package_kind, vehicle_obj};
use carla_inventory::sha256_hex;
use common::mesh_source::tetra;
use sha2::{Digest, Sha256};

fn sha(data: &[u8]) -> String {
    sha256_hex(Sha256::digest(data))
}

const LICENCES: &str = "LOCAL USE ONLY. The trademarks are NOT covered here.\n";

type Edit = Box<dyn Fn(&mut serde_json::Value)>;

struct Parts {
    manifest_edit: Edit,
    vehicles_edit: Edit,
}

impl Parts {
    fn plain() -> Self {
        Parts {
            manifest_edit: Box::new(|_| {}),
            vehicles_edit: Box::new(|_| {}),
        }
    }
}

/// A two-wheeler: a body and two wheel meshes, one material, one texture.
fn package(parts: &Parts) -> Vec<u8> {
    let blob = meshpack::encode(&MeshLod::parse(&tetra()).unwrap()).unwrap();
    let png = common::png(2, 2, 7);
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for id in ["v0001", "v0002", "v0003"] {
        files.insert(format!("meshes/{id}.msh"), blob.bytes.clone());
    }
    files.insert("textures/t0001.png".into(), png);
    files.insert("LICENSES".into(), LICENCES.as_bytes().to_vec());
    let slots = serde_json::json!(["m0001", "m0001"]);
    let mesh = |id: &str| {
        serde_json::json!({"id": id, "file": format!("meshes/{id}.msh"), "vertices": blob.vertices,
            "triangles": blob.triangles, "bytes": blob.bytes.len(), "slots": slots})
    };
    let meshes = serde_json::json!({"schema_version": 4, "kind": "vehicles",
        "meshes": [mesh("v0001"), mesh("v0002"), mesh("v0003")]});
    let materials = serde_json::json!({"materials": [{"id": "m0001"}]});
    let mut vehicles = serde_json::json!({"schema_version": 4, "kind": "vehicles", "vehicles": [{
        "id": "test-bike", "wheel_count": 2, "body": "v0001",
        "wheels": [
            {"wheel": "F", "mesh": "v0002", "position": [0.7, 0.0, -0.3], "radius_m": 0.3, "width_m": 0.1, "steered": true},
            {"wheel": "R", "mesh": "v0003", "position": [-0.7, 0.0, -0.3], "radius_m": 0.3, "width_m": 0.1, "steered": false}],
        "size_m": [2.0, 0.8, 1.2], "catalogue_size_m": [2.0, 0.8, 1.2], "deviation_pct": [0.0, 0.0, 0.0],
        "flagged": false, "wheelbase_m": 1.4, "track_m": null}]});
    (parts.vehicles_edit)(&mut vehicles);
    files.insert(
        "vehicles.json".into(),
        serde_json::to_vec(&vehicles).unwrap(),
    );
    files.insert("meshes.json".into(), serde_json::to_vec(&meshes).unwrap());
    files.insert(
        "materials.json".into(),
        serde_json::to_vec(&materials).unwrap(),
    );
    let listed: Vec<_> = files
        .iter()
        .map(|(path, data)| serde_json::json!({"path": path, "bytes": data.len(), "sha256": sha(data)}))
        .collect();
    let mut manifest = serde_json::json!({
        "schema_version": 4, "format": "carsymart", "kind": "vehicles",
        "source": {"tarball_sha256": "0".repeat(64), "tarball_size": 1},
        "redistribution": "restricted", "ships_in_distribution": false,
        "third_party_content": "yes_trademarks", "licence_scope": "local_use_only",
        "counts": {"vehicles": 1, "materials": 1, "textures": 1, "meshes": 3,
            "vertices": 3 * blob.vertices, "triangles": 3 * blob.triangles, "mesh_bytes": 3 * blob.bytes.len()},
        "files": listed});
    (parts.manifest_edit)(&mut manifest);
    let sources: BTreeMap<String, Source> = files
        .into_iter()
        .map(|(k, v)| (k, Source::Bytes(v)))
        .collect();
    let mut out = Vec::new();
    container::write_to(&mut out, &sources, &serde_json::to_vec(&manifest).unwrap()).unwrap();
    out
}

#[test]
fn a_hand_built_package_verifies_and_reads_back() {
    let bytes = package(&Parts::plain());
    assert_eq!(package_kind(&bytes).as_deref(), Some("vehicles"));
    let verified = check_vehicle_package(&bytes).unwrap();
    assert_eq!(
        (verified.vehicles, verified.meshes, verified.textures),
        (1, 3, 1)
    );
    let obj = vehicle_obj(&bytes, "test-bike").unwrap();
    assert!(obj.contains("o test-bike_v0001") && obj.contains("o test-bike_v0003"));
    // Three meshes of four triangles, wheels moved to their pivot.
    assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), 12);
    assert!(vehicle_obj(&bytes, "nope").is_err());
}

#[test]
fn the_containment_fields_are_part_of_the_format() {
    for (field, value) in [
        ("ships_in_distribution", serde_json::json!(true)),
        ("redistribution", serde_json::json!("cleared")),
        ("third_party_content", serde_json::json!("none_in_package")),
        ("licence_scope", serde_json::json!("redistributable")),
    ] {
        let parts = Parts {
            manifest_edit: Box::new(move |m| m[field] = value.clone()),
            vehicles_edit: Box::new(|_| {}),
        };
        assert!(check_vehicle_package(&package(&parts)).is_err(), "{field}");
    }
}

#[test]
fn the_vehicle_gates_reject_bad_vehicles() {
    let edits: Vec<(&str, Edit)> = vec![
        (
            "one wheel",
            Box::new(|v| {
                v["vehicles"][0]["wheels"].as_array_mut().unwrap().pop();
            }),
        ),
        (
            "same role twice",
            Box::new(|v| v["vehicles"][0]["wheels"][1]["wheel"] = "F".into()),
        ),
        (
            "role of a car on a bike",
            Box::new(|v| v["vehicles"][0]["wheels"][1]["wheel"] = "RL".into()),
        ),
        (
            "unknown body",
            Box::new(|v| v["vehicles"][0]["body"] = "v9999".into()),
        ),
        (
            "body reused as wheel",
            Box::new(|v| v["vehicles"][0]["wheels"][0]["mesh"] = "v0001".into()),
        ),
        (
            "size far from the catalogue",
            Box::new(|v| {
                v["vehicles"][0]["size_m"] = serde_json::json!([4.0, 0.8, 1.2]);
                v["vehicles"][0]["deviation_pct"] = serde_json::json!([100.0, 0.0, 0.0]);
            }),
        ),
        (
            "deviation that does not match the sizes",
            Box::new(|v| {
                v["vehicles"][0]["deviation_pct"] = serde_json::json!([5.0, 0.0, 0.0]);
            }),
        ),
        (
            "a wheel pivot outside the vehicle",
            Box::new(|v| {
                v["vehicles"][0]["wheels"][0]["position"] = serde_json::json!([900.0, 0.0, 0.0]);
            }),
        ),
        (
            "a negative radius",
            Box::new(|v| v["vehicles"][0]["wheels"][0]["radius_m"] = (-1.0).into()),
        ),
    ];
    for (what, edit) in edits {
        let parts = Parts {
            manifest_edit: Box::new(|_| {}),
            vehicles_edit: edit,
        };
        // The hash of vehicles.json is computed after the edit, so only the gate can object.
        assert!(
            check_vehicle_package(&package(&parts)).is_err(),
            "{what} was accepted"
        );
    }
}

#[test]
fn damaged_packages_fail_cleanly() {
    let bytes = package(&Parts::plain());
    assert!(check_vehicle_package(&bytes[..bytes.len() / 2]).is_err());
    assert!(check_vehicle_package(&[]).is_err());
    assert!(check_vehicle_package(b"not a package").is_err());
    // Flipping any byte of any 97th position is detected or at least never panics.
    let mut detected = 0;
    let mut tried = 0;
    for at in (0..bytes.len()).step_by(97) {
        let mut copy = bytes.clone();
        copy[at] ^= 0x55;
        tried += 1;
        if check_vehicle_package(&copy).is_err() {
            detected += 1;
        }
    }
    // The padding of the container is not covered by any hash; everything else is.
    assert!(detected * 10 >= tried * 8, "{detected} of {tried}");
}

#[test]
fn a_map_package_is_not_a_vehicle_package() {
    assert_eq!(package_kind(b"garbage"), None);
    let bytes = package(&Parts::plain());
    // The map verifier refuses a vehicle package (schema 4 is not its schema).
    assert!(carla_art::verify::check_package(&bytes).is_err());
}

#[test]
fn local_paths_only() {
    assert!(check_local_path(Path::new("data/raw/carla-content/art/vehicles.carsymart")).is_ok());
    assert!(check_local_path(Path::new("/home/u/repo/data/raw/x/vehicles.carsymart")).is_ok());
    for bad in [
        "vehicles.carsymart",
        "dist/vehicles.carsymart",
        "apps/godot-project/vehicles.carsymart",
        "data/other/vehicles.carsymart",
        "data/raw/../../dist/vehicles.carsymart",
    ] {
        assert!(check_local_path(Path::new(bad)).is_err(), "{bad}");
    }
}

#[test]
fn the_package_name_must_match_the_ci_pattern() {
    assert!(check_package_name(Path::new("data/raw/a/vehicles.carsymart")).is_ok());
    assert!(check_package_name(Path::new("data/raw/a/vehicles-dev.carsymart")).is_ok());
    for bad in [
        "town05.carsymart",
        "vehicles.tar",
        "my-vehicles.carsymart",
        "vehicles",
    ] {
        assert!(check_package_name(Path::new(bad)).is_err(), "{bad}");
    }
}

fn run(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_carla-art"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn the_command_needs_the_explicit_flag_and_a_local_destination() {
    let dir = std::env::temp_dir().join("carla-art-vehicles-gate");
    let _ = std::fs::create_dir_all(&dir);
    let tar = dir.join("none.tar.gz");
    let (tar, out, mapping) = (
        tar.to_string_lossy().into_owned(),
        "data/raw/x/vehicles.carsymart".to_string(),
        "data/raw/x/m.json".to_string(),
    );
    // No flag.
    let (ok, err) = run(&[
        "extract-vehicles",
        &tar,
        "--out",
        &out,
        "--mapping",
        &mapping,
    ]);
    assert!(!ok && err.contains("--i-accept-local-only"), "{err}");
    // The flag, but a destination outside data/raw/.
    let (ok, err) = run(&[
        "extract-vehicles",
        &tar,
        "--i-accept-local-only",
        "--out",
        "dist/vehicles.carsymart",
        "--mapping",
        &mapping,
    ]);
    assert!(!ok && err.contains("data/raw"), "{err}");
    // The flag, a local destination, a name that is not vehicles*.carsymart.
    let (ok, err) = run(&[
        "extract-vehicles",
        &tar,
        "--i-accept-local-only",
        "--out",
        "data/raw/x/town.carsymart",
        "--mapping",
        &mapping,
    ]);
    assert!(!ok && err.contains("vehicles*.carsymart"), "{err}");
    // --help documents it.
    let output = Command::new(env!("CARGO_BIN_EXE_carla-art"))
        .arg("--help")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.contains("--i-accept-local-only") && text.contains("LOCAL USE ONLY"),
        "{text}"
    );
}

#[test]
fn the_real_package_verifies_when_it_exists() {
    // The newest local package of the current format, if any; packages from older builds of the
    // extractor are not expected to pass the current gates.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/carla-content/art");
    let path = ["vehicles-full-1.carsymart", "vehicles-dev-c.carsymart"]
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file());
    let Some(path) = path else {
        eprintln!("SKIPPED: no data/raw vehicle package");
        return;
    };
    match carla_art::verify_any(&path).unwrap() {
        carla_art::VerifiedPackage::Vehicles(v) => {
            assert!(v.vehicles > 0 && v.meshes >= 3 * v.vehicles)
        }
        other => panic!("not a vehicle package: {other:?}"),
    }
}

/// A package whose only export is a `SkeletalMesh` with `payload` after its (empty) properties.
fn skeletal_package(payload: &[u8]) -> Vec<u8> {
    let mut b = common::PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "SkeletalMesh");
    let mut data = common::terminated(&mut b, |p| p);
    data.extend_from_slice(payload);
    b.export(class, "Mesh", data);
    b.build()
}

fn read(bytes: &[u8]) -> Result<(), String> {
    let package = carla_art::uasset::Package::parse(bytes).map_err(|e| e.to_string())?;
    carla_art::skeletal::read_skeletal(&package, bytes)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[test]
fn damaged_skeletal_meshes_are_typed_errors_and_never_panic_or_allocate_wildly() {
    // Empty, tiny and hostile payloads: counts of 2^32-1 where a count is expected.
    let mut payloads: Vec<Vec<u8>> = vec![Vec::new(), vec![0; 5], vec![0xff; 400], vec![0; 4096]];
    // A valid-looking prefix (6 bytes, bounds) followed by huge counts.
    let mut hostile = vec![0u8; 6 + 28];
    hostile.extend_from_slice(&u32::MAX.to_le_bytes());
    hostile.extend(std::iter::repeat_n(0x7f, 200));
    payloads.push(hostile);
    // Deterministic pseudo-random bytes (xorshift), many lengths.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for len in [8usize, 40, 100, 600, 3000] {
        for _ in 0..20 {
            payloads.push(
                (0..len)
                    .map(|_| {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        (state >> 24) as u8
                    })
                    .collect(),
            );
        }
    }
    for payload in &payloads {
        assert!(
            read(&skeletal_package(payload)).is_err(),
            "{} bytes accepted",
            payload.len()
        );
    }
    // Truncating a package at every length is also an error (or at least no panic).
    let whole = skeletal_package(&vec![0u8; 300]);
    for len in (0..whole.len()).step_by(7) {
        let _ = read(&whole[..len]);
    }
}

#[test]
fn a_static_mesh_package_is_not_a_skeletal_mesh() {
    let mut b = common::PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "StaticMesh");
    let data = common::terminated(&mut b, |p| p);
    b.export(class, "Mesh", data);
    let bytes = b.build();
    let package = carla_art::uasset::Package::parse(&bytes).unwrap();
    assert!(!carla_art::skeletal::is_skeletal(&package));
    assert!(carla_art::skeletal::read_skeletal(&package, &bytes).is_err());
}
