//! The package: valid, reproducible, with spawn points on quiet driving lanes.

mod common;

use carla2carsymmap::{ConvertOptions, convert, spawn_points};
use common::{HILL, roadrunner_style, town05_path};
use sim_assets::{Package, PackageLimits};
use sim_map::LaneGraph;

const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn options() -> ConvertOptions {
    let mut options = ConvertOptions::new("town-test", "1.0.0", SHA);
    options.spawn_points = 8;
    options
}

#[test]
fn the_package_is_valid_carla_attributed_and_reproducible() {
    let xml = roadrunner_style(HILL);
    let a = convert(&xml, &options()).unwrap();
    let b = convert(&xml, &options()).unwrap();
    assert_eq!(a.package, b.package);
    let package = Package::read(&a.package, &PackageLimits::default()).unwrap();
    let manifest = package.manifest();
    assert_eq!(manifest.id, "town-test");
    assert!(manifest.license.contains("CC-BY-4.0") && manifest.license.contains("MIT"));
    assert!(manifest.attribution.contains("CARLA") && manifest.attribution.contains("CVC/UAB"));
    assert!(manifest.source_commit.contains(SHA));
    let licenses = package.licenses();
    assert!(licenses.contains("written authorization") && licenses.contains("CC-BY"));
}

#[test]
fn spawn_points_sit_on_long_linked_lanes_outside_junctions() {
    let graph = LaneGraph::from_xodr(HILL).unwrap();
    let points = spawn_points(&graph, 8).unwrap();
    assert!(!points.is_empty());
    assert_eq!(points, spawn_points(&graph, 8).unwrap(), "deterministic");
    for point in &points {
        let road = point["road"].as_str().unwrap();
        assert!(graph.road(road).unwrap().junction.is_none(), "{point}");
        let lane = sim_map::LaneId::new(
            road,
            point["section"].as_u64().unwrap() as u32,
            point["lane"].as_i64().unwrap() as i32,
        );
        let s = point["s"].as_f64().unwrap();
        let lane = graph.lane(&lane).expect("a lane of the map");
        assert!(
            s - lane.s_start >= 20.0 && lane.s_end - s >= 20.0,
            "{point}"
        );
    }
}

#[test]
fn a_map_without_a_quiet_lane_is_refused() {
    let tiny = r#"<OpenDRIVE><header revMajor="1" revMinor="4"/></OpenDRIVE>"#;
    assert!(convert(tiny, &options()).is_err());
}

/// The real file is kept out of git (`data/raw/`). Without it, say so.
#[test]
fn real_town05_packages_and_installs_if_present() {
    let path = town05_path();
    let Ok(xml) = std::fs::read_to_string(&path) else {
        eprintln!(
            "SKIPPED: {} is absent; run ci/fetch-carla-map.sh to run this check",
            path.display()
        );
        return;
    };
    let mut options = ConvertOptions::new("town05", "1.0.0", SHA);
    options.spawn_points = 16;
    let a = convert(&xml, &options).unwrap();
    assert_eq!(a.package, convert(&xml, &options).unwrap().package);
    let package = Package::read(&a.package, &PackageLimits::default()).unwrap();
    let spawns = &package.manifest().spawn_points;
    assert!(spawns.len() >= 8, "{} spawn points", spawns.len());
    eprintln!(
        "town05 package: {} bytes, {} spawn points",
        a.package.len(),
        spawns.len()
    );
}
