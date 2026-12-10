use sim_core::Control;
use sim_net::arena::Arena;
use sim_net::protocol::VehicleState;

fn driver(throttle: f32, brake: f32) -> VehicleState {
    VehicleState {
        seq: 0,
        tick: 0,
        position: [0.0; 3],
        orientation: [0.0, 0.0, 0.0, 1.0],
        linear: [0.0; 3],
        angular: [0.0; 3],
        throttle,
        brake,
        steer: 0.0,
        gear: 1,
    }
}

#[test]
fn two_vehicles_driving_at_each_other_touch_and_the_contact_is_reported() {
    let mut arena = Arena::new(1, -15.0, 0.0, 0.0).unwrap();
    assert!(arena.place_replica(15.0, 0.0, std::f64::consts::PI));
    let mut first = None;
    for tick in 0..900 {
        let brake: f64 = if tick > 300 { 1.0 } else { 0.0 };
        arena.drive_own(Control {
            throttle: if brake > 0.0 { 0.0 } else { 0.6 },
            brake,
            steer: 0.0,
            gear: 1,
        });
        arena.drive_replica(&driver(if brake > 0.0 { 0.0 } else { 0.6 }, brake as f32));
        if arena.step() && first.is_none() {
            first = Some(tick);
        }
    }
    assert!(first.is_some(), "the vehicles never touched");
    let own = arena.entity(arena.own).unwrap();
    let replica = arena.entity(arena.replica.unwrap()).unwrap();
    assert!(own.pose.x < replica.pose.x, "they went through each other");
}

#[test]
fn a_replica_that_does_not_fit_is_refused() {
    let mut arena = Arena::new(1, 0.0, 0.0, 0.0).unwrap();
    assert!(!arena.place_replica(0.5, 0.0, 0.0));
    assert!(arena.replica.is_none());
}
