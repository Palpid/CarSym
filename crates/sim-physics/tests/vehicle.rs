//! Behaviour of the vehicle through the public API, on the default spec at 60 Hz.

use std::f64::consts::FRAC_PI_2;

use sim_core::{
    CollisionTarget, Command, CommandOutcome, EntityId, EntitySnapshot, Event, InputCommand, Pose,
    Timestep, WorldConfig,
};
use sim_physics::{BoxObstacle, DriveLayout, PhysicsError, Scene, Simulation, VehicleSpec};

const SECOND: u32 = 60;

#[derive(Clone, Copy, Default)]
struct Drive {
    throttle: f64,
    brake: f64,
    steer: f64,
    gear: i8,
}

const FORWARD: Drive = Drive {
    throttle: 1.0,
    brake: 0.0,
    steer: 0.0,
    gear: 1,
};

fn sim(scene: &Scene) -> Simulation {
    Simulation::new(WorldConfig::new(1), VehicleSpec::default(), scene).unwrap()
}

fn flat() -> Simulation {
    sim(&Scene::default())
}

fn spawn_at(sim: &mut Simulation, pose: Pose) -> EntityId {
    match sim.apply(Command::Spawn { pose }) {
        Ok(CommandOutcome::Spawned { actor_id }) => actor_id,
        other => panic!("spawn failed: {other:?}"),
    }
}

/// Spawns settled on its suspension.
fn spawn(sim: &mut Simulation, x: f64, y: f64, yaw: f64) -> EntityId {
    let z = VehicleSpec::default().rest_height();
    let id = spawn_at(sim, Pose { x, y, z, yaw });
    run(sim, SECOND);
    id
}

fn drive(sim: &mut Simulation, actor_id: EntityId, drive: Drive) {
    let command = InputCommand {
        tick: sim.tick(),
        actor_id,
        throttle: drive.throttle,
        brake: drive.brake,
        steer: drive.steer,
        gear: drive.gear,
    };
    sim.apply(Command::Input(command)).unwrap();
}

fn run(sim: &mut Simulation, ticks: u32) -> Vec<Event> {
    (0..ticks).flat_map(|_| sim.step()).collect()
}

fn entity(sim: &Simulation, id: EntityId) -> EntitySnapshot {
    let entities = sim.snapshot().entities;
    entities.into_iter().find(|e| e.id == id).unwrap()
}

fn speed(entity: &EntitySnapshot) -> f64 {
    let [x, y, z] = entity.velocity.linear;
    (x * x + y * y + z * z).sqrt()
}

fn collisions(events: &[Event]) -> Vec<(EntityId, CollisionTarget)> {
    events
        .iter()
        .filter_map(|event| match *event {
            Event::Collision {
                actor_id, other, ..
            } => Some((actor_id, other)),
            _ => None,
        })
        .collect()
}

#[test]
fn rests_on_its_suspension_without_drifting() {
    let spec = VehicleSpec::default();
    for yaw in [0.0, 1.0] {
        let mut sim = flat();
        let pose = Pose {
            x: 3.0,
            y: -2.0,
            z: spec.rest_height() + 0.1,
            yaw,
        };
        let id = spawn_at(&mut sim, pose);
        let mut events = run(&mut sim, 3 * SECOND);
        let settled = entity(&sim, id);
        events.extend(run(&mut sim, 20 * SECOND));
        let later = entity(&sim, id);

        assert!(
            (settled.pose.z - spec.rest_height()).abs() < 0.002,
            "z {} vz {} expected {}",
            settled.pose.z,
            settled.velocity.linear[2],
            spec.rest_height()
        );
        assert!((later.pose.x - pose.x).abs() < 0.01, "x {}", later.pose.x);
        assert!((later.pose.y - pose.y).abs() < 0.01, "y {}", later.pose.y);
        assert!((later.pose.z - settled.pose.z).abs() < 1e-3);
        assert!((later.pose.yaw - yaw).abs() < 1e-3);
        assert!(later.orientation.x.abs() < 1e-3 && later.orientation.y.abs() < 1e-3);
        assert!(speed(&later) < 1e-3, "speed {}", speed(&later));
        assert_eq!(collisions(&events), []);
    }
}

