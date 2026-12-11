//! H2-6: how many traffic vehicles one world simulates in real time, on the
//! synthetic 4x4 grid (the map of `ci/make-synthetic-grid.sh`) with signals.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits};
use sim_map::LaneGraph;
use sim_traffic::{DemandConfig, DemandProfile, SignalConfig, StepProfile, Traffic, TrafficConfig};

use super::ask;

/// 1 500 is the most the 4x4 grid holds (1 552 at rest with seed 1).
const COUNTS: [u32; 7] = [100, 200, 400, 800, 1_500, 1_600, 3_200];
const MANAGED: [usize; 3] = [0, 1, 4];
/// Budget of a tick for a 2x margin over real time at 60 Hz, in milliseconds.
const BUDGET_MS: f64 = 1000.0 / 60.0 / 2.0;
/// Ticks that are run and not measured, so that the traffic is moving.
const WARMUP: u32 = 120;

/// The synthetic grid as OpenDRIVE: the same generator as `osm2xodr
/// --synthetic-grid`.
fn grid_xodr() -> String {
    let osm = osm2xodr::synthetic::synthetic_eixample();
    osm2xodr::convert(
        &osm,
        "bench",
        "synthetic grid",
        &osm2xodr::ImportOptions::default(),
    )
    .expect("the synthetic grid converts")
    .xodr
}

/// A larger grid of the same kind, for the counts the 4x4 grid has no room
/// for: `blocks` x `blocks` blocks of 133.3 m, every street two-way and
/// residential, with a node in the middle of every block. Own work, like the
/// 4x4 grid; not OpenStreetMap data.
fn big_grid_xodr(blocks: i32) -> String {
    let projection = osm2xodr::project::Projection::new(41.3917, 2.1650);
    let half = 133.3 / 2.0;
    let last = 2 * blocks;
    let id = |u: i32, v: i32| i64::from(u * 1000 + v + 1);
    let mut osm = String::from("<?xml version=\"1.0\"?>\n<osm version=\"0.6\">\n");
    for u in 0..=last {
        for v in 0..=last {
            let (lat, lon) = projection.inverse(f64::from(u) * half, f64::from(v) * half);
            osm.push_str(&format!(
                "<node id=\"{}\" lat=\"{lat:.7}\" lon=\"{lon:.7}\"/>\n",
                id(u, v)
            ));
        }
    }
    for direction in 0..2 {
        for street in 0..=blocks {
            osm.push_str(&format!(
                "<way id=\"{}\">",
                100_000 + direction * 1_000 + street
            ));
            for along in 0..=last {
                let (u, v) = if direction == 0 {
                    (along, 2 * street)
                } else {
                    (2 * street, along)
                };
                osm.push_str(&format!("<nd ref=\"{}\"/>", id(u, v)));
            }
            osm.push_str("<tag k=\"highway\" v=\"residential\"/></way>\n");
        }
    }
    osm.push_str("</osm>\n");
    osm2xodr::convert(
        &osm,
        "bench-big",
        "synthetic grid",
        &osm2xodr::ImportOptions::default(),
    )
    .expect("the big grid converts")
    .xodr
}

/// The grids measured: the 4x4 one of the demo and a 12x12 one.
fn maps() -> Vec<(&'static str, String)> {
    vec![("grid 4x4", grid_xodr()), ("grid 12x12", big_grid_xodr(12))]
}

/// Demand that follows the day: off is the count held at the cap (clock
/// stopped at 08:00, factor 1), on is a day that passes at 600x from 08:00, so
/// the count falls and vehicles are removed and added while it runs.
fn time_scale(demand: bool) -> f64 {
    if demand { 600.0 } else { 0.0 }
}

struct Run {
    /// Cost of one `advance_simulation` of one tick, in milliseconds, sorted.
    ticks_ms: Vec<f64>,
    /// Cost of one `get_traffic`, in milliseconds.
    poll_ms: f64,
    bodies_max: u64,
    vehicles_end: u64,
}

impl Run {
    fn mean(&self) -> f64 {
        self.ticks_ms.iter().sum::<f64>() / self.ticks_ms.len() as f64
    }
    fn percentile(&self, p: f64) -> f64 {
        let index =
            ((self.ticks_ms.len() as f64 * p).ceil() as usize).clamp(1, self.ticks_ms.len());
        self.ticks_ms[index - 1]
    }
}

