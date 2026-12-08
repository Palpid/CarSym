//! G03, partial: the same configuration, seed, commands and ticks give the same
//! snapshot through the Rust API, the command line and MCP. Godot is not yet an
//! interface. The tolerance is zero: one build on one platform.

use integration_tests::{Mcp, fixtures, simctl};
use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits, Request};

/// The interactive form of a drive that includes a crash into an obstacle.
fn requests() -> Vec<(&'static str, Value)> {
    let session = "s-1";
    let lane = json!({"road": "1", "section": 0, "lane": -1, "s": 5.0});
    let control = |actor: u64, tick: u64, throttle: f64, brake: f64, steer: f64| {
        (
            "control_vehicle",
            json!({"session_id": session, "actor_id": actor, "tick": tick,
                   "throttle": throttle, "brake": brake, "steer": steer, "gear": 1}),
        )
    };
    vec![
        (
            "create_world",
            json!({"seed": 7, "map": {"path": "opendrive/flat.xodr"},
                   "obstacles": [{"center": [45.0, -1.75, 1.0],
                                  "half_extents": [0.5, 2.0, 1.0]}]}),
        ),
        (
            "spawn_actor",
            json!({"session_id": session, "at": {"lane": lane}}),
        ),
        (
            "spawn_actor",
            json!({"session_id": session,
                   "at": {"pose": {"x": 0.0, "y": 10.0, "yaw": 0.4}}}),
        ),
        control(1, 20, 1.0, 0.0, 0.0),
        control(2, 20, 0.7, 0.0, -0.35),
        control(2, 150, 0.0, 0.5, 0.2),
        (
            "advance_simulation",
            json!({"session_id": session, "ticks": 200}),
        ),
        (
            "advance_simulation",
            json!({"session_id": session, "ticks": 220}),
        ),
        ("get_world_snapshot", json!({"session_id": session})),
    ]
}

/// Serialized, so that every bit of every number has to agree.
fn snapshot_of(result: &Value) -> String {
    assert!(result["snapshot"].is_object(), "{result}");
    result["snapshot"].to_string()
}

fn through_the_api(steps: &[(&str, Value)]) -> Value {
    let mut api = Api::new(Limits::default(), FileAccess::root(&fixtures()).unwrap());
    let mut last = Value::Null;
    for (op, arguments) in steps {
        let request = Request::parse(op, arguments.clone()).unwrap();
        last = serde_json::to_value(api.execute(request).unwrap()).unwrap();
    }
    last
}

fn through_the_command_line(steps: &[(&str, Value)]) -> Value {
    let lines: Vec<Value> = steps
        .iter()
        .map(|(op, arguments)| {
            let mut line = arguments.clone();
            line["op"] = json!(op);
            line
        })
        .collect();
    let replies = simctl(&["session"], &lines);
    assert!(replies.iter().all(|r| r["ok"] == true), "{replies:?}");
    replies.last().unwrap()["result"].clone()
}

fn through_mcp(steps: &[(&str, Value)]) -> Value {
    let mut mcp = Mcp::connected();
    let mut last = Value::Null;
    for (op, arguments) in steps {
        last = mcp.tool(op, arguments.clone());
    }
    last
}

#[test]
fn the_same_requests_give_identical_snapshots_everywhere() {
    let steps = requests();
    let api = snapshot_of(&through_the_api(&steps));
    assert!(api.contains(r#""tick":420"#), "{api}");
    assert_eq!(snapshot_of(&through_the_command_line(&steps)), api, "CLI");
    assert_eq!(snapshot_of(&through_mcp(&steps)), api, "MCP");
}

#[test]
fn the_same_scenario_gives_identical_outcomes_everywhere() {
    let source = json!({"path": "scenarios/two_cars.json"});
    let steps = [("run_scenario", json!({"scenario": source}))];
    let api = through_the_api(&steps);
    assert!(api["events"].to_string().contains("collision"), "{api}");
    let cli = simctl(&["scenario", "run", "scenarios/two_cars.json"], &[]);
    // Whole results: snapshot, events and counts.
    assert_eq!(cli[0]["result"].to_string(), api.to_string(), "CLI");
    assert_eq!(through_mcp(&steps).to_string(), api.to_string(), "MCP");
}
