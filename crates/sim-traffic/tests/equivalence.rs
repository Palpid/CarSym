//! The state of the traffic over thousands of steps, pinned.
//!
//! The hashes below were recorded from the implementation that scanned every
//! vehicle to place a replacement (before the H2-6 per-lane index). Any change
//! to how neighbours or free room are looked up must leave them untouched: it is
//! the proof that an optimisation did not change what the vehicles do. If a
//! change to the model itself legitimately moves them, regenerate them with
//! `PRINT_EQUIVALENCE=1 cargo test -p sim-traffic --test equivalence -- --nocapture`
//! and say why in the commit.

mod common;

use common::{circuit, crossings, straight_roads};
use sim_map::LaneGraph;
use sim_traffic::{
    DemandConfig, DemandProfile, ExternalActor, SignalConfig, Traffic, TrafficConfig,
};

const STEPS: u32 = 3_000;
const SEEDS: [u64; 4] = [1, 7, 42, 2_024];

/// Folds `word` into an FNV-1a digest.
fn feed(hash: &mut u64, word: u64) {
    for byte in word.to_le_bytes() {
        *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// The state digest every 500 steps and every vehicle as the outside sees it
/// (lane, distance, pose, speed and acceleration, bit for bit) at the end.
fn digest(graph: &LaneGraph, seed: u64, scenario: Scenario) -> u64 {
    let mut traffic = match scenario {
        Scenario::CircuitSignals => {
            let mut t = Traffic::new(graph, TrafficConfig::new(seed, 120)).unwrap();
            t.enable_signals(&SignalConfig::new(seed)).unwrap();
            t
        }
        Scenario::CrossingsDemand => {
            let demand = DemandConfig {
                start_hour: 8.0,
                time_scale: 600.0,
                ..DemandConfig::new(DemandProfile::estimate())
            };
            let mut t = Traffic::with_demand(graph, TrafficConfig::new(seed, 200), demand).unwrap();
            t.enable_signals(&SignalConfig::new(seed)).unwrap();
            t
        }
        // Vehicles leave at the end of every road, so replacements are placed
        // all the time, on a map that is two thirds full.
        Scenario::StraightRespawn => Traffic::new(graph, TrafficConfig::new(seed, 480)).unwrap(),
    };
    let actor = [ExternalActor {
        x: 120.0,
        y: 0.0,
        yaw: 0.0,
        speed: 8.0,
        length: 4.5,
        width: 1.8,
    }];
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for step in 1..=STEPS {
        // An actor on the first road for the straight roads, none elsewhere.
        let actors: &[ExternalActor] = if matches!(scenario, Scenario::StraightRespawn) {
            &actor
        } else {
            &[]
        };
        traffic.step(actors);
        if step % 500 == 0 {
            feed(&mut hash, traffic.state_hash());
        }
    }
    if matches!(scenario, Scenario::StraightRespawn) {
        // The point of the scenario: replacements really were placed.
        assert!(traffic.despawned() > 100, "{}", traffic.despawned());
    }
    for v in traffic.vehicles() {
        feed(&mut hash, v.id);
        for byte in v.lane.road.bytes() {
            feed(&mut hash, u64::from(byte));
        }
        for value in [
            v.distance,
            v.pose.x,
            v.pose.y,
            v.pose.z,
            v.pose.yaw,
            v.speed,
            v.acceleration,
        ] {
            feed(&mut hash, value.to_bits());
        }
    }
    feed(&mut hash, traffic.vehicle_count() as u64);
    feed(&mut hash, traffic.despawned());
    hash
}

#[derive(Clone, Copy)]
enum Scenario {
    CircuitSignals,
    CrossingsDemand,
    StraightRespawn,
}

fn run_all() -> Vec<(&'static str, u64, u64)> {
    let circuit = circuit();
    let crossings = crossings(8);
    let straight = straight_roads(8, 300.0);
    let mut out = Vec::new();
    for seed in SEEDS {
        out.push((
            "circuit+signals",
            seed,
            digest(&circuit, seed, Scenario::CircuitSignals),
        ));
        out.push((
            "crossings+demand+signals",
            seed,
            digest(&crossings, seed, Scenario::CrossingsDemand),
        ));
        out.push((
            "straight roads, respawn",
            seed,
            digest(&straight, seed, Scenario::StraightRespawn),
        ));
    }
    out
}

/// Recorded from the implementation before the per-lane index.
const EXPECTED: [u64; 12] = [
    0x12311d70c711dea1,
    0x69097c305da80c4c,
    0x34e6754075becc7c,
    0x44ca70b2da7f9d9f,
    0x3a336c6b1162217f,
    0x4a701a5dd7e42afd,
    0xd2cc802659a9bf12,
    0xf0e158322a5a1d84,
    0x247d3e494adfd79f,
    0x34b62baeeff002a9,
    0x9ef81b929a5676c3,
    0x27d2b8229cbec729,
];

#[test]
fn the_state_over_three_thousand_steps_is_what_it_was() {
    let got = run_all();
    if std::env::var_os("PRINT_EQUIVALENCE").is_some() {
        for (name, seed, hash) in &got {
            println!("{name} seed {seed}: {hash:#018x}");
        }
    }
    let hashes: Vec<u64> = got.iter().map(|g| g.2).collect();
    assert_eq!(hashes, EXPECTED, "{got:#?}");
}
