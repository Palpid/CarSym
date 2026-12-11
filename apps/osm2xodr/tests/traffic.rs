//! The converted maps must carry the traffic model: lane following, junction
//! reservation and synthetic signals, for thousands of ticks, without panics
//! and without vehicles that stop for good.

mod common;
#[path = "common/traffic_run.rs"]
mod traffic_run;

use common::{FIXTURE, eixample_path, lattice, synthetic_eixample};
use osm2xodr::{ImportOptions, convert};
use sim_map::LaneGraph;
use traffic_run::{TICKS, check, check_with, run};

fn graph_of(xml: &str) -> LaneGraph {
    graph_with(xml, &ImportOptions::default())
}

fn graph_with(xml: &str, options: &ImportOptions) -> LaneGraph {
    let converted = convert(xml, "t", "test", options).unwrap();
    let graph = LaneGraph::from_xodr(&converted.xodr).unwrap();
    graph.validate().unwrap();
    graph
}

#[test]
fn fixture_traffic_runs_without_signals() {
    check("fixture", &run(&graph_of(FIXTURE), 25, TICKS, false));
}

#[test]
fn fixture_traffic_runs_with_signals() {
    check("fixture+signals", &run(&graph_of(FIXTURE), 25, TICKS, true));
}

#[test]
fn synthetic_eixample_runs_with_traffic_and_signals() {
    let graph = graph_of(&synthetic_eixample());
    check("synthetic", &run(&graph, 60, TICKS, false));
    check("synthetic+signals", &run(&graph, 60, TICKS, true));
}

/// Twice the density: the queues are longer, but they still drain.
#[test]
fn synthetic_eixample_at_double_density_keeps_moving() {
    let graph = graph_of(&synthetic_eixample());
    check_with("synthetic x2", &run(&graph, 120, TICKS, false), 250.0);
    check_with(
        "synthetic x2+signals",
        &run(&graph, 120, TICKS, true),
        250.0,
    );
}

#[test]
fn the_same_seed_gives_the_same_traffic_state() {
    let graph = graph_of(&synthetic_eixample());
    let a = run(&graph, 60, 3_000, true);
    let b = run(&graph, 60, 3_000, true);
    assert_eq!(a.hash, b.hash);
}

/// The real extract is kept out of git (`data/raw/`). Without it, say so.
#[test]
fn real_eixample_extract_runs_if_present() {
    let path = eixample_path();
    let Ok(xml) = std::fs::read_to_string(&path) else {
        eprintln!(
            "SKIPPED: {} is absent; fetch it as docs/OSM_IMPORT.md says to run this check",
            path.display()
        );
        return;
    };
    // The same box the packaged map was cut with (`assets/maps/eixample`).
    let options = ImportOptions {
        clip: Some([41.3895, 2.1625, 41.3945, 2.1695]),
        ..ImportOptions::default()
    };
    let graph = graph_with(&xml, &options);
    let c = graph.connectivity();
    eprintln!(
        "eixample lane graph: {} lanes, largest component {} ({:.1} %), {:.1} % reach it, {:.1} % reachable from it, {} dead ends",
        c.lanes,
        c.largest_lanes,
        100.0 * c.largest_lanes as f64 / c.lanes as f64,
        100.0 * c.reaching_lanes as f64 / c.lanes as f64,
        100.0 * c.reachable_lanes as f64 / c.lanes as f64,
        c.dead_ends
    );
    check("eixample", &run(&graph, 150, TICKS, true));
}

const RESIDENTIAL: &str = "<tag k=\"highway\" v=\"residential\"/>";

/// Found with the OSM import of the Eixample (H2-10): where junctions are
/// closer than a vehicle is long, the roads between them are shorter than one.
/// A vehicle that stopped at the line of such a road could not get its rear out
/// of the junction behind it, kept it, and the junctions around locked in a
/// ring for good. Here a block of junctions 18 m apart sits in the middle of
/// the lattice.
#[test]
fn junctions_closer_than_a_vehicle_is_long_do_not_lock() {
    let core = 18.0;
    let offsets = [
        0.0,
        150.0,
        150.0 + core,
        150.0 + 2.0 * core,
        150.0 + 3.0 * core,
        300.0 + 3.0 * core,
    ];
    let graph = graph_of(&lattice(&offsets, RESIDENTIAL, false));
    check_with("tight block", &run(&graph, 40, TICKS, false), 60.0);
}

/// A lattice of two-way streets can be driven all around: its lane graph is
/// one strongly connected component.
#[test]
fn a_two_way_lattice_is_one_connected_core() {
    let offsets: Vec<f64> = (0..5).map(|i| 120.0 * f64::from(i)).collect();
    let graph = graph_of(&lattice(&offsets, RESIDENTIAL, false));
    let c = graph.connectivity();
    assert_eq!(c.largest_lanes, c.lanes, "{c:?}");
    assert_eq!(c.reaching_lanes, c.lanes);
    assert_eq!(c.dead_ends, 0);
}
