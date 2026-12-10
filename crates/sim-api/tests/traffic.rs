//! AI traffic through the application layer.

mod common;

use common::{api, call, ok};
use serde_json::{Value, json};
use sim_api::Api;

fn circuit(api: &mut Api) -> String {
    let created = ok(
        api,
        json!({"op": "create_world", "seed": 1, "map": {"package": "carsym-circuit"}}),
    );
    created["session_id"].as_str().unwrap().to_string()
}

fn traffic_after(seed: u64, vehicles: u32, ticks: u32) -> Value {
    let mut api = api();
    let session = circuit(&mut api);
    let enabled = ok(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": seed, "vehicles": vehicles}),
    );
    assert_eq!(enabled["vehicles"], vehicles);
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": ticks}),
    );
    ok(
        &mut api,
        json!({"op": "get_traffic", "session_id": session}),
    )
}

#[test]
fn traffic_is_enabled_stepped_with_the_world_and_read() {
    let state = traffic_after(5, 20, 600);
    assert_eq!(state["tick"], 600);
    assert_eq!(state["seed"], 5);
    let vehicles = state["vehicles"].as_array().unwrap();
    assert_eq!(vehicles.len(), 20);
    assert!(vehicles.iter().any(|v| v["speed"].as_f64().unwrap() > 1.0));
    let first = &vehicles[0];
    for field in ["lane", "pose", "distance", "length", "desired_speed"] {
        assert!(!first[field].is_null(), "{field}");
    }
    assert_eq!(state["state_hash"].as_str().unwrap().len(), 16);
}

#[test]
fn the_same_seed_gives_the_same_traffic_through_the_api() {
    let first = traffic_after(5, 20, 900);
    assert_eq!(first, traffic_after(5, 20, 900));
    assert_ne!(first["state_hash"], traffic_after(6, 20, 900)["state_hash"]);
}

#[test]
fn traffic_does_not_disturb_the_actors_of_the_world() {
    let run = |traffic: bool| {
        let mut api = api();
        let session = circuit(&mut api);
        if traffic {
            ok(
                &mut api,
                json!({"op": "enable_traffic", "session_id": session, "seed": 2, "vehicles": 10}),
            );
        }
        ok(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session, "at": {"spawn_point": "salida"}}),
        );
        ok(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 120}),
        );
        ok(
            &mut api,
            json!({"op": "list_actors", "session_id": session}),
        )["actors"]
            .clone()
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn traffic_requests_are_validated_and_bounded() {
    let mut api = api();
    let session = circuit(&mut api);
    let enable = |api: &mut Api, session: &str, vehicles: u64| {
        call(
            api,
            json!({"op": "enable_traffic", "session_id": session, "seed": 1, "vehicles": vehicles}),
        )
        .map(|_| ())
    };
    assert_eq!(
        enable(&mut api, &session, 0),
        Err("invalid_argument".into())
    );
    assert_eq!(
        enable(&mut api, &session, 257),
        Err("limit_exceeded".into())
    );
    // More than the lanes of the map can hold.
    assert_eq!(
        enable(&mut api, &session, 256),
        Err("invalid_argument".into())
    );
    assert_eq!(enable(&mut api, "s-99", 5), Err("unknown_session".into()));
    assert_eq!(
        call(
            &mut api,
            json!({"op": "get_traffic", "session_id": session})
        )
        .unwrap_err(),
        "invalid_argument"
    );
    // A world without a map has no lanes.
    let flat = ok(&mut api, json!({"op": "create_world", "seed": 1}));
    let flat = flat["session_id"].as_str().unwrap();
    assert_eq!(enable(&mut api, flat, 5), Err("unknown_lane".into()));
    // Traffic is not recorded, so a recorded world refuses it.
    let recorded = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "record": true,
               "map": {"package": "carsym-circuit"}}),
    );
    let recorded = recorded["session_id"].as_str().unwrap();
    assert_eq!(
        enable(&mut api, recorded, 5),
        Err("invalid_argument".into())
    );
    // Enabling again replaces the traffic.
    enable(&mut api, &session, 4).unwrap();
    enable(&mut api, &session, 6).unwrap();
    let state = ok(
        &mut api,
        json!({"op": "get_traffic", "session_id": session}),
    );
    assert_eq!(state["vehicles"].as_array().unwrap().len(), 6);
    assert_eq!(state["tick"], 0);
}
