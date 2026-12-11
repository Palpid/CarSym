//! Town05 must carry the traffic model: lane following, junction reservation
//! and synthetic signals, for thousands of ticks, without vehicles that stop for
//! good. The run and its criteria are the ones of the OSM maps
//! (`osm2xodr/tests/common/traffic_run.rs`).

mod common;
#[path = "../../osm2xodr/tests/common/traffic_run.rs"]
mod traffic_run;

use carla2carsymmap::minify;
use common::town05_path;
use sim_map::LaneGraph;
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
