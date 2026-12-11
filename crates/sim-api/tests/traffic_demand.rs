//! Time-of-day demand of the traffic through the application layer.

mod common;

use common::{call, fixtures, ok};
use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits};

fn circuit(api: &mut Api) -> String {
    let created = ok(
        api,
        json!({"op": "create_world", "seed": 1, "map": {"package": "carsym-circuit"}}),
    );
    created["session_id"].as_str().unwrap().to_string()
}

fn enable(api: &mut Api, session: &str, extra: Value) -> Result<Value, String> {
    let mut request =
        json!({"op": "enable_traffic", "session_id": session, "seed": 3, "vehicles": 20});
    for (key, value) in extra.as_object().unwrap() {
        request[key] = value.clone();
    }
    call(api, request)
}

/// 24 equal hourly factors.
fn flat(factor: f64) -> Value {
    Value::Array(vec![json!(factor); 24])
}

fn traffic(api: &mut Api, session: &str) -> Value {
    ok(api, json!({"op": "get_traffic", "session_id": session}))
}

#[test]
fn the_default_is_the_labelled_estimate_from_eight_in_the_morning() {
    let mut api = common::api();
    let session = circuit(&mut api);
    let enabled = enable(&mut api, &session, json!({})).unwrap();
    for state in [enabled, traffic(&mut api, &session)] {
        assert_eq!(state["hour"], 8.0);
        assert_eq!(state["demand_factor"], 1.0);
        assert_eq!(state["target_vehicles"], 20);
        assert_eq!(state["profile_source"], "estimate");
        assert_eq!(state["segment_weights_source"], "estimate");
        assert!(state.get("profile_attribution").is_none(), "{state}");
        assert_eq!(state["time_scale"], 1.0);
    }
    assert_eq!(
        traffic(&mut api, &session)["vehicles"]
            .as_array()
            .unwrap()
            .len(),
        20
    );
}

#[test]
fn the_start_hour_sets_how_many_vehicles_begin_on_the_road() {
    let mut api = common::api();
    let session = circuit(&mut api);
    enable(&mut api, &session, json!({"start_hour": 3.0})).unwrap();
    let state = traffic(&mut api, &session);
    assert_eq!(state["hour"], 3.0);
    assert_eq!(state["target_vehicles"], 2, "round(20 * 0.09)");
    assert_eq!(state["vehicles"].as_array().unwrap().len(), 2);
    assert_eq!(state["profile_source"], "estimate");
}

#[test]
fn the_clock_runs_with_the_simulation_and_wraps_at_midnight() {
    let mut api = common::api();
    let session = circuit(&mut api);
    enable(
        &mut api,
        &session,
        json!({"start_hour": 20.0, "time_scale": 3600.0}),
    )
    .unwrap();
    // 4.5 simulated seconds at one hour per second: 24:30.
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 270}),
    );
    let state = traffic(&mut api, &session);
    let hour = state["hour"].as_f64().unwrap();
    assert!((hour - 0.5).abs() < 1e-6, "{hour}");
    let factor = state["demand_factor"].as_f64().unwrap();
    assert!(
        (factor - 0.17).abs() < 1e-6,
        "mean of 0.20 and 0.14: {factor}"
    );
    // Without a clock the hour stays.
    enable(
        &mut api,
        &session,
        json!({"start_hour": 5.0, "time_scale": 0.0}),
    )
    .unwrap();
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 600}),
    );
    assert_eq!(traffic(&mut api, &session)["hour"], 5.0);
}

#[test]
fn the_vehicle_count_follows_the_falling_demand() {
    let mut api = common::api();
    let session = circuit(&mut api);
    // From the morning peak to the midday plateau and below in a few seconds.
    enable(&mut api, &session, json!({"time_scale": 1800.0})).unwrap();
    let mut counts = Vec::new();
    for _ in 0..10 {
        ok(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 60}),
        );
        let state = traffic(&mut api, &session);
        counts.push((
            state["vehicles"].as_array().unwrap().len() as i64,
            state["target_vehicles"].as_i64().unwrap(),
        ));
    }
    assert!(
        counts.iter().all(|&(n, t)| (n - t).abs() <= 6),
        "{counts:?}"
    );
    assert!(counts.last().unwrap().0 < 20, "{counts:?}");
    assert!(
        traffic(&mut api, &session)["removed_by_demand"]
            .as_u64()
            .unwrap()
            > 0
    );
}

