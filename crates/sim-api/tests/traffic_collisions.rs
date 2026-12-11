//! Traffic that managed vehicles can hit: bodies near them, contacts, wrecks.

mod common;

use common::{api, ok};
use serde_json::{Value, json};
use sim_api::Api;

/// One straight road of 1 000 m along +X with a driving lane on each side. The
/// right lane (`-1`) runs along +X at y = -1.75.
fn straight(length: f64) -> String {
    format!(
        "<?xml version=\"1.0\"?><OpenDRIVE><header revMajor=\"1\" revMinor=\"6\" name=\"t\"/>\
         <road id=\"1\" length=\"{length}\" junction=\"-1\"><planView>\
         <geometry s=\"0\" x=\"0\" y=\"0\" hdg=\"0\" length=\"{length}\"><line/></geometry>\
         </planView><lanes><laneSection s=\"0\">\
         <left><lane id=\"1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></left>\
         <center><lane id=\"0\" type=\"none\"/></center>\
         <right><lane id=\"-1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></right>\
         </laneSection></lanes></road></OpenDRIVE>"
    )
}

fn world(api: &mut Api, length: f64) -> String {
    let created = ok(
        api,
        json!({"op": "create_world", "seed": 1, "map": {"xodr": straight(length)}}),
    );
    created["session_id"].as_str().unwrap().to_string()
}

fn advance(api: &mut Api, session: &str, ticks: u32) {
    ok(
        api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": ticks}),
    );
}

fn traffic(api: &mut Api, session: &str) -> Value {
    ok(api, json!({"op": "get_traffic", "session_id": session}))
}

fn spawn(api: &mut Api, session: &str, x: f64, y: f64) -> u64 {
    let request = json!({
        "op": "spawn_actor",
        "session_id": session,
        "at": {"pose": {"x": x, "y": y, "yaw": 0.0}},
    });
    ok(api, request)["actor_id"].as_u64().unwrap()
}

fn drive(api: &mut Api, session: &str, actor: u64, throttle: f64) {
    ok(
        api,
        json!({"op": "control_vehicle", "session_id": session, "actor_id": actor,
               "throttle": throttle, "brake": 0.0, "steer": 0.0, "gear": 1}),
    );
}

/// Seed 1 puts the single vehicle on the right lane, near the start of the road,
/// where a player that arrives from behind at full throttle catches it.
const RAM_SEED: u64 = 1;

/// A player at full throttle from 30 m before the road, and traffic of one.
fn ram(api: &mut Api, extra: Value) -> (String, u64) {
    let session = world(api, 600.0);
    let player = spawn(api, &session, -30.0, -1.75);
    let mut request = json!({"op": "enable_traffic", "session_id": session,
                             "seed": RAM_SEED, "vehicles": 1});
    request
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    ok(api, request);
    drive(api, &session, player, 1.0);
    (session, player)
}

#[test]
fn a_player_that_rams_a_traffic_car_gets_the_contact_reported_and_the_car_becomes_a_wreck() {
    let mut api = api();
    let (session, player) = ram(&mut api, json!({}));
    let before = traffic(&mut api, &session);
    assert_eq!(before["vehicles"][0]["status"], "driving");
    assert_eq!(before["collisions_total"], 0);
    let mut hit = None;
    for _ in 0..30 {
        advance(&mut api, &session, 30);
        let state = traffic(&mut api, &session);
        if state["collisions_total"] != 0 {
            hit = Some(state);
            break;
        }
    }
    let state = hit.expect("the player reaches the car");
    let [collision] = state["collisions"].as_array().unwrap().as_slice() else {
        panic!("{}", state["collisions"]);
    };
    assert_eq!(collision["actor_id"], player);
    assert_eq!(collision["traffic_id"], 1);
    assert!(
        collision["impulse"].as_f64().unwrap()
            > state["physics"]["impulse_threshold"].as_f64().unwrap()
    );
    assert!(collision["tick"].as_u64().unwrap() <= state["tick"].as_u64().unwrap());
    // The rule: wreck, off its lane agent state, with a body, and an obstacle.
    let car = &state["vehicles"][0];
    assert_eq!(car["status"], "wrecked");
    assert_eq!(car["physical"], true);
    assert_eq!(state["wrecks"], 1);
    assert_eq!(state["bodies"], 1);
    // Keep the player pushing: the wreck is shoved and slows down by itself.
    let x_hit = car["pose"]["x"].as_f64().unwrap();
    advance(&mut api, &session, 120);
    let later = traffic(&mut api, &session);
    assert!(later["vehicles"][0]["pose"]["x"].as_f64().unwrap() > x_hit);
}

