//! The traffic run and its pass criteria, shared by the converters' tests
//! (`osm2xodr` and `carla2carsymmap` include this file with `#[path]`): one
//! implementation of "does this map keep its traffic moving".
#![allow(dead_code)]

use std::collections::BTreeMap;

use sim_map::LaneGraph;
use sim_traffic::{SignalConfig, Traffic, TrafficConfig};

const DT: f64 = 1.0 / 60.0;

pub struct Outcome {
    pub hash: u64,
    pub despawned: u64,
    /// Longest time any vehicle was stopped in a row, seconds.
    pub longest_stop: f64,
    /// Mean speed over the whole run, m/s.
    pub mean_speed: f64,
    /// Vehicles seen inside a junction at some point.
    pub in_junction: bool,
}

pub fn run(graph: &LaneGraph, vehicles: usize, ticks: u64, signals: bool) -> Outcome {
    let mut traffic = Traffic::new(graph, TrafficConfig::new(7, vehicles)).unwrap();
    if signals {
        traffic.enable_signals(&SignalConfig::new(3)).unwrap();
        assert!(!traffic.signal_heads().is_empty(), "no signal was placed");
    }
    let mut stopped: BTreeMap<u64, u64> = BTreeMap::new();
    let mut longest = 0;
    let (mut speed_sum, mut samples) = (0.0, 0u64);
    let mut in_junction = false;
    for _ in 0..ticks {
        traffic.step(&[]);
        for car in traffic.vehicles() {
            assert!(
                car.speed.is_finite() && car.speed >= 0.0,
                "speed {}",
                car.speed
            );
            assert!(car.pose.x.is_finite() && car.pose.y.is_finite());
            in_junction |= car.junction.is_some();
            speed_sum += car.speed;
            samples += 1;
            let run = stopped.entry(car.id).or_default();
            if car.speed < 0.1 {
                *run += 1;
                longest = longest.max(*run);
            } else {
                *run = 0;
            }
        }
    }
    assert_eq!(traffic.vehicle_count(), vehicles);
    Outcome {
        hash: traffic.state_hash(),
        despawned: traffic.despawned(),
        longest_stop: longest as f64 * DT,
        mean_speed: speed_sum / samples as f64,
        in_junction,
    }
}

/// 20 000 ticks is 5.5 minutes of simulated time: several full signal cycles.
pub const TICKS: u64 = 20_000;
/// A red phase lasts 25 s of a 50 s cycle and a junction serves one connecting
/// lane at a time, so queues of a few cycles are normal. Gridlock is not: it
/// shows as stops as long as the run.
pub const MAX_STOP: f64 = 150.0;

pub fn check(name: &str, outcome: &Outcome) {
    check_with(name, outcome, MAX_STOP);
}

pub fn check_with(name: &str, outcome: &Outcome, max_stop: f64) {
    eprintln!(
        "{name}: longest stop {:.1} s, mean speed {:.2} m/s, despawned {}",
        outcome.longest_stop, outcome.mean_speed, outcome.despawned
    );
    assert!(
        outcome.in_junction,
        "no vehicle ever drove through a junction"
    );
    assert!(
        outcome.longest_stop < max_stop,
        "{name}: a vehicle was stopped for {:.0} s",
        outcome.longest_stop
    );
    assert!(
        outcome.mean_speed > 2.0,
        "{name}: mean speed {:.2}",
        outcome.mean_speed
    );
}