#[test]
fn accelerates_along_its_heading() {
    for (yaw, forward) in [(0.0, [1.0, 0.0]), (FRAC_PI_2, [0.0, 1.0])] {
        let mut sim = flat();
        let id = spawn(&mut sim, 0.0, 0.0, yaw);
        drive(&mut sim, id, FORWARD);
        run(&mut sim, 3 * SECOND);
        let car = entity(&sim, id);
        let along = car.pose.x * forward[0] + car.pose.y * forward[1];
        let across = car.pose.y * forward[0] - car.pose.x * forward[1];
        // 6 kN on 1500 kg is at most 4 m/s², so at most 18 m in 3 s.
        assert!((12.0..18.5).contains(&along), "along {along}");
        assert!(across.abs() < 0.05, "across {across}");
        assert!((9.0..12.1).contains(&speed(&car)), "speed {}", speed(&car));
        assert!((car.pose.yaw - yaw).abs() < 0.01);
    }
}

#[test]
fn neutral_gear_ignores_the_throttle() {
    let mut sim = flat();
    let id = spawn(&mut sim, 0.0, 0.0, 0.0);
    drive(&mut sim, id, Drive { gear: 0, ..FORWARD });
    run(&mut sim, 3 * SECOND);
    assert!(entity(&sim, id).pose.x.abs() < 0.01);
}

#[test]
fn brakes_to_a_stop_and_stays_stopped() {
    let mut sim = flat();
    let id = spawn(&mut sim, 0.0, 0.0, 0.0);
    drive(&mut sim, id, FORWARD);
    run(&mut sim, 4 * SECOND);
    let before = entity(&sim, id);
    let v = speed(&before);
    // Throttle stays down: the brake overrides it.
    drive(
        &mut sim,
        id,
        Drive {
            brake: 1.0,
            ..FORWARD
        },
    );
    run(&mut sim, 4 * SECOND);
    let stopped = entity(&sim, id);
    run(&mut sim, 2 * SECOND);
    let held = entity(&sim, id);

    assert!(speed(&stopped) < 0.05, "speed {}", speed(&stopped));
    assert!((held.pose.x - stopped.pose.x).abs() < 0.01);
    // 12 kN on 1500 kg is 8 m/s²; allow 25 % around the ideal distance.
    let ideal = v * v / (2.0 * 8.0);
    let distance = stopped.pose.x - before.pose.x;
    assert!(
        (0.75 * ideal..1.25 * ideal).contains(&distance),
        "stopped in {distance} m from {v} m/s, ideal {ideal}"
    );
}

#[test]
fn positive_steer_turns_left_and_negative_turns_right() {
    for steer in [0.5, -0.5] {
        let mut sim = flat();
        let id = spawn(&mut sim, 0.0, 0.0, 0.0);
        drive(
            &mut sim,
            id,
            Drive {
                throttle: 0.3,
                steer,
                ..FORWARD
            },
        );
        run(&mut sim, 3 * SECOND);
        let car = entity(&sim, id);
        let side = f64::signum(steer);
        assert!(car.pose.y * side > 0.5, "y {}", car.pose.y);
        assert!(car.pose.yaw * side > 0.2, "yaw {}", car.pose.yaw);
        assert!(car.velocity.angular[2] * side > 0.1);
    }
}

#[test]
fn reverse_gear_goes_backwards_even_after_a_long_idle() {
    let mut sim = flat();
    let id = spawn(&mut sim, 0.0, 0.0, 0.0);
    run(&mut sim, 10 * SECOND);
    drive(
        &mut sim,
        id,
        Drive {
            gear: -1,
            ..FORWARD
        },
    );
    run(&mut sim, 3 * SECOND);
    let car = entity(&sim, id);
    assert!(car.pose.x < -4.0, "x {}", car.pose.x);
    assert!(car.velocity.linear[0] < -3.0);
    // Reverse force fades out at 8 m/s.
    run(&mut sim, 20 * SECOND);
    let v = entity(&sim, id).velocity.linear[0];
    assert!((-8.1..-7.0).contains(&v), "reverse speed {v}");
}