#[test]
fn a_supplied_profile_keeps_its_source_and_attribution() {
    let mut api = common::api();
    let session = circuit(&mut api);
    let profile = json!({
        "source": "example", "attribution": "A made-up test table",
        "hourly": flat(0.5), "segment_weights": {"1": 3.0},
    });
    enable(&mut api, &session, json!({"profile": profile})).unwrap();
    let state = traffic(&mut api, &session);
    assert_eq!(state["profile_source"], "example");
    assert_eq!(state["profile_attribution"], "A made-up test table");
    assert_eq!(state["segment_weights_source"], "example");
    assert_eq!(state["demand_factor"], 0.5);
    assert_eq!(state["target_vehicles"], 10);
    assert_eq!(state["vehicles"].as_array().unwrap().len(), 10);
}

#[test]
fn a_profile_can_be_read_from_a_file_under_the_file_root() {
    let mut api = Api::new(Limits::default(), FileAccess::root(&fixtures()).unwrap());
    let session = circuit(&mut api);
    enable(
        &mut api,
        &session,
        json!({"profile_path": "demand_profile.json", "start_hour": 8.0}),
    )
    .unwrap();
    let state = traffic(&mut api, &session);
    assert_eq!(state["profile_source"], "example");
    assert!(
        state["profile_attribution"]
            .as_str()
            .unwrap()
            .contains("Invented")
    );
    assert_eq!(state["demand_factor"], 1.0);
    // Files are refused when the server has no file access, and outside the root.
    let mut closed = common::api();
    let session = circuit(&mut closed);
    assert!(
        enable(
            &mut closed,
            &session,
            json!({"profile_path": "demand_profile.json"})
        )
        .is_err()
    );
    let inside = circuit(&mut api);
    assert!(
        enable(
            &mut api,
            &inside,
            json!({"profile_path": "../../Cargo.toml"})
        )
        .is_err()
    );
}

#[test]
fn bad_demand_requests_are_refused_and_keep_the_old_traffic() {
    let mut api = common::api();
    let session = circuit(&mut api);
    enable(&mut api, &session, json!({"vehicles": 6})).unwrap();
    let half = flat(0.5);
    let cases = [
        (json!({"start_hour": 24.0}), "invalid_argument"),
        (json!({"start_hour": -1.0}), "invalid_argument"),
        (json!({"time_scale": -1.0}), "invalid_argument"),
        (json!({"time_scale": 3601.0}), "invalid_argument"),
        // A source that is not the estimate needs a name behind it.
        (
            json!({"profile": {"source": "survey", "hourly": half}}),
            "invalid_argument",
        ),
        (
            json!({"profile": {"source": "", "attribution": "a", "hourly": half}}),
            "invalid_argument",
        ),
        (
            json!({"profile": {"source": "x", "attribution": "a", "hourly": &half.as_array().unwrap()[..23]}}),
            "invalid_argument",
        ),
        (
            json!({"profile": {"source": "x", "attribution": "a", "hourly": flat(1.5)}}),
            "invalid_argument",
        ),
        (
            json!({"profile": {"source": "x", "attribution": "a", "hourly": half,
                               "segment_weights": {"1": -1.0}}}),
            "invalid_argument",
        ),
        (
            json!({"profile": {"source": "x", "attribution": "a", "hourly": half},
                   "profile_path": "p.json"}),
            "invalid_argument",
        ),
        (
            json!({"profile": {"source": "x", "hourly": half, "extra": 1}}),
            "invalid_request",
        ),
        (json!({"hour": 3.0}), "invalid_request"),
    ];
    for (extra, code) in cases {
        assert_eq!(
            enable(&mut api, &session, extra.clone()).unwrap_err(),
            code,
            "{extra}"
        );
    }
    assert_eq!(
        traffic(&mut api, &session)["vehicles"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
}

#[test]
fn recorded_worlds_still_refuse_traffic_with_demand() {
    let mut api = common::api();
    let recorded = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "record": true, "map": {"package": "carsym-circuit"}}),
    );
    let session = recorded["session_id"].as_str().unwrap();
    assert_eq!(
        enable(&mut api, session, json!({"start_hour": 3.0})).unwrap_err(),
        "invalid_argument"
    );
}

#[test]
fn demand_traffic_is_deterministic_through_the_api() {
    let run = |seed: u64, scale: f64| {
        let mut api = common::api();
        let session = circuit(&mut api);
        enable(
            &mut api,
            &session,
            json!({"seed": seed, "start_hour": 3.0, "time_scale": scale}),
        )
        .unwrap();
        ok(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 1_200}),
        );
        traffic(&mut api, &session)
    };
    let first = run(5, 600.0);
    assert_eq!(first, run(5, 600.0));
    assert_ne!(first["state_hash"], run(6, 600.0)["state_hash"]);
    assert_ne!(first["state_hash"], run(5, 601.0)["state_hash"]);
}