#[test]
fn a_wreck_is_replaced_after_its_time_and_the_hit_stays_in_the_history() {
    let mut api = api();
    let (session, player) = ram(&mut api, json!({"wreck_seconds": 5.0}));
    for _ in 0..30 {
        advance(&mut api, &session, 30);
        if traffic(&mut api, &session)["wrecks"] == 1 {
            break;
        }
    }
    // The player stops pushing.
    ok(
        &mut api,
        json!({"op": "control_vehicle", "session_id": session,
                        "actor_id": player, "throttle": 0.0, "brake": 1.0, "steer": 0.0, "gear": 1}),
    );
    advance(&mut api, &session, 60 * 6);
    let state = traffic(&mut api, &session);
    assert_eq!(state["wrecks"], 0);
    let vehicles = state["vehicles"].as_array().unwrap();
    assert_eq!(vehicles.len(), 1, "the count is kept");
    assert_ne!(vehicles[0]["id"], 1, "another vehicle took its place");
    assert_eq!(vehicles[0]["status"], "driving");
    assert_eq!(state["collisions_total"], 1);
    assert_eq!(state["collisions"].as_array().unwrap().len(), 1);
}

#[test]
fn bodies_follow_the_proximity_of_managed_vehicles() {
    let mut api = api();
    let session = world(&mut api, 600.0);
    ok(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": RAM_SEED,
                        "vehicles": 1, "near_radius": 20.0, "far_radius": 30.0}),
    );
    // The vehicle starts at the start of the road: with nobody around, no body.
    advance(&mut api, &session, 10);
    assert_eq!(traffic(&mut api, &session)["bodies"], 0);
    // A player 100 m away does not give it one.
    let player = spawn(&mut api, &session, 100.0, 5.0);
    advance(&mut api, &session, 10);
    assert_eq!(traffic(&mut api, &session)["bodies"], 0);
    ok(
        &mut api,
        json!({"op": "destroy_actor", "session_id": session, "actor_id": player}),
    );
    // One beside the vehicle does.
    let x = traffic(&mut api, &session)["vehicles"][0]["pose"]["x"]
        .as_f64()
        .unwrap();
    let near = spawn(&mut api, &session, x - 12.0, 5.0);
    advance(&mut api, &session, 2);
    let state = traffic(&mut api, &session);
    assert_eq!(state["bodies"], 1);
    assert_eq!(state["vehicles"][0]["physical"], true);
    // When it is gone, so is the body.
    ok(
        &mut api,
        json!({"op": "destroy_actor", "session_id": session, "actor_id": near}),
    );
    advance(&mut api, &session, 2);
    let state = traffic(&mut api, &session);
    assert_eq!(state["bodies"], 0);
    assert_eq!(state["vehicles"][0]["physical"], false);
}

#[test]
fn the_physics_settings_are_validated_and_reported() {
    let mut api = api();
    let session = world(&mut api, 600.0);
    let enabled = ok(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": 1,
                                      "vehicles": 1}),
    );
    assert_eq!(enabled["physics"]["near_radius"], 40.0);
    assert_eq!(enabled["physics"]["far_radius"], 60.0);
    assert_eq!(enabled["physics"]["wreck_seconds"], 10.0);
    assert_eq!(enabled["physics"]["max_bodies"], 64);
    for bad in [
        json!({"near_radius": 4.0}),
        json!({"near_radius": 201.0, "far_radius": 300.0}),
        json!({"near_radius": 50.0, "far_radius": 50.0}),
        json!({"far_radius": 401.0}),
        json!({"far_radius": 30.0}),
        json!({"wreck_seconds": 0.5}),
        json!({"wreck_seconds": 121.0}),
    ] {
        let mut request = json!({"op": "enable_traffic", "session_id": session, "seed": 1,
                                 "vehicles": 1});
        request
            .as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert_eq!(
            common::call(&mut api, request.clone()),
            Err("invalid_argument".to_string()),
            "{bad}"
        );
    }
    // A refusal leaves the traffic that was there.
    assert_eq!(traffic(&mut api, &session)["physics"]["near_radius"], 40.0);
}

