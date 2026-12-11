//! Construction of lanes and junctions, determinism, loading, bounded input.
//! These tests were written after the importer: the first run of each already
//! had the expected output, so none of them was observed failing first. The
//! mutations that make them bite are listed in `docs/TEST_REPORT.md`.

mod common;

use common::{FIXTURE, synthetic_eixample};
use osm2xodr::{ImportError, ImportOptions, convert};
use sim_map::{DrivingDirection, LaneGraph, LaneId};

fn fixture() -> osm2xodr::Converted {
    convert(FIXTURE, "fixture", "test", &ImportOptions::default()).unwrap()
}

fn graph(xodr: &str) -> LaneGraph {
    let graph = LaneGraph::from_xodr(xodr).unwrap();
    graph.validate().unwrap();
    graph
}

#[test]
fn counts_of_the_two_by_two_fixture() {
    let converted = fixture();
    let stats = &converted.network.stats;
    // Six ways are roads; the footway, the driveway and the building are not.
    assert_eq!((stats.ways_used, stats.ways_skipped), (6, 3));
    // 13 pieces between junction nodes, 9 junctions (the dead-end spur has none).
    assert_eq!((stats.streets, stats.junctions), (13, 9));
    assert_eq!(
        (
            stats.segments_dropped,
            stats.movements_skipped,
            stats.promoted_corners
        ),
        (0, 0, 0)
    );
    assert_eq!(stats.connectors, 36);
}

#[test]
fn the_output_states_its_frame_and_flat_elevation() {
    let xodr = fixture().xodr;
    assert!(xodr.contains("local tangent plane at lat 41.39170 lon 2.16565"));
    assert!(xodr.contains("X east, Y north, Z up, metres"));
    assert!(xodr.contains("flat, z = 0"));
    assert!(!xodr.contains("elevationProfile>"));
}

#[test]
fn the_fixture_loads_in_sim_map_and_every_road_is_reachable() {
    let converted = fixture();
    let graph = graph(&converted.xodr);
    assert_eq!(graph.junctions().count(), 9);
    assert!(
        graph
            .header()
            .geo_reference
            .as_deref()
            .unwrap()
            .contains("+proj=aeqd")
    );
    // Every connecting lane has exactly one predecessor and one successor.
    let mut connecting = 0;
    for road in graph.roads().filter(|r| r.junction.is_some()) {
        let lane = LaneId::new(&road.id, 0, -1);
        assert_eq!(graph.predecessors(&lane).unwrap().len(), 1, "{lane}");
        assert_eq!(graph.successors(&lane).unwrap().len(), 1, "{lane}");
        connecting += 1;
    }
    assert_eq!(connecting, 36);
}

