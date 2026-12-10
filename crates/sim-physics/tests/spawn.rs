//! Vehicles can only be put where a vehicle fits.

use std::f64::consts::FRAC_PI_2;

use sim_core::{CollisionTarget, Command, CommandOutcome, EntityId, Pose, SimError, WorldConfig};
use sim_physics::{BoxObstacle, Scene, Simulation, VehicleSpec};

fn sim(obstacles: Vec<BoxObstacle>) -> Simulation {
    let scene = Scene {
        obstacles,
        ..Scene::default()
    };
    Simulation::new(WorldConfig::new(1), VehicleSpec::default(), &scene).unwrap()
}

fn spawn(sim: &mut Simulation, x: f64, y: f64, yaw: f64) -> Result<EntityId, SimError> {
    let z = VehicleSpec::default().rest_height();
    spawn_at(sim, Pose { x, y, z, yaw })
}

fn spawn_at(sim: &mut Simulation, pose: Pose) -> Result<EntityId, SimError> {
    sim.apply(Command::Spawn { pose })
        .map(|outcome| match outcome {
            CommandOutcome::Spawned { actor_id } => actor_id,
            other => panic!("{other:?}"),
        })
}

#[test]
fn a_spawn_into_the_ground_is_refused() {
    let mut sim = sim(Vec::new());
    for z in [-100.0, 0.0, 0.3, 0.6] {
        let pose = Pose {
            z,
            ..Pose::default()
        };
        assert!(
            matches!(
                spawn_at(&mut sim, pose),
                Err(SimError::SpawnBelowGround { .. })
            ),
            "{z}"
        );
    }
    assert!(sim.snapshot().entities.is_empty());
}

#[test]
fn a_spawn_far_above_every_surface_is_refused() {
    let mut sim = sim(Vec::new());
    let rest = VehicleSpec::default().rest_height();
    for z in [rest + 1.1, 3.0, 500.0, 1.0e6] {
        let pose = Pose {
            z,
            ..Pose::default()
        };
        assert!(
            matches!(
                spawn_at(&mut sim, pose),
                Err(SimError::SpawnUnsupported { .. })
            ),
            "{z}"
        );
    }
    // A short drop is fine.
    let pose = Pose {
        z: rest + 0.9,
        ..Pose::default()
    };
    spawn_at(&mut sim, pose).unwrap();
}

#[test]
fn the_top_of_an_obstacle_is_a_supporting_surface() {
    let platform = BoxObstacle {
        center: [0.0, 0.0, 2.5],
        half_extents: [10.0, 10.0, 2.5],
        yaw: 0.0,
        pitch: 0.0,
        joined: false,
    };
    let mut sim = sim(vec![platform]);
    let rest = VehicleSpec::default().rest_height();
    let pose = Pose {
        z: 5.0 + rest,
        ..Pose::default()
    };
    spawn_at(&mut sim, pose).unwrap();
}

#[test]
fn a_spawn_with_wheels_inside_a_low_box_is_refused() {
    // Lower than the underside of the chassis, so only the wheels reach it.
    let kerb = BoxObstacle {
        center: [10.0, 0.8, 0.15],
        half_extents: [3.0, 0.2, 0.15],
        yaw: 0.0,
        pitch: 0.0,
        joined: false,
    };
    let mut sim = sim(vec![kerb]);
    assert_eq!(
        spawn(&mut sim, 10.0, 0.0, 0.0),
        Err(SimError::SpawnOverlaps {
            other: CollisionTarget::Obstacle { index: 0 },
        })
    );
    spawn(&mut sim, 10.0, -2.0, 0.0).unwrap();
}

#[test]
fn a_spawn_with_wheels_inside_a_parked_car_is_refused() {
    let mut sim = sim(Vec::new());
    let first = spawn(&mut sim, 0.0, 0.0, 0.0).unwrap();
    sim.step();
    // High enough that the two chassis boxes clear each other, not the wheels.
    let pose = Pose {
        z: VehicleSpec::default().rest_height() + 0.9,
        ..Pose::default()
    };
    assert_eq!(
        spawn_at(&mut sim, pose),
        Err(SimError::SpawnOverlaps {
            other: CollisionTarget::Actor { actor_id: first },
        })
    );
}

#[test]
fn a_spawn_inside_an_obstacle_is_refused() {
    let wall = BoxObstacle {
        center: [10.0, 0.0, 1.0],
        half_extents: [0.2, 3.0, 1.0],
        yaw: 0.0,
        pitch: 0.0,
        joined: false,
    };
    let mut sim = sim(vec![wall]);
    let blocked = Err(SimError::SpawnOverlaps {
        other: CollisionTarget::Obstacle { index: 0 },
    });
    assert_eq!(spawn(&mut sim, 10.0, 0.0, 0.0), blocked);
    assert_eq!(spawn(&mut sim, 7.7, 0.0, 0.0), blocked);
    // Turned sideways the car is narrow enough to stand next to the wall.
    spawn(&mut sim, 7.7, 0.0, FRAC_PI_2).unwrap();
}

#[test]
fn a_spawn_on_top_of_another_vehicle_is_refused() {
    let mut sim = sim(Vec::new());
    let first = spawn(&mut sim, 0.0, 0.0, 0.0).unwrap();
    let blocked = Err(SimError::SpawnOverlaps {
        other: CollisionTarget::Actor { actor_id: first },
    });
    // Before and after the first step.
    for _ in 0..2 {
        assert_eq!(spawn(&mut sim, 0.0, 0.0, 0.0), blocked);
        assert_eq!(spawn(&mut sim, 4.0, 0.0, 0.0), blocked);
        assert_eq!(spawn(&mut sim, 0.0, 1.5, 0.3), blocked);
        sim.step();
    }
    spawn(&mut sim, 5.0, 0.0, 0.0).unwrap();
    spawn(&mut sim, 0.0, 2.0, 0.0).unwrap();
    // Once it is gone, its place is free.
    sim.apply(Command::Destroy { actor_id: first }).unwrap();
    spawn(&mut sim, 0.0, 0.0, 0.0).unwrap();
}

#[test]
fn a_refused_spawn_leaves_no_trace() {
    let mut sim = sim(Vec::new());
    spawn(&mut sim, 0.0, 0.0, 0.0).unwrap();
    assert!(spawn(&mut sim, 0.0, 0.0, 0.0).is_err());
    assert!(spawn(&mut sim, f64::NAN, 0.0, 0.0).is_err());
    assert_eq!(spawn(&mut sim, 20.0, 0.0, 0.0), Ok(EntityId(2)));
    assert_eq!(sim.step().len(), 2);
}