/// Same seed and same scripted input, same hash: the collisions included.
#[test]
fn runs_with_collisions_are_deterministic() {
    fn run(seed: u64) -> (String, Value) {
        let mut api = api();
        let session = world(&mut api, 600.0);
        let player = spawn(&mut api, &session, -30.0, -1.75);
        ok(
            &mut api,
            json!({"op": "enable_traffic", "session_id": session, "seed": seed,
                            "vehicles": 1}),
        );
        for step in 0..40 {
            let throttle = if step % 9 < 6 { 1.0 } else { 0.3 };
            let steer = if step % 11 == 5 { 0.01 } else { 0.0 };
            ok(
                &mut api,
                json!({"op": "control_vehicle", "session_id": session,
                                "actor_id": player, "throttle": throttle, "brake": 0.0,
                                "steer": steer, "gear": 1}),
            );
            advance(&mut api, &session, 30);
        }
        let state = traffic(&mut api, &session);
        let world = ok(
            &mut api,
            json!({"op": "get_world_snapshot", "session_id": session}),
        );
        (
            state["state_hash"].as_str().unwrap().to_string(),
            json!([state["collisions"], world]),
        )
    }
    let first = run(RAM_SEED);
    assert_eq!(first, run(RAM_SEED));
    assert!(
        !first.1[0].as_array().unwrap().is_empty(),
        "the run has a hit"
    );
    assert_ne!(first.0, run(3).0);
}

/// Wrecks never leave the circuit stuck: a player that drives around among 100
/// vehicles for ten minutes, hitting some, and then stops.
#[test]
fn a_long_run_with_wrecks_on_the_circuit_never_deadlocks() {
    let mut api = api();
    let created = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1,
                                      "map": {"package": "carsym-circuit"}}),
    );
    let session = created["session_id"].as_str().unwrap().to_string();
    let spawned = ok(
        &mut api,
        json!({"op": "spawn_actor", "session_id": session,
                                      "at": {"spawn_point": "salida"}}),
    );
    let player = spawned["actor_id"].as_u64().unwrap();
    ok(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": 3,
                        "vehicles": 100}),
    );
    let mut moving_samples = 0;
    for step in 0..120 {
        // Mostly forward, with a wobble, for ten minutes of simulated time.
        let steer = ((step as f64) * 0.7).sin() * 0.15;
        ok(
            &mut api,
            json!({"op": "control_vehicle", "session_id": session,
                            "actor_id": player, "throttle": 0.5, "brake": 0.0,
                            "steer": steer, "gear": 1}),
        );
        advance(&mut api, &session, 300);
        let state = traffic(&mut api, &session);
        // A vehicle that reached a dead end is replaced at the next step, a few
        // per step. With the junction model of H2-10 the first minute dips to
        // 89 once (91 to 95 a few times, then 97 to 99 for the rest of the run),
        // so the floor leaves room for that and still catches vehicles that are
        // never replaced.
        let count = state["vehicles"].as_array().unwrap().len();
        assert!((85..=100).contains(&count), "{count} vehicles");
        let speed: f64 = state["vehicles"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["status"] == "driving")
            .map(|v| v["speed"].as_f64().unwrap())
            .sum();
        if speed > 50.0 {
            moving_samples += 1;
        }
    }
    assert!(
        moving_samples >= 110,
        "traffic moved in {moving_samples} of 120 samples"
    );
    let hits = traffic(&mut api, &session)["collisions_total"]
        .as_u64()
        .unwrap();
    assert!(hits >= 3, "the player only hit {hits} vehicles");
    // The player leaves: the wrecks time out and everything drives.
    ok(
        &mut api,
        json!({"op": "destroy_actor", "session_id": session, "actor_id": player}),
    );
    advance(&mut api, &session, 60 * 15);
    let state = traffic(&mut api, &session);
    assert_eq!(state["wrecks"], 0);
    assert_eq!(state["bodies"], 0);
}
