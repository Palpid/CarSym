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
        enable(&mut api, &session, 2_049),
        Err("limit_exceeded".into())
    );
    // More than the lanes of the map can hold.
    assert_eq!(
        enable(&mut api, &session, 2_048),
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

fn with_signals(seed: u64, signals: Option<Value>, ticks: u32) -> (String, Value) {
    let mut api = api();
    let session = circuit(&mut api);
    ok(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": seed, "vehicles": 30}),
    );
    if let Some(mut request) = signals {
        request["op"] = json!("enable_signals");
        request["session_id"] = json!(session);
        ok(&mut api, request);
    }
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": ticks}),
    );
    let state = ok(
        &mut api,
        json!({"op": "get_traffic", "session_id": session}),
    );
    (session, state)
}

#[test]
fn signals_are_enabled_read_labelled_synthetic_and_repeatable() {
    let synthetic = json!({"mode": "synthetic", "seed": 4});
    let (_, first) = with_signals(2, Some(synthetic.clone()), 1_800);
    let (_, second) = with_signals(2, Some(synthetic), 1_800);
    assert_eq!(first, second);
    let signals = first["signals"].as_array().unwrap();
    assert!(!signals.is_empty());
    for signal in signals {
        assert_eq!(signal["plan_source"], "synthetic");
        assert!(["green", "amber", "red"].contains(&signal["state"].as_str().unwrap()));
        assert!(signal["seconds_to_change"].as_f64().unwrap() > 0.0);
        assert!(!signal["junction"].is_null() && !signal["lane"].is_null());
        for axis in ["x", "y", "z", "yaw"] {
            assert!(signal["stop_line"][axis].as_f64().unwrap().is_finite());
        }
    }
    let lines: std::collections::BTreeSet<String> = signals
        .iter()
        .map(|s| format!("{:.3},{:.3}", s["stop_line"]["x"], s["stop_line"]["y"]))
        .collect();
    assert!(
        lines.len() > 1,
        "every signal has its own stop line: {lines:?}"
    );
    let (_, other_seed) = with_signals(2, Some(json!({"mode": "synthetic", "seed": 5})), 1_800);
    assert_ne!(first["state_hash"], other_seed["state_hash"]);
    let (_, without) = with_signals(2, None, 1_800);
    assert_ne!(first["state_hash"], without["state_hash"]);
    assert_eq!(without["signals"], json!([]));
}

#[test]
fn get_signals_reports_timings_and_off_removes_them() {
    let mut api = api();
    let session = circuit(&mut api);
    ok(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": 1, "vehicles": 5}),
    );
    let empty = ok(
        &mut api,
        json!({"op": "get_signals", "session_id": session}),
    );
    assert!(empty["timings"].is_null() && empty["signals"] == json!([]));
    let enabled = ok(
        &mut api,
        json!({"op": "enable_signals", "session_id": session, "mode": "synthetic", "seed": 1,
               "green_seconds": 10.0, "amber_seconds": 2.0, "all_red_seconds": 1.0,
               "junctions": ["100"]}),
    );
    assert_eq!(enabled["timings"]["cycle_seconds"], 26.0);
    assert_eq!(enabled["timings"]["plan_source"], "synthetic");
    let heads = enabled["signals"].as_u64().unwrap();
    assert!(heads >= 2);
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 60}),
    );
    let state = ok(
        &mut api,
        json!({"op": "get_signals", "session_id": session}),
    );
    assert_eq!(state["tick"], 60);
    assert_eq!(state["signals"].as_array().unwrap().len() as u64, heads);
    let off = ok(
        &mut api,
        json!({"op": "enable_signals", "session_id": session, "mode": "off"}),
    );
    assert_eq!(off["signals"], 0);
    assert!(off["timings"].is_null());
}

#[test]
fn signal_requests_are_validated_and_bounded() {
    let mut api = api();
    let session = circuit(&mut api);
    let enable = |api: &mut Api, session: &str, extra: Value| {
        let mut request = json!({"op": "enable_signals", "session_id": session,
                                 "mode": "synthetic", "seed": 1});
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        call(api, request).map(|_| ())
    };
    // Signals act on traffic, which has to exist first.
    assert_eq!(
        enable(&mut api, &session, json!({})),
        Err("invalid_argument".into())
    );
    ok(
        &mut api,
        json!({"op": "enable_traffic", "session_id": session, "seed": 1, "vehicles": 5}),
    );
    for bad in [
        json!({"green_seconds": 4.0}),
        json!({"green_seconds": 121.0}),
        json!({"amber_seconds": 0.5}),
        json!({"amber_seconds": 11.0}),
        json!({"all_red_seconds": -1.0}),
        json!({"all_red_seconds": 11.0}),
        json!({"junctions": ["nope"]}),
        json!({"junctions": vec!["100"; 257]}),
    ] {
        assert_eq!(
            enable(&mut api, &session, bad.clone()),
            Err("invalid_argument".into()),
            "{bad}"
        );
    }
    assert_eq!(
        enable(&mut api, &session, json!({"mode": "random"})),
        Err("invalid_request".into())
    );
    assert_eq!(
        enable(&mut api, &session, json!({"colour": "red"})),
        Err("invalid_request".into())
    );
    assert_eq!(
        enable(&mut api, "s-99", json!({})),
        Err("unknown_session".into())
    );
    enable(
        &mut api,
        &session,
        json!({"green_seconds": 5.0, "amber_seconds": 10.0}),
    )
    .unwrap();
    // A recorded world cannot have traffic, so it cannot have signals either.
    let recorded = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "record": true,
               "map": {"package": "carsym-circuit"}}),
    );
    let recorded = recorded["session_id"].as_str().unwrap();
    assert_eq!(
        enable(&mut api, recorded, json!({})),
        Err("invalid_argument".into())
    );
    assert_eq!(
        call(
            &mut api,
            json!({"op": "get_signals", "session_id": recorded})
        )
        .unwrap_err(),
        "invalid_argument"
    );
}