/// The central crossing of the fixture has two one-way streets (one entering
/// from the west heading east, one entering from the north heading south):
/// each can go straight on and turn once, and nothing else.
#[test]
fn one_way_crossing_has_straight_and_turn_movements() {
    let converted = fixture();
    let graph = graph(&converted.xodr);
    // The junction with exactly four connecting roads, each of them one lane.
    let crossing = graph
        .junctions()
        .find(|j| j.connections.len() == 4)
        .unwrap();
    let mut movements = Vec::new();
    for c in &crossing.connections {
        let from = LaneId::new(&c.incoming_road, 0, c.lane_links[0].0);
        let via = LaneId::new(&c.connecting_road, 0, -1);
        let to = graph.successors(&via).unwrap()[0].clone();
        let (a, b) = (
            graph
                .sample(&from, graph.lane(&from).unwrap().s_end)
                .unwrap()
                .pose
                .yaw,
            graph
                .sample(&to, graph.lane(&to).unwrap().s_start)
                .unwrap()
                .pose
                .yaw,
        );
        let turn =
            (b - a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        movements.push((turn.to_degrees() / 10.0).round() as i32 * 10);
    }
    movements.sort_unstable();
    // Two arms in, each straight on (0 degrees) or turning 90: right (-90) from
    // the western one, left (+90) from the northern one.
    assert_eq!(movements, [-90, 0, 0, 90]);
}

#[test]
fn lane_counts_directions_and_widths() {
    let converted = fixture();
    let graph = graph(&converted.xodr);
    let name = |n: &str| {
        graph
            .roads()
            .filter(|r| r.name == n)
            .map(|r| r.id.clone())
            .collect::<Vec<_>>()
    };
    // `lanes=4` two-way secondary: two lanes each way, 3.5 m wide.
    for id in name("Avinguda 1") {
        let lanes: Vec<i32> = graph
            .lanes()
            .filter(|l| l.id.road == id)
            .map(|l| l.id.lane)
            .collect();
        assert_eq!(lanes, [-2, -1, 1, 2], "road {id}");
    }
    // One-way streets drive along s only; `oneway=-1` was reversed to do so.
    for id in name("Carrer B") {
        let lanes: Vec<_> = graph.lanes().filter(|l| l.id.road == id).collect();
        assert_eq!(lanes.len(), 1);
        assert_eq!(lanes[0].direction, DrivingDirection::Forward);
        assert_eq!(lanes[0].id.lane, -1);
    }
    let width = graph
        .sample(&LaneId::new(&name("Carrer A")[0], 0, -1), 10.0)
        .unwrap()
        .width;
    assert!((width - 3.0).abs() < 1e-9);
}

#[test]
fn the_reversed_oneway_runs_against_its_node_order() {
    // Way 104 lists 12, 22, 32 (south to north) with `oneway=-1`: traffic goes
    // north to south, so the road's start is the northern end.
    let converted = fixture();
    let graph = graph(&converted.xodr);
    let unnamed: Vec<_> = graph.roads().filter(|r| r.name == "Carrer R").collect();
    assert_eq!(unnamed.len(), 2);
    let first = graph.road_point(&unnamed[0].id, 0.0, 0.0).unwrap();
    let last = graph
        .road_point(&unnamed[0].id, unnamed[0].length, 0.0)
        .unwrap();
    assert!(
        first.y > last.y,
        "starts at y = {} and ends at {}",
        first.y,
        last.y
    );
}

#[test]
fn same_input_gives_identical_bytes() {
    let a = fixture();
    let b = fixture();
    assert_eq!(a.xodr, b.xodr);
    let big = synthetic_eixample();
    let one = convert(&big, "x", "s", &ImportOptions::default()).unwrap();
    let two = convert(&big, "x", "s", &ImportOptions::default()).unwrap();
    assert_eq!(one.xodr, two.xodr);
    // The package is a pure function of the map too.
    let options = osm2xodr::pack::PackOptions {
        id: "synthetic".into(),
        version: "1.0.0".into(),
        license: "MIT".into(),
        attribution: "CarSym project".into(),
        source: "synthetic test grid".into(),
        licenses: "MIT".into(),
        spawn_points: 8,
    };
    let p1 = osm2xodr::pack::pack(&one.network, one.xodr, &options).unwrap();
    let p2 = osm2xodr::pack::pack(&two.network, two.xodr, &options).unwrap();
    assert_eq!(p1, p2);
}

#[test]
fn the_package_round_trips_through_sim_assets() {
    let big = synthetic_eixample();
    let converted = convert(&big, "x", "s", &ImportOptions::default()).unwrap();
    let options = osm2xodr::pack::PackOptions {
        id: "synthetic-eixample".into(),
        version: "1.0.0".into(),
        license: "MIT".into(),
        attribution: "CarSym project".into(),
        source: "synthetic test grid".into(),
        licenses: "MIT".into(),
        spawn_points: 8,
    };
    let bytes = osm2xodr::pack::pack(&converted.network, converted.xodr.clone(), &options).unwrap();
    let package = sim_assets::Package::read(&bytes, &sim_assets::PackageLimits::default()).unwrap();
    assert_eq!(package.manifest().schema_version, 2);
    assert_eq!(package.manifest().spawn_points.len(), 8);
    assert_eq!(package.xodr(), converted.xodr);
}

#[test]
fn the_bounding_box_clips_the_ways() {
    let all = fixture();
    // Keep the first row only (latitude below the second row).
    let options = ImportOptions {
        clip: Some([41.3900, 2.1600, 41.39125, 2.1700]),
        ..ImportOptions::default()
    };
    let clipped = convert(FIXTURE, "c", "t", &options).unwrap();
    assert!(clipped.network.stats.streets < all.network.stats.streets);
    graph(&clipped.xodr);
}

#[test]
fn rejects_what_is_not_an_extract() {
    let options = ImportOptions::default();
    let check = |xml: &str| convert(xml, "n", "s", &options).unwrap_err();
    assert!(matches!(check("not xml"), ImportError::Xml(_)));
    assert!(matches!(check("<other/>"), ImportError::NotOsm));
    assert!(matches!(check("<osm/>"), ImportError::NoRoads));
    // DTDs, and the entity expansion that comes with them, are refused.
    let bomb = "<?xml version=\"1.0\"?><!DOCTYPE osm [<!ENTITY a \"aaaa\">]><osm>&a;</osm>";
    assert!(matches!(check(bomb), ImportError::Xml(_)));
    // Bad numbers and coordinates.
    for node in [
        "<node id=\"1\" lat=\"nan\" lon=\"2\"/>",
        "<node id=\"1\" lat=\"95\" lon=\"2\"/>",
        "<node id=\"1\" lat=\"41\"/>",
        "<node id=\"x\" lat=\"41\" lon=\"2\"/>",
    ] {
        assert!(
            matches!(
                check(&format!("<osm>{node}</osm>")),
                ImportError::Invalid(_)
            ),
            "{node}"
        );
    }
    let duplicate =
        "<osm><node id=\"1\" lat=\"41\" lon=\"2\"/><node id=\"1\" lat=\"41\" lon=\"2\"/></osm>";
    assert!(matches!(check(duplicate), ImportError::Invalid(_)));
}

#[test]
fn input_sizes_are_bounded() {
    let mut options = ImportOptions::default();
    options.limits.max_bytes = 1000;
    assert!(matches!(
        convert(&" ".repeat(1001), "n", "s", &options),
        Err(ImportError::TooLarge { what: "byte", .. })
    ));
    let mut options = ImportOptions::default();
    options.limits.max_nodes = 3;
    assert!(matches!(
        convert(FIXTURE, "n", "s", &options),
        Err(ImportError::TooLarge { what: "node", .. })
    ));
    let mut options = ImportOptions::default();
    options.limits.max_ways = 2;
    assert!(matches!(
        convert(FIXTURE, "n", "s", &options),
        Err(ImportError::TooLarge { what: "way", .. })
    ));
    let mut options = ImportOptions::default();
    options.limits.max_nodes_per_way = 2;
    assert!(matches!(
        convert(FIXTURE, "n", "s", &options),
        Err(ImportError::TooLarge {
            what: "node of one way",
            ..
        })
    ));
    let mut options = ImportOptions::default();
    options.limits.max_xml_nodes = 20;
    assert!(matches!(
        convert(FIXTURE, "n", "s", &options),
        Err(ImportError::TooLarge {
            what: "XML node",
            ..
        })
    ));
}

/// A coordinate far from the rest would make a continental map.
#[test]
fn rejects_an_extent_beyond_the_limit() {
    let xml = "<osm><node id=\"1\" lat=\"41.0\" lon=\"2.0\"/><node id=\"2\" lat=\"42.5\" lon=\"2.0\"/>\
               <way id=\"1\"><nd ref=\"1\"/><nd ref=\"2\"/><tag k=\"highway\" v=\"residential\"/></way></osm>";
    let options = ImportOptions {
        origin: Some((41.0, 2.0)),
        ..ImportOptions::default()
    };
    assert!(matches!(
        convert(xml, "n", "s", &options),
        Err(ImportError::TooLarge { .. })
    ));
}

/// Hostile geometry: ways that double back, repeat nodes, reference missing
/// nodes or loop on themselves must produce a map or an error, never a panic.
#[test]
fn degenerate_ways_do_not_panic() {
    let nodes = "<node id=\"1\" lat=\"41.3900\" lon=\"2.1600\"/>\
                 <node id=\"2\" lat=\"41.3900\" lon=\"2.1610\"/>\
                 <node id=\"3\" lat=\"41.39001\" lon=\"2.1610\"/>\
                 <node id=\"4\" lat=\"41.3900\" lon=\"2.16001\"/>";
    for refs in [
        "1,2,1,2,1", // back and forth
        "1,1,1",     // repeated node
        "1,2,3,4,1", // tiny loop
        "1,999,2",   // missing node
        "1,2,3",     // hairpin of 10 m legs
        "2,1,4,2",   // closed triangle
    ] {
        let nd: String = refs
            .split(',')
            .map(|r| format!("<nd ref=\"{r}\"/>"))
            .collect();
        let xml =
            format!("<osm>{nodes}<way id=\"1\">{nd}<tag k=\"highway\" v=\"primary\"/></way></osm>");
        match convert(&xml, "n", "s", &ImportOptions::default()) {
            Ok(c) => {
                graph(&c.xodr);
            }
            Err(error) => assert!(matches!(error, ImportError::NoRoads), "{refs}: {error}"),
        }
    }
}
