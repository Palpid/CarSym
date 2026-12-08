//! No accepted spec lets the driver turn the car over on flat ground.

use sim_core::{Command, CommandOutcome, EntityId, InputCommand, Pose, WorldConfig};
use sim_physics::{DriveLayout, Scene, Simulation, VehicleSpec};

/// Lowest height of the body's up axis seen over a violent drive: full
/// throttle, an emergency stop, reverse and a swerve at speed.
fn lowest_upright(spec: VehicleSpec) -> f64 {
    let mut sim = Simulation::new(WorldConfig::new(1), spec, &Scene::default()).unwrap();
    let pose = Pose {
        z: spec.rest_height(),
        ..Pose::default()
    };
    let Ok(CommandOutcome::Spawned { actor_id }) = sim.apply(Command::Spawn { pose }) else {
        panic!("spawn rejected");
    };
    // (throttle, brake, steer, gear, seconds)
    let script = [
        (1.0, 0.0, 0.0, 1, 4),
        (0.0, 1.0, 0.0, 1, 3),
        (1.0, 0.0, 0.0, -1, 3),
        (0.0, 1.0, 0.0, 1, 2),
        (1.0, 0.0, 0.0, 1, 5),
        (1.0, 0.0, 1.0, 1, 2),
        (1.0, 0.0, -1.0, 1, 2),
        (0.0, 1.0, 1.0, 1, 3),
    ];
    let mut lowest: f64 = 1.0;
    for (throttle, brake, steer, gear, seconds) in script {
        drive(&mut sim, actor_id, [throttle, brake, steer], gear);
        for _ in 0..seconds * 60 {
            sim.step();
            let q = sim.snapshot().entities[0].orientation;
            lowest = lowest.min(1.0 - 2.0 * (q.x * q.x + q.y * q.y));
        }
    }
    lowest
}

fn drive(sim: &mut Simulation, actor_id: EntityId, [throttle, brake, steer]: [f64; 3], gear: i8) {
    sim.apply(Command::Input(InputCommand {
        tick: sim.tick(),
        actor_id,
        throttle,
        brake,
        steer,
        gear,
    }))
    .unwrap();
}

fn extremes() -> Vec<VehicleSpec> {
    let mut specs = Vec::new();
    for force in [6_000.0, 12_000.0, 20_000.0, 60_000.0, 1.0e6] {
        for friction in [1.5, 2.5, 4.0, 10.0] {
            for layout in [DriveLayout::Rear, DriveLayout::Front, DriveLayout::All] {
                // Mount height sets how high the centre of mass rides.
                for (mount_height, track) in [(-0.2, 1.6), (-2.0, 1.6), (-2.0, 0.6), (-6.0, 1.6)] {
                    specs.push(VehicleSpec {
                        max_engine_force: force,
                        max_reverse_force: force,
                        max_brake_force: force,
                        tyre_friction: friction,
                        drive: layout,
                        mount_height,
                        track,
                        ..VehicleSpec::default()
                    });
                }
            }
        }
    }
    specs.extend(at_the_limits());
    specs
}

/// Several shapes of car with as much grip and force as the shape may have, the
/// sharpest steering and the highest top speed.
fn at_the_limits() -> Vec<VehicleSpec> {
    let mut specs = Vec::new();
    let shapes: [([f64; 3], f64, f64); 5] = [
        ([2.2, 0.9, 0.4], 2.7, 1.6),
        ([2.2, 0.9, 0.4], 2.7, 0.9),
        ([1.2, 0.6, 0.3], 1.5, 1.0),
        ([4.0, 1.25, 1.0], 4.5, 2.0),
        ([2.2, 0.9, 0.9], 2.0, 1.4),
    ];
    for (chassis_half_extents, wheelbase, track) in shapes {
        for mass_kg in [200.0, 1500.0, 20_000.0] {
            let mut spec = VehicleSpec {
                chassis_half_extents,
                wheelbase,
                track,
                mass_kg,
                mount_height: -chassis_half_extents[2] / 2.0,
                max_suspension_force: mass_kg * 15.0,
                max_steer_angle: 1.4,
                max_speed: 150.0,
                ..VehicleSpec::default()
            };
            let height = spec.rest_height();
            spec.tyre_friction = (0.999 * 3.0 * track / 2.0 / height).min(10.0);
            let force = 0.999 * 0.8 * mass_kg * 9.81 * wheelbase / 2.0 / height;
            spec.max_engine_force = force.min(1.0e6);
            spec.max_reverse_force = force.min(1.0e6);
            spec.max_brake_force = force.min(1.0e6);
            specs.push(spec);
        }
    }
    specs
}

#[test]
fn the_shapes_at_the_limits_are_accepted() {
    let rejected: Vec<_> = at_the_limits()
        .into_iter()
        .filter_map(|spec| Simulation::new(WorldConfig::new(1), spec, &Scene::default()).err())
        .collect();
    assert!(rejected.len() < 5, "{rejected:#?}");
}

#[test]
fn every_accepted_spec_stays_upright() {
    let mut accepted = 0;
    let mut flipped = Vec::new();
    for spec in extremes() {
        if Simulation::new(WorldConfig::new(1), spec, &Scene::default()).is_err() {
            continue;
        }
        accepted += 1;
        let upright = lowest_upright(spec);
        if upright < 0.7 {
            flipped.push(format!(
                "force {} mass {} friction {} {:?} mount {} track {} wheelbase {}: {upright:.2}",
                spec.max_engine_force,
                spec.mass_kg,
                spec.tyre_friction,
                spec.drive,
                spec.mount_height,
                spec.track,
                spec.wheelbase
            ));
        }
    }
    assert!(
        flipped.is_empty(),
        "{} of {accepted}: {flipped:#?}",
        flipped.len()
    );
    assert!(accepted >= 20, "only {accepted} specs accepted");
}
