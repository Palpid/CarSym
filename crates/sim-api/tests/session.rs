//! The contract of the interactive operations, through the JSON request form.

mod common;

use common::{api, call, fixture, ok, spawn, world};
use serde_json::{Value, json};
use sim_api::{API_VERSION, Api, FileAccess, Limits, OPERATIONS, Request};

#[test]
fn capabilities_list_exactly_the_implemented_operations() {
    let capabilities = ok(&mut api(), json!({"op": "get_capabilities"}));
    assert_eq!(capabilities["api_version"], API_VERSION);
    let listed: Vec<&str> = capabilities["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    let expected = [
        "get_capabilities",
        "run_diagnostics",
        "validate_map",
        "get_map_info",
        "list_maps",
        "get_map_package",
        "validate_map_package",
        "create_map_package",
        "install_map_package",
        "list_vehicles",
        "list_vehicle_catalogue",
        "create_world",
        "destroy_world",
        "spawn_actor",
        "destroy_actor",
        "list_actors",
        "inspect_actor",
        "control_vehicle",
        "advance_simulation",
        "get_events",
        "get_world_snapshot",
        "get_road_surface",
        "get_obstacles",
        "save_recording",
        "replay_recording",
        "open_replay",
        "run_scenario",
        "enable_traffic",
        "get_traffic",
        "enable_signals",
        "get_signals",
    ];
    assert_eq!(listed, expected);
    assert_eq!(OPERATIONS.len(), expected.len());
    assert_eq!(capabilities["limits"]["max_sessions"], 8);
    let limitations = capabilities["limitations"].to_string();
    assert!(limitations.contains("superelevation"), "{limitations}");
}

#[test]
fn a_vehicle_can_be_spawned_driven_and_observed() {
    let mut api = api();
    let session = world(&mut api);
    let car = spawn(&mut api, &session, 0.0, 0.0);
    let queued = ok(
        &mut api,
        json!({"op": "control_vehicle", "session_id": session, "actor_id": car,
               "throttle": 1.0, "gear": 1}),
    );
    assert_eq!(queued["tick"], 0);
    let advanced = ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 180}),
    );
    assert_eq!(advanced["tick"], 180);
    assert_eq!(advanced["completed_ticks"], 180);
    assert_eq!(advanced["cancelled"], false);
    assert_eq!(advanced["events"][0]["type"], "spawned");
    assert_eq!(advanced["events_total"], 1);

    let inspected = ok(
        &mut api,
        json!({"op": "inspect_actor", "session_id": session, "actor_id": car}),
    );
    assert!(inspected["actor"]["pose"]["x"].as_f64().unwrap() > 10.0);
    assert_eq!(inspected["queued_inputs"], 0);
    let listed = ok(
        &mut api,
        json!({"op": "list_actors", "session_id": session}),
    );
    assert_eq!(listed["actors"].as_array().unwrap().len(), 1);
    let snapshot = ok(
        &mut api,
        json!({"op": "get_world_snapshot", "session_id": session}),
    );
    assert_eq!(snapshot["snapshot"]["tick"], 180);
    assert_eq!(snapshot["snapshot"]["seed"], 1);

    ok(
        &mut api,
        json!({"op": "destroy_actor", "session_id": session, "actor_id": car}),
    );
    let gone = call(
        &mut api,
        json!({"op": "inspect_actor", "session_id": session, "actor_id": car}),
    );
    assert_eq!(gone, Err("unknown_actor".into()));
}

#[test]
fn sessions_are_isolated_and_their_ids_are_never_reused() {
    let mut api = api();
    let (first, second) = (world(&mut api), world(&mut api));
    assert_ne!(first, second);
    spawn(&mut api, &first, 0.0, 0.0);
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": first, "ticks": 5}),
    );
    let untouched = ok(
        &mut api,
        json!({"op": "get_world_snapshot", "session_id": second}),
    );
    assert_eq!(untouched["snapshot"]["tick"], 0);
    assert_eq!(untouched["snapshot"]["entities"], json!([]));

    ok(
        &mut api,
        json!({"op": "destroy_world", "session_id": first}),
    );
    for op in ["destroy_world", "list_actors", "get_world_snapshot"] {
        let result = call(&mut api, json!({"op": op, "session_id": first}));
        assert_eq!(result, Err("unknown_session".into()), "{op}");
    }
    assert_ne!(world(&mut api), first);
}

