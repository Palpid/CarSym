//! Ticks per second of the traffic model. Run it in release mode:
//! `cargo run --release -p sim-traffic --example throughput`.

#[path = "../tests/common/mod.rs"]
mod common;

use std::time::Instant;

use sim_traffic::{DemandConfig, DemandProfile, SignalConfig, Traffic, TrafficConfig};

fn median_rate(graph: &sim_map::LaneGraph, vehicles: usize, signals: bool) -> f64 {
    let mut rates: Vec<f64> = (0..5)
        .map(|_| {
            let mut traffic = Traffic::new(graph, TrafficConfig::new(1, vehicles)).unwrap();
            if signals {
                traffic.enable_signals(&SignalConfig::new(1)).unwrap();
            }
            let ticks = 6_000u32;
            let started = Instant::now();
            for _ in 0..ticks {
                traffic.step(&[]);
            }
            f64::from(ticks) / started.elapsed().as_secs_f64()
        })
        .collect();
    rates.sort_by(f64::total_cmp);
    rates[rates.len() / 2]
}

/// Like [`median_rate`], with the count following the estimated demand profile
/// through a day that passes at 600x (a whole day takes 144 s, 8 640 steps).
fn demand_rate(graph: &sim_map::LaneGraph, vehicles: usize) -> f64 {
    let mut rates: Vec<f64> = (0..5)
        .map(|_| {
            let demand = DemandConfig {
                start_hour: 8.0,
                time_scale: 600.0,
                ..DemandConfig::new(DemandProfile::estimate())
            };
            let mut traffic =
                Traffic::with_demand(graph, TrafficConfig::new(1, vehicles), demand).unwrap();
            let ticks = 6_000u32;
            let started = Instant::now();
            for _ in 0..ticks {
                traffic.step(&[]);
            }
            f64::from(ticks) / started.elapsed().as_secs_f64()
        })
        .collect();
    rates.sort_by(f64::total_cmp);
    rates[rates.len() / 2]
}

fn main() {
    let circuit = common::circuit();
    for vehicles in [1, 50, 100] {
        println!(
            "circuit, {vehicles:>3} vehicles: {:>9.0} ticks/s",
            median_rate(&circuit, vehicles, false)
        );
    }
    let roads = common::straight_roads(8, 1_000.0);
    for vehicles in [100, 200, 400] {
        println!(
            "8 straight roads, {vehicles:>3} vehicles: {:>9.0} ticks/s",
            median_rate(&roads, vehicles, false)
        );
    }
    println!(
        "8 straight roads, 200 vehicles cap, demand day at 600x: {:>9.0} ticks/s",
        demand_rate(&roads, 200)
    );
    for vehicles in [100, 160] {
        println!(
            "circuit + signals, {vehicles:>3} vehicles: {:>9.0} ticks/s",
            median_rate(&circuit, vehicles, true)
        );
    }
    let crossings = common::crossings(8);
    for vehicles in [200, 400] {
        println!(
            "8 crossings + signals, {vehicles:>3} vehicles: {:>9.0} ticks/s",
            median_rate(&crossings, vehicles, true)
        );
    }
    println!(
        "8 crossings, no signals, 200 vehicles: {:>9.0} ticks/s",
        median_rate(&crossings, 200, false)
    );
}
