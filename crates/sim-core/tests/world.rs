use sim_core::{
    BodyState, Collision, CollisionTarget, Command, CommandOutcome, Control, Dynamics,
    DynamicsStep, EntityId, EntitySnapshot, Event, InputCommand, MAX_COORDINATE, MAX_QUEUED_INPUTS,
    Orientation, Pose, SimError, SimRng, Timestep, Velocity, World, WorldConfig, WorldSnapshot,
};

fn world() -> World {
    World::new(WorldConfig::new(7))
}

fn spawn(world: &mut World) -> EntityId {
    match world.apply(Command::Spawn {
        pose: Pose::default(),
    }) {
        Ok(CommandOutcome::Spawned { actor_id }) => actor_id,
        other => panic!("spawn failed: {other:?}"),
    }
}

fn input(tick: u64, actor_id: EntityId) -> InputCommand {
    InputCommand {
        tick,
        actor_id,
        throttle: 0.5,
        brake: 0.0,
        steer: -0.25,
        gear: 1,
    }
}

#[test]
fn default_timestep_is_one_sixtieth_and_time_follows_ticks() {
    let mut world = world();
    assert_eq!(world.snapshot().timestep.seconds(), 1.0 / 60.0);
    assert_eq!(world.tick(), 0);
    for _ in 0..120 {
        world.step();
    }
    assert_eq!(world.tick(), 120);
    assert_eq!(world.time_seconds(), 120.0 * (1.0 / 60.0));
}

#[test]
fn timestep_is_configurable() {
    let mut config = WorldConfig::new(0);
    config.timestep = Timestep::from_seconds(0.05).unwrap();
    let mut world = World::new(config);
    world.step();
    world.step();
    assert_eq!(world.time_seconds(), 0.1);
}

