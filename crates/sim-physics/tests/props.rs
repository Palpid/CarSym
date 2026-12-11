//! Props: boxes that the caller moves, which vehicles collide with.

use sim_core::{Command, CommandOutcome, EntityId, InputCommand, WorldConfig};
use sim_physics::{MAX_PROPS, PhysicsError, Prop, PropDrive, Scene, Simulation, VehicleSpec};

const CAR_HALF: [f64; 3] = [2.2, 0.9, 0.7];

fn sim() -> Simulation {
    Simulation::new(
        WorldConfig::new(1),
        VehicleSpec::default(),
        &Scene::default(),
    )
    .unwrap()
}

fn spawn(sim: &mut Simulation, x: f64, y: f64, yaw: f64) -> EntityId {
    let pose = sim.resting_pose(x, y, yaw, None);
    match sim.apply(Command::Spawn { pose }).unwrap() {
        CommandOutcome::Spawned { actor_id } => actor_id,
        other => panic!("{other:?}"),
    }
}

fn prop(id: u64, x: f64, y: f64, yaw: f64) -> Prop {
    Prop {
        id,
        half_extents: CAR_HALF,
        mass_kg: 1_200.0,
        drive: PropDrive::Kinematic {
            position: [x, y, CAR_HALF[2] - 0.1],
            yaw,
        },
    }
}

fn throttle(sim: &mut Simulation, actor_id: EntityId, throttle: f64) {
    sim.apply(Command::Input(InputCommand {
        tick: sim.tick(),
        actor_id,
        throttle,
        brake: 0.0,
        steer: 0.0,
        gear: 1,
    }))
    .unwrap();
}

#[test]
fn a_kinematic_prop_follows_its_targets_exactly() {
    let mut sim = sim();
    for tick in 1..=120 {
        let x = f64::from(tick) * 0.2;
        sim.set_props(&[prop(7, x, 3.0, 0.01 * f64::from(tick))])
            .unwrap();
        sim.step();
        let [state] = sim.prop_states().try_into().unwrap();
        assert!((state.position[0] - x).abs() < 1e-6, "tick {tick}");
        assert!((state.position[1] - 3.0).abs() < 1e-6);
        assert!((state.yaw - 0.01 * f64::from(tick)).abs() < 1e-6);
        assert!(!state.free);
    }
}

#[test]
fn a_prop_that_is_not_listed_is_removed() {
    let mut sim = sim();
    sim.set_props(&[prop(1, 0.0, 0.0, 0.0), prop(2, 10.0, 0.0, 0.0)])
        .unwrap();
    sim.step();
    assert_eq!(sim.prop_states().len(), 2);
    sim.set_props(&[prop(2, 10.0, 0.0, 0.0)]).unwrap();
    sim.step();
    let ids: Vec<u64> = sim.prop_states().iter().map(|s| s.id).collect();
    assert_eq!(ids, [2]);
    sim.set_props(&[]).unwrap();
    assert!(
        sim.prop_states().is_empty() || {
            sim.step();
            sim.prop_states().is_empty()
        }
    );
}

#[test]
fn props_are_bounded_and_validated_without_changing_anything() {
    let mut sim = sim();
    sim.set_props(&[prop(1, 0.0, 0.0, 0.0)]).unwrap();
    let too_many: Vec<Prop> = (0..=MAX_PROPS as u64)
        .map(|i| prop(i, 0.0, 0.0, 0.0))
        .collect();
    assert!(matches!(
        sim.set_props(&too_many),
        Err(PhysicsError::TooManyProps { .. })
    ));
    let mut bad = prop(2, 0.0, 0.0, 0.0);
    bad.half_extents[1] = 0.0;
    assert!(matches!(
        sim.set_props(&[prop(1, 0.0, 0.0, 0.0), bad]),
        Err(PhysicsError::InvalidProp { id: 2, .. })
    ));
    let mut nan = prop(3, 0.0, 0.0, 0.0);
    nan.drive = PropDrive::Kinematic {
        position: [f64::NAN, 0.0, 0.0],
        yaw: 0.0,
    };
    assert!(sim.set_props(&[nan]).is_err());
    let mut heavy = prop(4, 0.0, 0.0, 0.0);
    heavy.mass_kg = 0.0;
    assert!(sim.set_props(&[heavy]).is_err());
    assert!(
        sim.set_props(&[prop(5, 0.0, 0.0, 0.0), prop(5, 1.0, 0.0, 0.0)])
            .is_err()
    );
    // A new prop cannot start free, and a prop cannot change size.
    let mut free = prop(6, 0.0, 0.0, 0.0);
    free.drive = PropDrive::Free;
    assert!(sim.set_props(&[free]).is_err());
    let mut other_size = prop(1, 0.0, 0.0, 0.0);
    other_size.half_extents[0] = 1.0;
    assert!(sim.set_props(&[other_size]).is_err());
    // The refusals left the first prop alone.
    sim.step();
    let ids: Vec<u64> = sim.prop_states().iter().map(|s| s.id).collect();
    assert_eq!(ids, [1]);
}

