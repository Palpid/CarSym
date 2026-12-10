//! Events that do not fit in one reply can be read afterwards, up to a bounded
//! history that says what it dropped.

mod common;

use common::{call, ok, spawn, world};
use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits};

fn api() -> Api {
    let limits = Limits {
        max_events_per_response: 2,
        max_retained_events: 5,
        ..Limits::default()
    };
    Api::new(limits, FileAccess::Disabled)
}

fn events(api: &mut Api, session: &str, from: u64) -> Value {
    ok(
        api,
        json!({"op": "get_events", "session_id": session, "from": from}),
    )
}

fn spawned(page: &Value) -> Vec<u64> {
    let events = page["events"].as_array().unwrap();
    events
        .iter()
        .map(|e| e["actor_id"].as_u64().unwrap())
        .collect()
}

#[test]
fn events_beyond_one_reply_are_paged() {
    let mut api = api();
    let session = world(&mut api);
    for i in 0..3 {
        spawn(&mut api, &session, 0.0, f64::from(i) * 4.0);
    }
    // Nothing is recorded before a step.
    assert_eq!(events(&mut api, &session, 0)["total"], 0);
    let advanced = ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 1}),
    );
    assert_eq!(advanced["events_total"], 3);
    assert_eq!(advanced["events"].as_array().unwrap().len(), 2);

    let first = events(&mut api, &session, 0);
    assert_eq!(spawned(&first), [1, 2]);
    assert_eq!(
        (
            &first["from"],
            &first["next"],
            &first["total"],
            &first["dropped"]
        ),
        (&json!(0), &json!(2), &json!(3), &json!(0))
    );
    let second = events(&mut api, &session, 2);
    assert_eq!(spawned(&second), [3]);
    assert_eq!(second["next"], 3);
    assert_eq!(spawned(&events(&mut api, &session, 3)), [] as [u64; 0]);
    assert_eq!(spawned(&events(&mut api, &session, 99)), [] as [u64; 0]);
    // `from` may be left out, and a smaller page asked for.
    let one = ok(
        &mut api,
        json!({"op": "get_events", "session_id": session, "limit": 1}),
    );
    assert_eq!(spawned(&one), [1]);
}

#[test]
fn the_history_is_bounded_and_reports_what_it_dropped() {
    let mut api = api();
    let session = world(&mut api);
    for i in 0..8 {
        spawn(&mut api, &session, 0.0, f64::from(i) * 4.0);
        ok(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 1}),
        );
    }
    let page = events(&mut api, &session, 0);
    assert_eq!(page["total"], 8);
    assert_eq!(page["dropped"], 3);
    // The page starts at the oldest event still held.
    assert_eq!(page["from"], 3);
    assert_eq!(spawned(&page), [4, 5]);
    let none = json!({"op": "get_events", "session_id": "s-9"});
    assert_eq!(call(&mut api, none), Err("unknown_session".into()));
}

#[test]
fn a_scenario_can_be_read_from_any_event() {
    let mut api = api();
    let spawns: Vec<Value> = (0..5)
        .map(|i| {
            json!({"name": format!("c{i}"),
                   "at": {"pose": {"x": 0.0, "y": f64::from(i) * 4.0, "yaw": 0.0}}})
        })
        .collect();
    let scenario = json!({"version": 1, "seed": 1, "ticks": 2, "spawns": spawns});
    let page = ok(
        &mut api,
        json!({"op": "run_scenario", "scenario": {"inline": scenario}, "events_from": 3}),
    );
    assert_eq!(page["events_total"], 5);
    assert_eq!(spawned(&page), [4, 5]);
}

#[test]
fn a_snapshot_lists_no_more_events_than_a_reply_may() {
    let mut api = api();
    let session = world(&mut api);
    for i in 0..5 {
        spawn(&mut api, &session, 0.0, f64::from(i) * 4.0);
    }
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 1}),
    );
    let state = ok(
        &mut api,
        json!({"op": "get_world_snapshot", "session_id": session}),
    );
    assert_eq!(state["snapshot"]["events"].as_array().unwrap().len(), 2);
    assert_eq!(state["events_total"], 5);

    let spawns: Vec<Value> = (0..5)
        .map(|i| {
            json!({"name": format!("c{i}"),
                   "at": {"pose": {"x": 0.0, "y": f64::from(i) * 4.0, "yaw": 0.0}}})
        })
        .collect();
    let scenario = json!({"version": 1, "seed": 1, "ticks": 1, "spawns": spawns});
    let outcome = ok(
        &mut api,
        json!({"op": "run_scenario", "scenario": {"inline": scenario}}),
    );
    assert_eq!(outcome["snapshot"]["events"].as_array().unwrap().len(), 2);
}