#[test]
fn invalid_timesteps_are_rejected_including_from_serialized_config() {
    for seconds in [0.0, -0.1, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            Timestep::from_seconds(seconds),
            Err(SimError::InvalidTimestep(_))
        ));
    }
    assert!(serde_json::from_str::<WorldConfig>(r#"{"seed":1,"timestep":0.0}"#).is_err());
    let config: WorldConfig = serde_json::from_str(r#"{"seed":1}"#).unwrap();
    assert_eq!(config, WorldConfig::new(1));
}

#[test]
fn ids_are_stable_and_never_reused() {
    let mut world = world();
    let first = spawn(&mut world);
    let second = spawn(&mut world);
    world.apply(Command::Destroy { actor_id: first }).unwrap();
    let third = spawn(&mut world);
    assert!(first < second && second < third);
    let ids: Vec<_> = world.snapshot().entities.iter().map(|e| e.id).collect();
    assert_eq!(ids, [second, third]);
}

#[test]
fn unknown_entities_are_typed_errors() {
    let mut world = world();
    let ghost = EntityId(99);
    assert_eq!(
        world.apply(Command::Destroy { actor_id: ghost }),
        Err(SimError::UnknownEntity(ghost))
    );
    assert_eq!(
        world.apply(Command::Input(input(0, ghost))),
        Err(SimError::UnknownEntity(ghost))
    );
}

#[test]
fn non_finite_poses_are_rejected() {
    let mut world = world();
    let pose = Pose {
        yaw: f64::NAN,
        ..Pose::default()
    };
    assert_eq!(
        world.apply(Command::Spawn { pose }),
        Err(SimError::InvalidPose)
    );
    assert!(world.snapshot().entities.is_empty());
}

#[test]
fn out_of_range_inputs_are_rejected() {
    let mut world = world();
    let actor = spawn(&mut world);
    type Corrupt = fn(&mut InputCommand);
    let cases: [(&str, Corrupt); 5] = [
        ("throttle", |c| c.throttle = 1.5),
        ("throttle", |c| c.throttle = f64::NAN),
        ("brake", |c| c.brake = -0.1),
        ("steer", |c| c.steer = -1.01),
        ("gear", |c| c.gear = -2),
    ];
    for (expected, corrupt) in cases {
        let mut command = input(0, actor);
        corrupt(&mut command);
        match world.apply(Command::Input(command)) {
            Err(SimError::InvalidInput { field, .. }) => assert_eq!(field, expected),
            other => panic!("{expected}: {other:?}"),
        }
    }
}

#[test]
fn inputs_apply_at_their_tick_and_are_held() {
    let mut world = world();
    let actor = spawn(&mut world);
    let outcome = world.apply(Command::Input(input(2, actor)));
    assert_eq!(outcome, Ok(CommandOutcome::InputQueued));
    let held = Control {
        throttle: 0.5,
        brake: 0.0,
        steer: -0.25,
        gear: 1,
    };
    let control = |world: &World| world.snapshot().entities[0].control;
    world.step();
    world.step();
    assert_eq!(control(&world), Control::default());
    world.step();
    assert_eq!(control(&world), held);
    world.step();
    assert_eq!(control(&world), held);
}

#[test]
fn stale_inputs_are_rejected() {
    let mut world = world();
    let actor = spawn(&mut world);
    world.step();
    assert_eq!(
        world.apply(Command::Input(input(0, actor))),
        Err(SimError::StaleInput {
            command_tick: 0,
            current_tick: 1
        })
    );
}

#[test]
fn destroying_an_actor_discards_its_queued_inputs() {
    let mut world = world();
    let actor = spawn(&mut world);
    world.apply(Command::Input(input(1, actor))).unwrap();
    world.apply(Command::Destroy { actor_id: actor }).unwrap();
    world.step();
    world.step();
    assert!(world.snapshot().entities.is_empty());
}

#[test]
fn destroying_an_actor_keeps_the_inputs_queued_for_others() {
    let mut world = world();
    let doomed = spawn(&mut world);
    let survivor = spawn(&mut world);
    world.apply(Command::Input(input(1, doomed))).unwrap();
    world.apply(Command::Input(input(1, survivor))).unwrap();
    world.apply(Command::Destroy { actor_id: doomed }).unwrap();
    world.step();
    world.step();
    let entities = world.snapshot().entities;
    assert_eq!(entities.len(), 1);
    assert_eq!(entities[0].id, survivor);
    assert_eq!(entities[0].control.throttle, 0.5);
}

#[test]
fn a_second_input_for_the_same_actor_and_tick_replaces_the_first() {
    let mut world = world();
    let actor = spawn(&mut world);
    world.apply(Command::Input(input(0, actor))).unwrap();
    let second = InputCommand {
        throttle: 0.0,
        brake: 0.75,
        steer: 0.5,
        gear: 2,
        ..input(0, actor)
    };
    world.apply(Command::Input(second)).unwrap();
    world.step();
    assert_eq!(
        world.snapshot().entities[0].control,
        Control {
            throttle: 0.0,
            brake: 0.75,
            steer: 0.5,
            gear: 2,
        }
    );
}

#[test]
fn inputs_on_the_inclusive_boundaries_are_accepted() {
    let mut world = world();
    let actor = spawn(&mut world);
    type Edge = fn(&mut InputCommand);
    let cases: [Edge; 7] = [
        |c| c.throttle = 1.0,
        |c| c.brake = 1.0,
        |c| c.steer = 1.0,
        |c| c.steer = -1.0,
        |c| c.gear = -1,
        |c| c.gear = 0,
        |c| (c.throttle, c.brake) = (0.0, 0.0),
    ];
    for (index, edge) in cases.into_iter().enumerate() {
        let mut command = input(0, actor);
        edge(&mut command);
        assert_eq!(
            world.apply(Command::Input(command)),
            Ok(CommandOutcome::InputQueued),
            "case {index}"
        );
    }
}

#[test]
fn step_publishes_lifecycle_events_once() {
    let mut world = world();
    let actor = spawn(&mut world);
    world.apply(Command::Destroy { actor_id: actor }).unwrap();
    let expected = vec![
        Event::Spawned {
            tick: 0,
            actor_id: actor,
        },
        Event::Destroyed {
            tick: 0,
            actor_id: actor,
        },
    ];
    assert_eq!(world.step(), expected);
    assert_eq!(world.snapshot().events, expected);
    assert!(world.step().is_empty());
    assert!(world.snapshot().events.is_empty());
}

#[test]
fn rng_matches_splitmix64_reference_vectors() {
    let mut rng = SimRng::new(0);
    assert_eq!(rng.next_u64(), 0xe220_a839_7b1d_cdaf);
    assert_eq!(rng.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    assert_eq!(rng.next_u64(), 0x06c4_5d18_8009_454f);
}

fn run(seed: u64) -> Vec<WorldSnapshot> {
    let mut world = World::new(WorldConfig::new(seed));
    let actor = spawn(&mut world);
    world.apply(Command::Input(input(1, actor))).unwrap();
    (0..5)
        .map(|_| {
            let x = (world.rng_mut().next_u64() % 100) as f64;
            let pose = Pose {
                x,
                ..Pose::default()
            };
            world.apply(Command::Spawn { pose }).unwrap();
            world.step();
            world.snapshot()
        })
        .collect()
}

#[test]
fn same_seed_and_commands_give_identical_snapshots() {
    assert_eq!(run(42), run(42));
    // Snapshots also record `seed` and `rng_state`, which differ by construction;
    // only the entities show that the seed reached the simulated state.
    let entities = |seed| {
        let snapshots = run(seed).into_iter();
        snapshots.map(|s| s.entities).collect::<Vec<_>>()
    };
    assert_ne!(entities(42), entities(43));
}

#[test]
fn snapshots_and_commands_round_trip_through_json() {
    let snapshot = run(42).pop().unwrap();
    let json = serde_json::to_string(&snapshot).unwrap();
    assert_eq!(
        serde_json::from_str::<WorldSnapshot>(&json).unwrap(),
        snapshot
    );

    let command = Command::Input(input(3, EntityId(1)));
    let json = serde_json::to_string(&command).unwrap();
    assert!(json.contains(r#""type":"input""#), "{json}");
    assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
}

#[test]
fn the_future_input_queue_is_bounded() {
    let mut world = world();
    let actor = spawn(&mut world);
    for tick in 0..MAX_QUEUED_INPUTS as u64 {
        world.apply(Command::Input(input(tick, actor))).unwrap();
    }
    let overflow = Command::Input(input(MAX_QUEUED_INPUTS as u64, actor));
    assert_eq!(
        world.apply(overflow),
        Err(SimError::InputQueueFull {
            limit: MAX_QUEUED_INPUTS
        })
    );
    // Replacing a queued input needs no room.
    assert_eq!(
        world.apply(Command::Input(input(0, actor))),
        Ok(CommandOutcome::InputQueued)
    );
    // Consuming one frees one slot.
    world.step();
    assert_eq!(world.apply(overflow), Ok(CommandOutcome::InputQueued));
}

/// Moves every actor to a fixed place and reports what it was given.
#[derive(Default)]
struct Scripted {
    seen: Vec<(f64, Vec<EntitySnapshot>)>,
}

impl Dynamics for Scripted {
    fn step(&mut self, timestep: Timestep, actors: &[EntitySnapshot]) -> DynamicsStep {
        self.seen.push((timestep.seconds(), actors.to_vec()));
        DynamicsStep {
            bodies: actors
                .iter()
                .map(|actor| BodyState {
                    actor_id: actor.id,
                    position: [1.0, 2.0, 3.0],
                    orientation: Orientation::from_yaw(0.5),
                    velocity: Velocity {
                        linear: [4.0, 0.0, 0.0],
                        angular: [0.0, 0.0, 5.0],
                    },
                })
                .collect(),
            collisions: actors
                .iter()
                .map(|actor| Collision {
                    actor_id: actor.id,
                    other: CollisionTarget::Obstacle { index: 0 },
                })
                .collect(),
        }
    }
}

#[test]
fn dynamics_receive_due_controls_and_their_results_enter_the_snapshot() {
    let mut world = world();
    let actor = spawn(&mut world);
    world.apply(Command::Input(input(0, actor))).unwrap();
    let mut dynamics = Scripted::default();
    let events = world.step_with(&mut dynamics);

    let (dt, seen) = &dynamics.seen[0];
    assert_eq!(*dt, 1.0 / 60.0);
    assert_eq!(seen[0].control.throttle, 0.5);

    let entity = world.snapshot().entities[0];
    assert_eq!(
        (entity.pose.x, entity.pose.y, entity.pose.z),
        (1.0, 2.0, 3.0)
    );
    assert!((entity.pose.yaw - 0.5).abs() < 1e-12);
    assert_eq!(entity.orientation, Orientation::from_yaw(0.5));
    assert_eq!(entity.velocity.linear, [4.0, 0.0, 0.0]);
    assert_eq!(entity.velocity.angular, [0.0, 0.0, 5.0]);

    let collision = Event::Collision {
        tick: 0,
        actor_id: actor,
        other: CollisionTarget::Obstacle { index: 0 },
    };
    assert_eq!(events.last(), Some(&collision));
    assert_eq!(world.snapshot().events, events);
    let json = serde_json::to_string(&world.snapshot()).unwrap();
    assert_eq!(
        serde_json::from_str::<WorldSnapshot>(&json).unwrap(),
        world.snapshot()
    );
}

#[test]
fn a_spawned_actor_is_oriented_by_its_yaw_and_at_rest() {
    let mut world = world();
    let pose = Pose {
        yaw: 1.25,
        ..Pose::default()
    };
    world.apply(Command::Spawn { pose }).unwrap();
    let entity = world.snapshot().entities[0];
    assert!((entity.orientation.yaw() - 1.25).abs() < 1e-12);
    assert_eq!(entity.velocity, Velocity::default());
}

#[test]
fn absurdly_distant_poses_are_rejected() {
    let mut world = world();
    let pose = Pose {
        x: MAX_COORDINATE * 2.0,
        ..Pose::default()
    };
    assert_eq!(
        world.apply(Command::Spawn { pose }),
        Err(SimError::InvalidPose)
    );
}

/// The Critic's case: lifecycle commands without ever stepping.
#[test]
fn unreported_events_are_bounded() {
    let mut world = world();
    let mut refused = None;
    for _ in 0..100_000 {
        match world.apply(Command::Spawn {
            pose: Pose::default(),
        }) {
            Ok(CommandOutcome::Spawned { actor_id }) => {
                if let Err(error) = world.apply(Command::Destroy { actor_id }) {
                    refused = Some(error);
                    break;
                }
            }
            Ok(other) => panic!("{other:?}"),
            Err(error) => {
                refused = Some(error);
                break;
            }
        }
    }
    assert_eq!(
        refused,
        Some(SimError::EventQueueFull {
            limit: sim_core::MAX_PENDING_EVENTS
        })
    );
    // Stepping hands the events over and makes room again.
    assert_eq!(world.step().len(), sim_core::MAX_PENDING_EVENTS);
    spawn(&mut world);
}

#[test]
fn timesteps_below_the_minimum_are_rejected() {
    for seconds in [5e-324, 1e-300, 1e-9, 0.99 * sim_core::MIN_TIMESTEP] {
        assert!(
            matches!(
                Timestep::from_seconds(seconds),
                Err(SimError::InvalidTimestep(_))
            ),
            "{seconds}"
        );
    }
    Timestep::from_seconds(sim_core::MIN_TIMESTEP).unwrap();
}

#[test]
fn an_orientation_that_disagrees_with_the_heading_is_refused() {
    let mut world = World::new(WorldConfig::new(1));
    let pose = Pose {
        yaw: 1.0,
        ..Pose::default()
    };
    let scaled = Orientation {
        w: 2.0,
        ..Orientation::from_yaw(1.0)
    };
    for orientation in [
        Orientation::from_yaw(0.5),
        Orientation::from_yaw(1.0 + std::f64::consts::PI),
        scaled,
    ] {
        assert_eq!(
            world.spawn_oriented(pose, orientation),
            Err(SimError::InvalidPose)
        );
    }
    world
        .spawn_oriented(pose, Orientation::from_yaw(1.0))
        .unwrap();
}

#[test]
fn the_pitch_of_a_box_raises_its_forward_end_along_its_yaw() {
    let obstacle = sim_core::BoxObstacle {
        center: [0.0; 3],
        half_extents: [1.0; 3],
        yaw: std::f64::consts::FRAC_PI_2,
        pitch: 0.3,
        joined: false,
    };
    let q = obstacle.orientation();
    // The box's own +X in the world.
    let forward = [
        1.0 - 2.0 * (q.y * q.y + q.z * q.z),
        2.0 * (q.x * q.y + q.w * q.z),
        2.0 * (q.x * q.z - q.w * q.y),
    ];
    for (actual, expected) in forward.into_iter().zip([0.0, 0.3_f64.cos(), 0.3_f64.sin()]) {
        assert!((actual - expected).abs() < 1e-12, "{forward:?}");
    }
}