/// `None` when the map has no room for that many vehicles.
fn run(
    xodr: &str,
    lanes: &[Value],
    vehicles: u32,
    managed: usize,
    demand: bool,
    ticks: u32,
) -> Option<Run> {
    let limits = Limits {
        max_traffic_vehicles: 4_096,
        ..Limits::default()
    };
    let mut api = Api::new(limits, FileAccess::Disabled);
    let created = ask(
        &mut api,
        json!({"op": "create_world", "seed": 1, "map": {"xodr": xodr}}),
    );
    let session = created["session_id"].as_str().unwrap().to_string();
    let mut actors = Vec::new();
    for lane in lanes.iter().take(managed) {
        let spawned = ask(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session,
                   "at": {"lane": {"road": lane["id"]["road"], "section": lane["id"]["section"],
                                   "lane": lane["id"]["lane"]}}}),
        );
        actors.push(spawned["actor_id"].as_u64().unwrap());
    }
    let reply = api.handle_line(
        &json!({"op": "enable_traffic", "session_id": session, "seed": 1,
                "vehicles": vehicles, "start_hour": 8.0,
                "time_scale": time_scale(demand)})
        .to_string(),
    );
    let reply = serde_json::to_value(reply).unwrap();
    if reply["ok"] != true {
        let message = reply["error"]["message"].as_str().unwrap_or("?");
        eprintln!("  {vehicles} vehicles: {message}");
        return None;
    }
    ask(
        &mut api,
        json!({"op": "enable_signals", "session_id": session, "mode": "synthetic", "seed": 1}),
    );
    let mut ticks_ms = Vec::with_capacity(ticks as usize);
    let mut polls = Duration::ZERO;
    let mut polled = 0u32;
    let mut bodies_max = 0;
    for tick in 0..WARMUP + ticks {
        if tick % 60 == 0 {
            // What a client does once per simulated second: drive and look.
            for &actor in &actors {
                let state = ask(
                    &mut api,
                    json!({"op": "inspect_actor", "session_id": session, "actor_id": actor}),
                );
                let speed = state["actor"]["velocity"]["linear"][0]
                    .as_f64()
                    .unwrap_or(0.0)
                    .hypot(
                        state["actor"]["velocity"]["linear"][1]
                            .as_f64()
                            .unwrap_or(0.0),
                    );
                let throttle = if speed < 8.0 { 0.5 } else { 0.0 };
                ask(
                    &mut api,
                    json!({"op": "control_vehicle", "session_id": session, "actor_id": actor,
                           "throttle": throttle, "brake": 0.0, "steer": 0.0, "gear": 1}),
                );
            }
            let started = Instant::now();
            let state = ask(
                &mut api,
                json!({"op": "get_traffic", "session_id": session}),
            );
            if tick >= WARMUP {
                polls += started.elapsed();
                polled += 1;
            }
            bodies_max = bodies_max.max(state["bodies"].as_u64().unwrap());
        }
        let request =
            json!({"op": "advance_simulation", "session_id": session, "ticks": 1}).to_string();
        let started = Instant::now();
        let reply = api.handle_line(&request);
        let elapsed = started.elapsed();
        drop(reply);
        if tick >= WARMUP {
            ticks_ms.push(elapsed.as_secs_f64() * 1000.0);
        }
    }
    let state = ask(
        &mut api,
        json!({"op": "get_traffic", "session_id": session}),
    );
    ticks_ms.sort_by(f64::total_cmp);
    Some(Run {
        ticks_ms,
        poll_ms: polls.as_secs_f64() * 1000.0 / f64::from(polled.max(1)),
        bodies_max,
        vehicles_end: state["vehicles"].as_array().map_or(0, |v| v.len() as u64),
    })
}

/// Driving lanes of the grid long enough to start a managed vehicle on, longest
/// first and spread over different roads.
fn start_lanes(xodr: &str) -> Vec<Value> {
    let mut api = Api::new(Limits::default(), FileAccess::Disabled);
    let info = ask(
        &mut api,
        json!({"op": "get_map_info", "map": {"xodr": xodr}}),
    );
    let mut lanes: Vec<Value> = info["lanes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| {
            l["lane_type"] == "driving"
                && l["s_end"].as_f64().unwrap() - l["s_start"].as_f64().unwrap() >= 100.0
        })
        .cloned()
        .collect();
    // Every few lanes, so that the four managed vehicles are not neighbours.
    let step = (lanes.len() / 4).max(1);
    lanes = lanes.into_iter().step_by(step).collect();
    lanes
}

