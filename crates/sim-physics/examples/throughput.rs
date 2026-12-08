//! Steps per second of wall clock with 1 and 100 driving vehicles.
//!
//! `cargo run --release -p sim-physics --example throughput`
//!
//! Vehicles sit on a grid with no obstacles, so this measures suspension, tyres
//! and integration, not heavy contact.

use std::time::Instant;

use sim_core::{Command, CommandOutcome, InputCommand, Pose, WorldConfig};
use sim_physics::{Scene, Simulation, VehicleSpec};

const TICKS: u32 = 3_000;
const RUNS: usize = 5;

fn main() {
    for vehicles in [1, 100] {
        let mut rates: Vec<f64> = (0..RUNS).map(|_| ticks_per_second(vehicles)).collect();
        rates.sort_by(f64::total_cmp);
        println!(
            "{vehicles:>3} vehicles: median {:.0} ticks/s (min {:.0}, max {:.0}) over {RUNS} runs of {TICKS} ticks",
            rates[RUNS / 2],
            rates[0],
            rates[RUNS - 1],
        );
    }
}

fn ticks_per_second(vehicles: u32) -> f64 {
    let spec = VehicleSpec::default();
    let mut sim = Simulation::new(WorldConfig::new(1), spec, &Scene::default())
        .expect("the default spec is valid");
    for index in 0..vehicles {
        let pose = Pose {
            x: f64::from(index % 10) * 20.0,
            y: f64::from(index / 10) * 20.0,
            z: spec.rest_height(),
            yaw: 0.0,
        };
        let Ok(CommandOutcome::Spawned { actor_id }) = sim.apply(Command::Spawn { pose }) else {
            panic!("spawn rejected");
        };
        sim.apply(Command::Input(InputCommand {
            tick: 0,
            actor_id,
            throttle: 0.3,
            brake: 0.0,
            steer: 0.2,
            gear: 1,
        }))
        .expect("valid input");
    }
    let start = Instant::now();
    for _ in 0..TICKS {
        std::hint::black_box(sim.step());
    }
    f64::from(TICKS) / start.elapsed().as_secs_f64()
}