#[test]
fn malformed_requests_get_a_stable_code() {
    let mut api = api();
    let session = world(&mut api);
    let car = spawn(&mut api, &session, 0.0, 0.0);
    for line in ["", "not json", "[1]", "{}", r#"{"op": 3}"#] {
        let reply = serde_json::to_value(api.handle_line(line)).unwrap();
        assert_eq!(reply["error"]["code"], "invalid_request", "{line}");
    }
    let cases: [(Value, &str); 10] = [
        (json!({"op": "launch_missiles"}), "unknown_operation"),
        (json!({"op": "create_world"}), "invalid_request"),
        (
            json!({"op": "create_world", "seed": 1, "gravity": 0}),
            "invalid_request",
        ),
        (
            json!({"op": "create_world", "seed": 1, "api_version": 99}),
            "unsupported_version",
        ),
        (
            json!({"op": "create_world", "seed": 1, "timestep_seconds": -1.0}),
            "invalid_argument",
        ),
        (
            json!({"op": "create_world", "seed": 1, "timestep_seconds": 0.5}),
            "unstable_timestep",
        ),
        (
            json!({"op": "spawn_actor", "session_id": session,
                   "at": {"pose": {"x": 1e12, "y": 0.0, "yaw": 0.0}}}),
            "invalid_argument",
        ),
        (
            json!({"op": "control_vehicle", "session_id": session, "actor_id": car,
                   "throttle": 2.0}),
            "invalid_argument",
        ),
        (
            json!({"op": "control_vehicle", "session_id": session, "actor_id": 999}),
            "unknown_actor",
        ),
        (
            json!({"op": "advance_simulation", "session_id": session, "ticks": 0}),
            "invalid_argument",
        ),
    ];
    for (request, code) in cases {
        let shown = request.to_string();
        assert_eq!(call(&mut api, request), Err(code.to_string()), "{shown}");
    }
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 2}),
    );
    let stale = json!({"op": "control_vehicle", "session_id": session, "actor_id": car,
                       "tick": 1});
    assert_eq!(call(&mut api, stale), Err("stale_input".into()));
}

#[test]
fn the_reply_echoes_the_operation_and_request_id() {
    let reply = serde_json::to_value(
        api().handle_line(r#"{"op":"get_capabilities","request_id":"a-7","api_version":1}"#),
    )
    .unwrap();
    assert_eq!(reply["op"], "get_capabilities");
    assert_eq!(reply["request_id"], "a-7");
    assert_eq!(reply["api_version"], API_VERSION);
}

fn small_limits() -> Limits {
    Limits {
        max_sessions: 2,
        max_actors_per_session: 3,
        max_ticks_per_request: 100,
        max_queued_inputs_per_actor: 4,
        max_obstacles: 1,
        max_map_bytes: 2_000,
        max_request_bytes: 8_000,
        max_events_per_response: 2,
        ..Limits::default()
    }
}

#[test]
fn every_resource_limit_is_enforced() {
    let mut api = Api::new(small_limits(), FileAccess::Disabled);
    let exceeded = Err("limit_exceeded".to_string());
    let session = world(&mut api);
    world(&mut api);
    assert_eq!(
        call(&mut api, json!({"op": "create_world", "seed": 1})),
        exceeded
    );

    let cars: Vec<u64> = (0..3)
        .map(|i| spawn(&mut api, &session, 0.0, f64::from(i) * 4.0))
        .collect();
    let fourth = json!({"op": "spawn_actor", "session_id": session,
                        "at": {"pose": {"x": 0.0, "y": 40.0, "yaw": 0.0}}});
    assert_eq!(call(&mut api, fourth), exceeded);

    let input = |tick: u64| {
        json!({"op": "control_vehicle", "session_id": session, "actor_id": cars[0],
               "tick": tick})
    };
    for tick in 10..14 {
        ok(&mut api, input(tick));
    }
    assert_eq!(call(&mut api, input(14)), exceeded);
    // Replacing a queued input takes no extra room.
    ok(&mut api, input(10));

    let long = json!({"op": "advance_simulation", "session_id": session, "ticks": 101});
    assert_eq!(call(&mut api, long), exceeded);
    let advanced = ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 12}),
    );
    assert_eq!(advanced["events"].as_array().unwrap().len(), 2);
    assert_eq!(advanced["events_total"], 3);
    // Ticks 10 and 11 have been consumed, leaving room again.
    ok(&mut api, input(20));
    ok(&mut api, input(21));
    assert_eq!(call(&mut api, input(22)), exceeded);

    let obstacle = json!({"center": [50.0, 0.0, 1.0], "half_extents": [1.0, 1.0, 1.0]});
    ok(
        &mut api,
        json!({"op": "destroy_world", "session_id": session}),
    );
    let crowded = json!({"op": "create_world", "seed": 1, "obstacles": [obstacle, obstacle]});
    assert_eq!(call(&mut api, crowded), exceeded);
    let big_map = format!(
        "{}<!--{}-->",
        fixture("opendrive/flat.xodr"),
        "x".repeat(2_000)
    );
    let request = json!({"op": "validate_map", "map": {"xodr": big_map}});
    assert_eq!(call(&mut api, request), exceeded);
    let huge = json!({"op": "get_capabilities", "request_id": "x".repeat(9_000)});
    assert_eq!(call(&mut api, huge), exceeded);
}