/// A car at 10 m/s into a stationary kinematic car: the contact is reported
/// with an impulse, and the prop does not move.
#[test]
fn a_vehicle_that_hits_a_kinematic_prop_reports_the_impulse() {
    let mut sim = sim();
    let car = spawn(&mut sim, 0.0, 0.0, 0.0);
    let target = prop(9, 30.0, 0.0, 0.0);
    let mut hit = None;
    for tick in 0..(60 * 10) {
        sim.set_props(&[target]).unwrap();
        let speed = sim.snapshot().entities[0].velocity.linear[0];
        throttle(&mut sim, car, if speed < 10.0 { 1.0 } else { 0.0 });
        sim.step();
        if let Some(contact) = sim.prop_contacts().first() {
            hit = Some((tick, *contact));
            break;
        }
    }
    let (tick, contact) = hit.expect("the car must reach the prop");
    assert!(tick > 60, "it needs time to get there");
    assert_eq!(contact.prop_id, 9);
    assert_eq!(contact.actor_id, car);
    assert!(contact.impulse > 500.0, "impulse {}", contact.impulse);
    // Fixed boxes and the ground produce events; props do not.
    let events = sim.snapshot().events;
    assert!(
        events
            .iter()
            .all(|e| !matches!(e, sim_core::Event::Collision { .. })
                || matches!(
                    e,
                    sim_core::Event::Collision {
                        other: sim_core::CollisionTarget::Ground,
                        ..
                    }
                )),
        "{events:?}"
    );
    let state = sim.prop_states()[0];
    assert!((state.position[0] - 30.0).abs() < 1e-3);
}

/// Once free, the prop is pushed by the car, keeps no drive of its own and
/// slows to a stop by damping.
#[test]
fn a_free_prop_is_pushed_and_comes_to_rest() {
    let mut sim = sim();
    let car = spawn(&mut sim, 0.0, 0.0, 0.0);
    let kinematic = prop(9, 20.0, 0.0, 0.0);
    let mut freed = false;
    let mut pushed_to = 0.0_f64;
    for _ in 0..(60 * 30) {
        let mut shown = kinematic;
        if freed {
            shown.drive = PropDrive::Free;
        }
        sim.set_props(&[shown]).unwrap();
        let speed = sim.snapshot().entities[0].velocity.linear[0];
        throttle(&mut sim, car, if speed < 8.0 { 1.0 } else { 0.0 });
        sim.step();
        if !sim.prop_contacts().is_empty() {
            freed = true;
        }
        if freed {
            pushed_to = pushed_to.max(sim.prop_states()[0].position[0]);
        }
    }
    assert!(freed);
    let state = sim.prop_states()[0];
    assert!(state.free);
    assert!(pushed_to > 21.0, "pushed to {pushed_to}");
    let speed = state.velocity.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!(speed < 0.5, "still moving at {speed} m/s");
    // It stays on the ground: upright and not sunk.
    assert!(
        state.position[2] > 0.3 && state.position[2] < 1.5,
        "{:?}",
        state.position
    );
}

/// A free prop keeps the speed it had as a kinematic one.
#[test]
fn a_prop_keeps_its_speed_when_it_is_freed() {
    let mut sim = sim();
    for tick in 1..=30 {
        sim.set_props(&[prop(3, f64::from(tick) * 0.25, 0.0, 0.0)])
            .unwrap();
        sim.step();
    }
    let mut freed = prop(3, 0.0, 0.0, 0.0);
    freed.drive = PropDrive::Free;
    sim.set_props(&[freed]).unwrap();
    sim.step();
    let state = sim.prop_states()[0];
    assert!(state.free);
    // 0.25 m per tick, 15 m/s, a little less after one tick of damping.
    assert!(
        state.velocity[0] > 14.0 && state.velocity[0] <= 15.0 + 1e-6,
        "{:?}",
        state.velocity
    );
}

#[test]
fn runs_with_props_are_deterministic() {
    fn run() -> Vec<u64> {
        let mut sim = sim();
        let car = spawn(&mut sim, 0.0, 0.0, 0.0);
        let mut freed = false;
        let mut trace = Vec::new();
        for tick in 0..600 {
            let mut shown = prop(9, 25.0, 0.5, 0.0);
            if freed {
                shown.drive = PropDrive::Free;
            }
            let moving = prop(10, 80.0 - f64::from(tick) * 0.05, -3.0, 0.0);
            sim.set_props(&[shown, moving]).unwrap();
            throttle(&mut sim, car, if tick % 7 < 5 { 1.0 } else { 0.2 });
            sim.step();
            freed |= !sim.prop_contacts().is_empty();
            for s in sim.prop_states() {
                trace.extend(s.position.iter().map(|v| v.to_bits()));
            }
            let e = sim.snapshot().entities[0];
            trace.push(e.pose.x.to_bits());
        }
        trace
    }
    assert_eq!(run(), run());
}

/// The wheels of a vehicle do not roll on props: a car beside a prop is not
/// lifted by it.
#[test]
fn wheels_do_not_ride_on_props() {
    let mut sim = sim();
    let car = spawn(&mut sim, 0.0, 0.0, 0.0);
    let rest = sim.snapshot().entities[0].pose.z;
    // Under the car, a prop that its wheels would otherwise find.
    let mut under = prop(1, 0.0, 0.0, 0.0);
    under.half_extents = [3.0, 1.2, 0.3];
    under.drive = PropDrive::Kinematic {
        position: [0.0, 0.0, -0.2],
        yaw: 0.0,
    };
    for _ in 0..120 {
        sim.set_props(&[under]).unwrap();
        sim.step();
    }
    let z = sim
        .snapshot()
        .entities
        .iter()
        .find(|e| e.id == car)
        .unwrap()
        .pose
        .z;
    assert!((z - rest).abs() < 0.1, "z {z} rest {rest}");
}
