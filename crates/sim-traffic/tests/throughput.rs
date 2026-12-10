//! How fast traffic runs. The bound is loose on purpose: it only catches a
//! model that has fallen far behind real time even in a debug build; the number
//! of record comes from `cargo run --release -p sim-traffic --example throughput`.

mod common;

use std::time::Instant;

use common::{circuit, crossings, straight_roads};
use sim_traffic::{SignalConfig, Traffic, TrafficConfig};

fn ticks_per_second(mut traffic: Traffic, ticks: u32) -> f64 {
    let started = Instant::now();
    for _ in 0..ticks {
        traffic.step(&[]);
    }
    f64::from(ticks) / started.elapsed().as_secs_f64()
}

#[test]
fn two_hundred_vehicles_run_far_faster_than_real_time() {
    let graph = straight_roads(8, 1_000.0);
    let traffic = Traffic::new(&graph, TrafficConfig::new(1, 200)).unwrap();
    let rate = ticks_per_second(traffic, 600);
    eprintln!("200 vehicles on 8 straight roads: {rate:.0} ticks/s");
    // Real time is 60 ticks per second.
    assert!(rate > 120.0, "{rate} ticks/s");
}

#[test]
fn the_circuit_is_fast_at_the_density_it_can_hold() {
    let graph = circuit();
    let traffic = Traffic::new(&graph, TrafficConfig::new(1, 100)).unwrap();
    let rate = ticks_per_second(traffic, 600);
    eprintln!("100 vehicles on the circuit: {rate:.0} ticks/s");
    assert!(rate > 120.0, "{rate} ticks/s");
}

#[test]
fn two_hundred_vehicles_with_signals_run_far_faster_than_real_time() {
    let graph = crossings(8);
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(1, 200)).unwrap();
    traffic.enable_signals(&SignalConfig::new(1)).unwrap();
    let rate = ticks_per_second(traffic, 600);
    eprintln!("200 vehicles on 8 signalised crossings: {rate:.0} ticks/s");
    assert!(rate > 120.0, "{rate} ticks/s");
}
