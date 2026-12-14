//! The reader against the real local package. It prints SKIPPED when the file
//! is not there (it is never in the repository), and reads the numbers back
//! from the package itself, so no CARLA byte or name is written here.

use std::fs::File;
use std::path::PathBuf;
use std::time::Instant;

use godot_bridge::art::container::Limits;
use godot_bridge::art::package::{Package, Selection};

fn path() -> Option<PathBuf> {
    let from_env = std::env::var_os("CARSYM_ART_PACKAGE").map(PathBuf::from);
    let default = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/raw/carla-content/art/town05.carsymart");
    from_env.or(Some(default)).filter(|p| p.is_file())
}

#[test]
fn the_real_package_opens_decodes_and_groups() {
    let Some(path) = path() else {
        println!("SKIPPED: no art package (data/raw/carla-content/art/town05.carsymart)");
        return;
    };
    let started = Instant::now();
    let mut package = Package::open(File::open(&path).unwrap(), Limits::default()).unwrap();
    let opened = started.elapsed();
    assert_eq!(package.map(), "town05");
    assert_eq!(package.redistribution(), "pending_verification");
    assert!(!package.placements.is_empty());

    let started = Instant::now();
    let ids: Vec<String> = package.meshes.iter().map(|m| m.id.clone()).collect();
    let (mut vertices, mut triangles) = (0usize, 0usize);
    let mut per_mesh = Vec::with_capacity(ids.len());
    for id in &ids {
        let blob = package.mesh(id).unwrap();
        per_mesh.push(blob.indices.len() / 3);
        for surface in blob.surfaces(false) {
            vertices += surface.positions.len();
            triangles += surface.indices.len() / 3;
        }
    }
    let decoded = started.elapsed();

    let started = Instant::now();
    let selection = Selection {
        center: [0.0, 0.0],
        radius: None,
        cell: 128.0,
    };
    let groups = package.groups(&selection);
    let grouped = started.elapsed();
    let instances: usize = groups.iter().map(|g| g.count()).sum();
    let instanced_triangles: usize = package.placements.iter().map(|p| per_mesh[p.mesh]).sum();
    assert_eq!(instances, package.placements.len());
    assert!(instanced_triangles > 0);
    println!(
        "art package: opened in {opened:?} ({} entries of tables), {} meshes decoded in {decoded:?} \
         ({vertices} vertices, {triangles} triangles, {instanced_triangles} when instanced), {} placements in {} groups in {grouped:?}",
        package.meshes.len() + package.textures.len(),
        ids.len(),
        instances,
        groups.len(),
    );
    for texture in package.textures.iter().take(3) {
        assert!(package.texture_entry(&texture.id).unwrap().size > 8);
    }
}

/// The local vehicle package: the environment variable, then `vehicles.carsymart`, then the
/// largest `vehicles*.carsymart` next to the map packages.
fn vehicles_path() -> Option<PathBuf> {
    if let Some(given) = std::env::var_os("CARSYM_VEHICLE_ART_PACKAGE") {
        return Some(PathBuf::from(given)).filter(|p| p.is_file());
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/carla-content/art");
    let exact = dir.join("vehicles.carsymart");
    if exact.is_file() {
        return Some(exact);
    }
    std::fs::read_dir(&dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "carsymart")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("vehicles") && !n.contains("dev"))
        })
        .max_by_key(|p| std::fs::metadata(p).map_or(0, |m| m.len()))
}

#[test]
fn the_real_vehicle_package_opens_and_every_part_decodes() {
    let Some(path) = vehicles_path() else {
        println!("SKIPPED: no vehicle package (data/raw/carla-content/art/vehicles.carsymart)");
        return;
    };
    let started = Instant::now();
    let mut package = Package::open(File::open(&path).unwrap(), Limits::default()).unwrap();
    let opened = started.elapsed();
    assert_eq!(package.kind().name(), "vehicles");
    assert_eq!(package.redistribution(), "restricted");
    assert!(package.placements.is_empty());
    assert!(!package.vehicles.is_empty());
    let started = Instant::now();
    let vehicles = package.vehicles.clone();
    let mut triangles = 0;
    for vehicle in &vehicles {
        let mut parts = vec![vehicle.body.clone()];
        parts.extend(vehicle.wheels.iter().map(|w| w.mesh.clone()));
        for id in parts {
            let blob = package.mesh(&id).unwrap();
            triangles += blob.indices.len() / 3;
            for surface in blob.surfaces(false) {
                assert!(!surface.positions.is_empty());
            }
        }
    }
    println!(
        "vehicle package: opened in {opened:?}, {} vehicles ({triangles} triangles) decoded in {:?}",
        vehicles.len(),
        started.elapsed()
    );
}