/// A thin wall whose near face is at `x = face`.
fn wall(face: f64) -> Scene {
    Scene {
        obstacles: vec![BoxObstacle {
            center: [face + 0.1, 0.0, 1.0],
            half_extents: [0.1, 5.0, 1.0],
            yaw: 0.0,
        }],
    }
}

#[test]
fn hitting_an_obstacle_raises_an_event_and_does_not_pass_through() {
    // A short run-up and one long enough to arrive above 30 m/s.
    for face in [20.0, 250.0] {
        let mut sim = sim(&wall(face));
        let id = spawn(&mut sim, 0.0, 0.0, 0.0);
        drive(&mut sim, id, FORWARD);
        let mut events = Vec::new();
        let mut top_speed = 0.0_f64;
        for _ in 0..15 * SECOND {
            events.extend(sim.step());
            let car = entity(&sim, id);
            top_speed = top_speed.max(speed(&car));
            let front = car.pose.x + VehicleSpec::default().chassis_half_extents[0];
            assert!(front < face + 0.2, "front {front} passed the wall {face}");
        }
        assert!(face < 100.0 || top_speed > 30.0, "top speed {top_speed}");
        assert!(
            collisions(&events).contains(&(id, CollisionTarget::Obstacle { index: 0 })),
            "{events:?}"
        );
    }
}

#[test]
fn a_collision_between_vehicles_is_reported_once_per_contact() {
    let mut sim = flat();
    let parked = spawn(&mut sim, 15.0, 0.0, 0.0);
    let moving = spawn(&mut sim, 0.0, 0.0, 0.0);
    drive(&mut sim, moving, FORWARD);
    let mut first = Vec::new();
    for _ in 0..5 * SECOND {
        first = collisions(&sim.step());
        if !first.is_empty() {
            break;
        }
    }
    let expected = (parked, CollisionTarget::Actor { actor_id: moving });
    assert_eq!(first, [expected]);
    // The contact persisting does not raise it again on the next tick.
    assert_eq!(collisions(&sim.step()), []);
    assert!(entity(&sim, parked).pose.x > 15.0);
}

#[test]
fn a_destroyed_vehicle_no_longer_collides() {
    let mut sim = flat();
    let parked = spawn(&mut sim, 15.0, 0.0, 0.0);
    let moving = spawn(&mut sim, 0.0, 0.0, 0.0);
    sim.apply(Command::Destroy { actor_id: parked }).unwrap();
    drive(&mut sim, moving, FORWARD);
    let events = run(&mut sim, 4 * SECOND);
    assert_eq!(collisions(&events), []);
    assert!(entity(&sim, moving).pose.x > 20.0);
}

#[test]
fn a_hard_landing_reports_the_chassis_touching_the_ground() {
    let mut sim = flat();
    let pose = Pose {
        z: 10.0,
        ..Pose::default()
    };
    let id = spawn_at(&mut sim, pose);
    let events = run(&mut sim, 5 * SECOND);
    assert!(collisions(&events).contains(&(id, CollisionTarget::Ground)));
    let car = entity(&sim, id);
    assert!((car.pose.z - VehicleSpec::default().rest_height()).abs() < 0.05);
}

#[test]
fn the_ground_extends_far_from_the_origin() {
    let mut sim = flat();
    let id = spawn(&mut sim, 250_000.0, -250_000.0, 0.0);
    let car = entity(&sim, id);
    assert!((car.pose.z - VehicleSpec::default().rest_height()).abs() < 0.02);
}

/// Several vehicles that drive, steer, brake, reverse and crash.
fn scripted_run() -> Vec<String> {
    let mut sim = sim(&wall(25.0));
    let ids = [
        spawn(&mut sim, 0.0, 0.0, 0.0),
        spawn(&mut sim, 0.0, 6.0, 0.3),
        spawn(&mut sim, 12.0, 0.0, 0.0),
    ];
    (0..8 * SECOND)
        .map(|tick| {
            if tick % 90 == 0 {
                for (index, &id) in ids.iter().enumerate() {
                    let phase = tick / 90 + index as u32;
                    let command = Drive {
                        throttle: 0.8,
                        brake: if phase % 4 == 3 { 0.5 } else { 0.0 },
                        steer: f64::from(phase % 3) * 0.2 - 0.2,
                        gear: if phase % 5 == 4 { -1 } else { 1 },
                    };
                    drive(&mut sim, id, command);
                }
            }
            sim.step();
            serde_json::to_string(&sim.snapshot()).unwrap()
        })
        .collect()
}

