//! Ticks per second of the traffic model. Run it in release mode:
//! `cargo run --release -p sim-traffic --example throughput`.

#[path = "../tests/common/mod.rs"]
mod common;

use std::time::Instant;

use sim_traffic::{Traffic, TrafficConfig};

fn median_rate(graph: &sim_map::LaneGraph, vehicles: usize) -> f64 {
    let mut rates: Vec<f64> = (0..5)
        .map(|_| {
            let mut traffic = Traffic::new(graph, TrafficConfig::new(1, vehicles)).unwrap();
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
            median_rate(&circuit, vehicles)
        );
    }
    let roads = common::straight_roads(8, 1_000.0);
    for vehicles in [100, 200, 400] {
        println!(
            "8 straight roads, {vehicles:>3} vehicles: {:>9.0} ticks/s",
            median_rate(&roads, vehicles)
        );
    }
}
