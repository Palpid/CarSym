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

/// The hill fixture with a controlled traffic light, a reference, a controller
/// and an object on its first road.
fn hill_with_signals() -> String {
    let signals = r#"<signals>
        <signal name="Unreal_Brand_Light" id="7" s="5" t="3" zOffset="2" hOffset="3.1" orientation="+" dynamic="yes" country="OpenDRIVE" type="1000001" subtype="-1" value="-1" text="Acme"><userData><vectorSignal signalId="{guid-1}"/></userData></signal>
        <signalReference id="7" s="2" t="0" orientation="+"><userData><vectorSignal turnRelation="Left" gateId="{guid-2}"/></userData></signalReference>
      </signals>
      <objects><object id="9" name="SimpleCrosswalk" s="6" t="0" hdg="1.5" type="crosswalk" length="2" width="3"/></objects>"#;
    let end = HILL.find("</road>").expect("a road");
    let mut out = HILL.to_string();
    out.insert_str(end, signals);
    out.replace(
        "</OpenDRIVE>",
        r#"<controller name="Brand_ctrl" id="1" sequence="0"><control signalId="7"/></controller></OpenDRIVE>"#,
    )
}

#[test]
fn signals_and_objects_travel_as_neutral_data_and_the_package_is_reproducible() {
    let xml = hill_with_signals();
    let a = convert(&xml, &options()).unwrap();
    assert_eq!(a.package, convert(&xml, &options()).unwrap().package);
    let package = Package::read(&a.package, &PackageLimits::default()).unwrap();
    let objects = package.map_objects().expect("the package has objects");
    assert_eq!(
        (
            objects.signals.len(),
            objects.signal_references.len(),
            objects.controllers.len(),
            objects.objects.len()
        ),
        (1, 1, 1, 1)
    );
    assert!(
        package
            .manifest()
            .files
            .iter()
            .any(|f| f.path == "map.objects.json")
    );
    // The package is plain text inside: no authoring string is anywhere in it,
    // neither in the objects file nor in the minified map.
    let text = String::from_utf8_lossy(&a.package);
    for leak in [
        "Unreal_Brand_Light",
        "Acme",
        "guid-1",
        "guid-2",
        "SimpleCrosswalk",
        "Brand_ctrl",
        "userData",
    ] {
        assert!(!text.contains(leak), "{leak} is in the package");
    }
    assert_eq!(
        objects.signal_references[0].turn,
        Some(sim_map::TurnRelation::Left)
    );
}

#[test]
fn a_map_without_signals_or_with_the_switch_off_has_no_objects_entry() {
    let a = convert(HILL, &options()).unwrap();
    let package = Package::read(&a.package, &PackageLimits::default()).unwrap();
    assert!(package.map_objects().is_none());
    assert_eq!(package.manifest().files.len(), 2);
    let mut off = options();
    off.objects = false;
    let b = convert(&hill_with_signals(), &off).unwrap();
    assert!(
        Package::read(&b.package, &PackageLimits::default())
            .unwrap()
            .map_objects()
            .is_none()
    );
}

#[test]
fn hostile_signals_make_the_conversion_fail_without_panicking() {
    let xml = hill_with_signals().replace(r#"type="1000001""#, r#"type="../../etc""#);
    assert!(convert(&xml, &options()).is_err());
}

/// The real file is kept out of git (`data/raw/`). Without it, say so.
#[test]
fn real_town05_objects_are_extracted_if_present() {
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
    let found = package
        .map_objects()
        .expect("Town05 has signals and objects");
    eprintln!(
        "town05 objects: {} signals ({} traffic lights, {} dynamic), {} references, {} controllers, {} objects",
        found.signals.len(),
        found
            .signals
            .iter()
            .filter(|s| s.kind == sim_map::SignalKind::TrafficLight)
            .count(),
        found.signals.iter().filter(|s| s.dynamic).count(),
        found.signal_references.len(),
        found.controllers.len(),
        found.objects.len()
    );
    assert_eq!(
        (
            found.signals.len(),
            found.signal_references.len(),
            found.controllers.len(),
            found.objects.len()
        ),
        (59, 211, 53, 138)
    );
    let json = serde_json::to_string(found).unwrap();
    let text = String::from_utf8_lossy(&a.package);
    for name in [
        "Sign_Stop",
        "Signal_3Light",
        "SimpleCrosswalk",
        "Stencil",
        "SignPost",
        "vectorSignal",
        "vectorLane",
        "userData",
    ] {
        assert!(!json.contains(name), "{name} leaked into the objects");
        assert!(!text.contains(name), "{name} is in the package");
    }
}