pub fn scale(quick: bool) {
    for (name, xodr) in maps() {
        println!("\n== {name} ==");
        scale_map(&xodr, quick);
    }
}

fn scale_map(xodr: &str, quick: bool) {
    let xodr = xodr.to_owned();
    let lanes = start_lanes(&xodr);
    let (ticks, repeats) = if quick { (300, 1) } else { (1_800, 3) };
    println!(
        "signals on, {ticks} measured ticks (after {WARMUP}), median of {repeats} run(s); \
         budget for 2x real time: {BUDGET_MS:.2} ms per tick"
    );
    println!(
        "vehicles managed demand | mean ms   p99 ms   max ms | ticks/s (mean) | bodies | get_traffic ms | alive"
    );
    for demand in [false, true] {
        for managed in MANAGED {
            for vehicles in COUNTS {
                let mut runs: Vec<Run> = (0..repeats)
                    .filter_map(|_| run(&xodr, &lanes, vehicles, managed, demand, ticks))
                    .collect();
                if runs.is_empty() {
                    println!(
                        "{vehicles:>8} {managed:>7} {:>6} | the map has no room",
                        on_off(demand)
                    );
                    continue;
                }
                runs.sort_by(|a, b| a.mean().total_cmp(&b.mean()));
                let r = &runs[runs.len() / 2];
                println!(
                    "{vehicles:>8} {managed:>7} {:>6} | {:>7.3} {:>8.3} {:>8.3} | {:>14.0} | {:>6} | {:>14.2} | {:>5}{}",
                    on_off(demand),
                    r.mean(),
                    r.percentile(0.99),
                    r.percentile(1.0),
                    1000.0 / r.mean(),
                    r.bodies_max,
                    r.poll_ms,
                    r.vehicles_end,
                    if r.percentile(0.99) <= BUDGET_MS {
                        "  ok"
                    } else {
                        "  OVER"
                    },
                );
            }
        }
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// Where the time of a step goes, in `sim-traffic` alone (no JSON, no physics).
pub fn breakdown(quick: bool) {
    for (name, xodr) in maps() {
        println!("\n== {name} ==");
        breakdown_map(&xodr, quick);
    }
}

fn breakdown_map(xodr: &str, quick: bool) {
    let graph = LaneGraph::from_xodr(xodr).expect("the grid loads");
    let ticks = if quick { 300 } else { 1_800 };
    println!("sim-traffic only, signals on, {ticks} ticks after {WARMUP}; microseconds per tick");
    println!("vehicles demand |   total  demand respawn   order junctions following advance");
    for demand in [false, true] {
        for vehicles in COUNTS {
            let config = TrafficConfig::new(1, vehicles as usize);
            let profile = DemandConfig {
                start_hour: 8.0,
                time_scale: time_scale(demand),
                ..DemandConfig::new(DemandProfile::estimate())
            };
            let Ok(mut traffic) = Traffic::with_demand(&graph, config, profile) else {
                println!("{vehicles:>8} {:>6} | the map has no room", on_off(demand));
                continue;
            };
            traffic.enable_signals(&SignalConfig::new(1)).unwrap();
            for _ in 0..WARMUP {
                traffic.step(&[]);
            }
            let mut timed = StepProfile::default();
            for _ in 0..ticks {
                traffic.step_timed(&[], &mut timed);
            }
            let per = |d: Duration| d.as_secs_f64() * 1e6 / f64::from(ticks);
            let total = per(timed.demand
                + timed.respawn
                + timed.order
                + timed.junctions
                + timed.following
                + timed.advance);
            println!(
                "{vehicles:>8} {:>6} | {total:>7.1} {:>7.1} {:>7.1} {:>7.1} {:>9.1} {:>9.1} {:>7.1}",
                on_off(demand),
                per(timed.demand),
                per(timed.respawn),
                per(timed.order),
                per(timed.junctions),
                per(timed.following),
                per(timed.advance),
            );
        }
    }
}
