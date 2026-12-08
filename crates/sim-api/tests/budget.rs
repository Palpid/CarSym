//! One request cannot hold the process longer than its deadline.

mod common;

use std::time::{Duration, Instant};

use common::{call, ok, spawn, world};
use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits};

fn api(max_request_millis: u64) -> Api {
    let limits = Limits {
        max_request_millis,
        ..Limits::default()
    };
    Api::new(limits, FileAccess::Disabled)
}

fn error(api: &mut Api, request: Value) -> Value {
    let reply = serde_json::to_value(api.handle_line(&request.to_string())).unwrap();
    assert_eq!(reply["ok"], false, "{reply}");
    reply["error"].clone()
}

#[test]
fn an_advance_over_its_deadline_reports_how_far_it_got() {
    let mut api = api(200);
    let session = world(&mut api);
    for i in 0..128 {
        spawn(&mut api, &session, 0.0, f64::from(i) * 4.0);
    }
    let long = json!({"op": "advance_simulation", "session_id": session, "ticks": 36_000});
    let started = Instant::now();
    let refused = error(&mut api, long);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(refused["code"], "deadline_exceeded", "{refused}");
    let completed = refused["completed_ticks"].as_u64().unwrap();
    assert!((1..36_000).contains(&completed), "{completed}");

    // The session stands at the last completed tick and goes on from there.
    let snapshot = ok(
        &mut api,
        json!({"op": "get_world_snapshot", "session_id": session}),
    );
    assert_eq!(snapshot["snapshot"]["tick"], completed);
    let next = ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 1}),
    );
    assert_eq!(next["tick"], completed + 1);
}

#[test]
fn a_scenario_has_the_same_deadline() {
    let mut api = api(0);
    let scenario = json!({"version": 1, "seed": 1, "ticks": 100,
        "spawns": [{"name": "a", "at": {"pose": {"x": 0.0, "y": 0.0, "yaw": 0.0}}}]});
    let request = json!({"op": "run_scenario", "scenario": {"inline": scenario}});
    let refused = error(&mut api, request);
    assert_eq!(refused["code"], "deadline_exceeded", "{refused}");
    assert_eq!(refused["completed_ticks"], 0);
    assert_eq!(
        call(&mut api, json!({"op": "get_capabilities"})).map(|_| ()),
        Ok(())
    );
}