#[test]
fn destroying_an_actor_frees_its_queued_inputs() {
    let mut api = Api::new(small_limits(), FileAccess::Disabled);
    let session = world(&mut api);
    let car = spawn(&mut api, &session, 0.0, 0.0);
    ok(
        &mut api,
        json!({"op": "destroy_actor", "session_id": session, "actor_id": car}),
    );
    let input = json!({"op": "control_vehicle", "session_id": session, "actor_id": car});
    assert_eq!(call(&mut api, input), Err("unknown_actor".into()));
}

#[test]
fn a_cancelled_advance_stops_at_a_tick_boundary() {
    let mut api = api();
    let session = world(&mut api);
    let request = Request::parse(
        "advance_simulation",
        json!({"session_id": session, "ticks": 100}),
    )
    .unwrap();
    let polls = std::cell::Cell::new(0);
    let cancel = || {
        polls.set(polls.get() + 1);
        polls.get() > 7
    };
    let result = api.execute_cancellable(request, &cancel).unwrap();
    let result = serde_json::to_value(result).unwrap();
    assert_eq!(result["cancelled"], true);
    assert_eq!(result["completed_ticks"], 7);
    assert_eq!(result["tick"], 7);
}

#[test]
fn a_vehicle_that_would_not_fit_is_refused() {
    let mut api = api();
    let wall = json!({"center": [20.0, 0.0, 1.0], "half_extents": [1.0, 1.0, 1.0]});
    let created = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "obstacles": [wall]}),
    );
    let session = created["session_id"].as_str().unwrap().to_string();
    spawn(&mut api, &session, 0.0, 0.0);
    for pose in [
        json!({"x": 0.0, "y": 0.0, "yaw": 0.0}),
        json!({"x": 20.0, "y": 0.0, "yaw": 0.0}),
        json!({"x": 50.0, "y": 0.0, "z": -100.0, "yaw": 0.0}),
    ] {
        let request = json!({"op": "spawn_actor", "session_id": session, "at": {"pose": pose}});
        assert_eq!(
            call(&mut api, request),
            Err("invalid_spawn".into()),
            "{pose}"
        );
    }
    let listed = ok(
        &mut api,
        json!({"op": "list_actors", "session_id": session}),
    );
    assert_eq!(listed["actors"].as_array().unwrap().len(), 1);
}

#[test]
fn extreme_but_valid_worlds_do_not_panic() {
    let mut api = api();
    let session = world(&mut api);
    // Packed side by side, as close as spawning allows.
    for i in 0..40 {
        spawn(&mut api, &session, 0.0, f64::from(i) * 1.801);
    }
    for x in [1.0e7, -1.0e7, 50.0] {
        ok(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session,
                   "at": {"pose": {"x": x, "y": 0.0, "yaw": 1e300}}}),
        );
    }
    let high = json!({"op": "spawn_actor", "session_id": session,
                      "at": {"pose": {"x": 90.0, "y": 0.0, "z": 500.0, "yaw": 0.0}}});
    assert_eq!(call(&mut api, high), Err("invalid_spawn".into()));
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 120}),
    );
    let snapshot = ok(
        &mut api,
        json!({"op": "get_world_snapshot", "session_id": session}),
    );
    // A non-finite number would serialize as null.
    assert!(!snapshot.to_string().contains("null"), "{snapshot}");
}

#[test]
fn diagnostics_pass_here() {
    let report = ok(&mut api(), json!({"op": "run_diagnostics"}));
    assert_eq!(report["healthy"], true, "{report}");
    assert!(report["checks"].as_array().unwrap().len() >= 2);
}
