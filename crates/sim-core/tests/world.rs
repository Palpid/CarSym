use sim_core::{
    Command, CommandOutcome, Control, EntityId, Event, InputCommand, Pose, SimError, SimRng,
    Timestep, World, WorldConfig, WorldSnapshot,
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
    assert_ne!(run(42), run(43));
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