#[test]
fn same_seed_and_commands_give_bit_identical_snapshots() {
    // JSON with float round-tripping distinguishes every finite f64 bit pattern.
    let (first, second) = (scripted_run(), scripted_run());
    assert!(
        first.iter().any(|s| s.contains(r#""type":"collision""#)),
        "the script should include a crash"
    );
    for (tick, (a, b)) in first.iter().zip(&second).enumerate() {
        assert_eq!(a, b, "diverged at step {tick}");
    }
    assert_eq!(first.len(), second.len());
}

#[test]
fn invalid_specs_are_rejected() {
    type Corrupt = fn(&mut VehicleSpec);
    let cases: [(&str, Corrupt); 12] = [
        ("mass_kg", |s| s.mass_kg = 0.0),
        ("mass_kg", |s| s.mass_kg = f64::NAN),
        ("chassis_half_extents", |s| s.chassis_half_extents[1] = -1.0),
        ("wheel_radius", |s| s.wheel_radius = f64::INFINITY),
        ("suspension_stiffness", |s| s.suspension_stiffness = 0.0),
        ("max_suspension_travel", |s| s.max_suspension_travel = 1.0),
        // Too soft to hold the car within its travel.
        ("suspension_stiffness", |s| s.suspension_stiffness = 5.0),
        ("max_suspension_force", |s| s.max_suspension_force = 1_000.0),
        ("max_brake_force", |s| s.max_brake_force = -1.0),
        ("max_speed", |s| s.max_speed = 0.0),
        ("max_steer_angle", |s| s.max_steer_angle = 2.0),
        // The chassis would rest below the ground.
        ("mount_height", |s| s.mount_height = 1.0),
    ];
    for (expected, corrupt) in cases {
        let mut spec = VehicleSpec::default();
        corrupt(&mut spec);
        match Simulation::new(WorldConfig::new(0), spec, &Scene::default()) {
            Err(PhysicsError::InvalidSpec { field, .. }) => assert_eq!(field, expected),
            Err(other) => panic!("{expected}: {other}"),
            Ok(_) => panic!("{expected}: accepted"),
        }
    }
    assert_eq!(VehicleSpec::default().validate(), Ok(()));
}

#[test]
fn invalid_obstacles_are_rejected() {
    for corrupt in [f64::NAN, 0.0, -1.0] {
        let mut scene = wall(10.0);
        scene.obstacles[0].half_extents[2] = corrupt;
        let result = Simulation::new(WorldConfig::new(0), VehicleSpec::default(), &scene);
        assert_eq!(
            result.err(),
            Some(PhysicsError::InvalidObstacle { index: 0 })
        );
    }
}

#[test]
fn timesteps_too_long_for_the_suspension_are_rejected() {
    let mut config = WorldConfig::new(0);
    config.timestep = Timestep::from_seconds(0.5).unwrap();
    let result = Simulation::new(config, VehicleSpec::default(), &Scene::default());
    assert!(matches!(
        result.err(),
        Some(PhysicsError::UnstableTimestep { .. })
    ));
}

#[test]
fn other_supported_timesteps_drive_normally() {
    for seconds in [1.0 / 30.0, 1.0 / 120.0] {
        let mut config = WorldConfig::new(0);
        config.timestep = Timestep::from_seconds(seconds).unwrap();
        let mut sim = Simulation::new(config, VehicleSpec::default(), &Scene::default()).unwrap();
        let pose = Pose {
            z: VehicleSpec::default().rest_height(),
            ..Pose::default()
        };
        let id = spawn_at(&mut sim, pose);
        drive(&mut sim, id, FORWARD);
        run(&mut sim, (3.0 / seconds).round() as u32);
        let car = entity(&sim, id);
        assert!((12.0..18.5).contains(&car.pose.x), "x {}", car.pose.x);
    }
}

/// Tyre side forces are applied close to the centre of mass height along the
/// controller's "up" axis. If that axis were left at its Y-up default, they
/// would act at ground level and the body would lean far more in a bend.
#[test]
fn cornering_leans_the_body_only_slightly_outwards() {
    let mut sim = flat();
    let id = spawn(&mut sim, 0.0, 0.0, 0.0);
    drive(&mut sim, id, FORWARD);
    run(&mut sim, 3 * SECOND);
    drive(
        &mut sim,
        id,
        Drive {
            throttle: 0.2,
            steer: 0.2,
            ..FORWARD
        },
    );
    run(&mut sim, 2 * SECOND);
    let q = entity(&sim, id).orientation;
    let roll = (2.0 * (q.w * q.x + q.y * q.z)).atan2(1.0 - 2.0 * (q.x * q.x + q.y * q.y));
    // Turning left, the body rolls right side down: positive about +X.
    assert!((0.001..0.02).contains(&roll), "roll {roll}");
}

#[test]
fn destroying_the_vehicle_under_another_leaves_no_stale_support() {
    let spec = VehicleSpec::default();
    let mut sim = flat();
    let below = spawn(&mut sim, 0.0, 0.0, 0.0);
    let above = spawn_at(
        &mut sim,
        Pose {
            z: spec.rest_height() + 1.6,
            ..Pose::default()
        },
    );
    run(&mut sim, 2 * SECOND);
    assert!(entity(&sim, above).pose.z > spec.rest_height() + 0.5);
    sim.apply(Command::Destroy { actor_id: below }).unwrap();
    run(&mut sim, 3 * SECOND);
    let z = entity(&sim, above).pose.z;
    assert!((z - spec.rest_height()).abs() < 0.05, "z {z}");
}

/// Drives a short swerve, which excites roll and pitch, then brakes and reports
/// the largest linear and angular speeds seen during the last two seconds.
fn residual_motion_after_a_swerve(spec: VehicleSpec, timestep: f64) -> (f64, f64) {
    let mut config = WorldConfig::new(0);
    config.timestep = Timestep::from_seconds(timestep).unwrap();
    let mut sim = Simulation::new(config, spec, &Scene::default()).unwrap();
    let second = (1.0 / timestep).round() as u32;
    let pose = Pose {
        z: spec.rest_height() + 0.05,
        ..Pose::default()
    };
    let id = spawn_at(&mut sim, pose);
    let swerve = Drive {
        throttle: 0.5,
        steer: 0.4,
        ..FORWARD
    };
    drive(&mut sim, id, swerve);
    run(&mut sim, second);
    let stop = Drive {
        brake: 0.6,
        ..FORWARD
    };
    drive(&mut sim, id, stop);
    run(&mut sim, 6 * second);
    let mut worst = (0.0_f64, 0.0_f64);
    for _ in 0..2 * second {
        sim.step();
        let car = entity(&sim, id);
        let [x, y, z] = car.velocity.angular;
        worst.0 = worst.0.max(speed(&car));
        worst.1 = worst.1.max((x * x + y * y + z * z).sqrt());
    }
    worst
}

/// Roll and pitch react faster than heave when the wheels sit far from the
/// centre of mass compared with the size of the chassis.
#[test]
fn wheel_layouts_that_oscillate_at_this_timestep_are_rejected() {
    type Widen = fn(&mut VehicleSpec);
    let cases: [Widen; 3] = [
        |s| s.track = 4.0,
        |s| s.track = 5.0,
        // Short and wide, so that pitch is the fastest mode.
        |s| {
            s.chassis_half_extents = [0.5, 3.0, 0.1];
            s.wheelbase = 5.0;
        },
    ];
    for widen in cases {
        let mut spec = VehicleSpec::default();
        widen(&mut spec);
        let result = Simulation::new(WorldConfig::new(0), spec, &Scene::default());
        assert!(
            matches!(result.err(), Some(PhysicsError::UnstableTimestep { .. })),
            "track {} wheelbase {}",
            spec.track,
            spec.wheelbase
        );
    }
}

/// The tyre model corrects a fixed share of the sideways speed on every step, so
/// these chatter at any timestep.
#[test]
fn wheel_layouts_whose_tyres_chatter_are_rejected() {
    type Corrupt = fn(&mut VehicleSpec);
    let cases: [(&str, Corrupt); 3] = [
        ("wheelbase", |s| s.wheelbase = 5.0),
        ("wheelbase", |s| s.chassis_half_extents[0] = 0.9),
        ("chassis_half_extents", |s| {
            s.chassis_half_extents = [2.2, 0.2, 0.1];
        }),
    ];
    for (expected, corrupt) in cases {
        let mut spec = VehicleSpec::default();
        corrupt(&mut spec);
        match spec.validate() {
            Err(PhysicsError::InvalidSpec { field, .. }) => assert_eq!(field, expected),
            other => panic!("{expected}: {other:?}"),
        }
    }
}

/// The longest timestep accepted for `spec`, as reported by the rejection.
fn longest_accepted_timestep(spec: VehicleSpec) -> f64 {
    let mut config = WorldConfig::new(0);
    config.timestep = Timestep::from_seconds(1.0).unwrap();
    match Simulation::new(config, spec, &Scene::default()) {
        Err(PhysicsError::UnstableTimestep { max_seconds, .. }) => max_seconds,
        other => panic!("{:?}", other.err()),
    }
}

#[test]
fn every_accepted_timestep_comes_to_rest_after_a_swerve() {
    type Shape = fn(&mut VehicleSpec);
    let shapes: [Shape; 7] = [
        |_| {},
        |s| s.track = 4.0,
        |s| s.track = 5.0,
        |s| {
            s.chassis_half_extents = [0.5, 3.0, 0.1];
            s.wheelbase = 5.0;
        },
        // Close to the limits of the tyre rule.
        |s| s.wheelbase = 4.0,
        |s| s.chassis_half_extents = [2.2, 0.5, 0.3],
        |s| {
            s.wheelbase = 7.0;
            s.side_friction_stiffness = 0.3;
        },
    ];
    for shape in shapes {
        let mut spec = VehicleSpec::default();
        shape(&mut spec);
        let timestep = longest_accepted_timestep(spec).min(1.0 / 60.0);
        let (linear, angular) = residual_motion_after_a_swerve(spec, timestep);
        assert!(
            linear < 0.01 && angular < 0.01,
            "track {} wheelbase {} chassis {:?} dt {timestep}: {linear} m/s, {angular} rad/s",
            spec.track,
            spec.wheelbase,
            spec.chassis_half_extents
        );
    }
}

/// Metres covered in three seconds of full throttle on slippery tyres, where
/// the load on the driven wheels limits the drive.
fn slippery_launch(drive_layout: DriveLayout) -> f64 {
    let spec = VehicleSpec {
        tyre_friction: 0.2,
        max_engine_force: 20_000.0,
        drive: drive_layout,
        ..VehicleSpec::default()
    };
    let mut sim = Simulation::new(WorldConfig::new(1), spec, &Scene::default()).unwrap();
    let pose = Pose {
        z: spec.rest_height(),
        ..Pose::default()
    };
    let id = spawn_at(&mut sim, pose);
    run(&mut sim, SECOND);
    drive(&mut sim, id, FORWARD);
    run(&mut sim, 3 * SECOND);
    let car = entity(&sim, id);
    assert!(car.pose.y.abs() < 0.05, "y {}", car.pose.y);
    car.pose.x
}

#[test]
fn each_drive_layout_pushes_through_its_own_wheels() {
    let front = slippery_launch(DriveLayout::Front);
    let rear = slippery_launch(DriveLayout::Rear);
    let all = slippery_launch(DriveLayout::All);
    // Accelerating moves load from the front axle to the rear one.
    assert!(front > 1.0, "front {front}");
    assert!(rear > 1.05 * front, "rear {rear} front {front}");
    // Two axles grip about twice as much as one.
    assert!(all > 1.5 * rear, "all {all} rear {rear}");
}
