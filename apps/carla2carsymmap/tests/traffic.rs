//! Town05 must carry the traffic model: lane following, junction reservation
//! and signals (synthetic, then taken from the map's controllers), for thousands of ticks, without vehicles that stop for
//! good. The run and its criteria are the ones of the OSM maps
//! (`osm2xodr/tests/common/traffic_run.rs`).

mod common;
#[path = "../../osm2xodr/tests/common/traffic_run.rs"]
mod traffic_run;

use carla2carsymmap::minify;
use common::town05_path;
use sim_map::{ImportLimits, LaneGraph, ObjectLimits, read_objects};
use sim_traffic::{PlanSource, SignalConfig, Traffic, TrafficConfig};
use traffic_run::{TICKS, check, run};

/// The real file is kept out of git (`data/raw/`). Without it, say so.
#[test]
fn real_town05_runs_with_traffic_and_signals_if_present() {
    let path = town05_path();
    let Ok(xml) = std::fs::read_to_string(&path) else {
        eprintln!(
            "SKIPPED: {} is absent; run ci/fetch-carla-map.sh to run this check",
            path.display()
        );
        return;
    };
    // The map as packaged (`assets/maps/town05`): minified, ten significant digits.
    let graph = LaneGraph::from_xodr(&minify(&xml, Some(10)).unwrap()).unwrap();
    graph.validate().unwrap();
    let c = graph.connectivity();
    eprintln!(
        "town05 lane graph: {} lanes, largest component {} ({:.1} %), {:.1} % reach it, {:.1} % reachable from it, {} dead ends",
        c.lanes,
        c.largest_lanes,
        100.0 * c.largest_lanes as f64 / c.lanes as f64,
        100.0 * c.reaching_lanes as f64 / c.lanes as f64,
        100.0 * c.reachable_lanes as f64 / c.lanes as f64,
        c.dead_ends
    );
    for vehicles in [100, 200] {
        check(
            &format!("town05 x{vehicles}+signals"),
            &run(&graph, vehicles, TICKS, true),
        );
    }
}

/// With the signals and controllers of the map (what the package carries), the
/// lanes they govern use them and are labelled `map`; the run must still keep
/// moving, with the criteria of the synthetic one.
#[test]
fn real_town05_runs_with_map_signals_if_present() {
    let path = town05_path();
    let Ok(xml) = std::fs::read_to_string(&path) else {
        eprintln!(
            "SKIPPED: {} is absent; run ci/fetch-carla-map.sh to run this check",
            path.display()
        );
        return;
    };
    let objects = read_objects(&xml, ImportLimits::default(), &ObjectLimits::default()).unwrap();
    let graph = LaneGraph::from_xodr(&minify(&xml, Some(10)).unwrap())
        .unwrap()
        .with_objects(objects, &ObjectLimits::default())
        .unwrap();
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(7, 1)).unwrap();
    traffic.enable_signals(&SignalConfig::new(3)).unwrap();
    let heads = traffic.signal_heads();
    let from_map = heads
        .iter()
        .filter(|h| h.plan_source == PlanSource::Map)
        .count();
    let junctions: std::collections::BTreeSet<_> = heads.iter().map(|h| &h.junction).collect();
    let mapped: std::collections::BTreeSet<_> = heads
        .iter()
        .filter(|h| h.plan_source == PlanSource::Map)
        .map(|h| &h.junction)
        .collect();
    let phases = heads.iter().map(|h| h.phase).max().unwrap_or(0) + 1;
    eprintln!(
        "town05 signals: {} heads in {} junctions; {from_map} from the map ({} junctions), {} synthetic; up to {phases} phases",
        heads.len(),
        junctions.len(),
        mapped.len(),
        heads.len() - from_map
    );
    assert!(from_map > 0, "no head took its place from the map");
    // Deterministic: the same inputs give the same heads.
    let mut again = Traffic::new(&graph, TrafficConfig::new(7, 1)).unwrap();
    again.enable_signals(&SignalConfig::new(3)).unwrap();
    assert_eq!(heads, again.signal_heads());
    for vehicles in [100, 200] {
        check(
            &format!("town05 x{vehicles}+map signals"),
            &run(&graph, vehicles, TICKS, true),
        );
    }
}
