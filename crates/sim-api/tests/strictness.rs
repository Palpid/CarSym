//! A request means what it says: nothing in it is silently ignored.

mod common;

use common::{api, call, spawn, world};
use serde_json::json;
use sim_api::OPERATIONS;

#[test]
fn unknown_fields_are_refused_at_every_depth() {
    let mut api = api();
    let session = world(&mut api);
    spawn(&mut api, &session, 0.0, 0.0);
    let wall = json!({"center": [9.0, 0.0, 1.0], "half_extents": [1.0, 1.0, 1.0], "yaww": 1.5});
    let pose = json!({"x": 0.0, "y": 20.0, "yaw": 0.0, "pitch": 1.0});
    let at = json!({"pose": {"x": 0.0, "y": 20.0, "yaw": 0.0}, "colour": "red"});
    let lane = json!({"road": "1", "section": 0, "lane": -1, "offset": 1.0});
    let scenario = |extra: serde_json::Value| {
        let mut scenario = json!({"version": 1, "seed": 1, "ticks": 1});
        for (key, value) in extra.as_object().unwrap() {
            scenario[key] = value.clone();
        }
        json!({"op": "run_scenario", "scenario": {"inline": scenario}})
    };
    for request in [
        json!({"op": "create_world", "seed": 1, "obstacles": [wall]}),
        scenario(json!({"obstacles": [wall]})),
        scenario(json!({"gravity": 0})),
        scenario(json!({"spawns": [{"name": "a", "at": {"pose": pose}}]})),
        json!({"op": "spawn_actor", "session_id": session, "at": {"pose": pose}}),
        json!({"op": "spawn_actor", "session_id": session, "at": at}),
        json!({"op": "spawn_actor", "session_id": session, "at": {"lane": lane}}),
        json!({"op": "validate_map", "map": {"xodr": "", "path": "x"}}),
    ] {
        let shown = request.to_string();
        assert_eq!(
            call(&mut api, request),
            Err("invalid_request".into()),
            "{shown}"
        );
    }
}

/// Every object in every input schema, however nested, is closed.
#[test]
fn every_input_schema_is_closed() {
    fn check(name: &str, schema: &serde_json::Value) {
        if let Some(object) = schema.as_object() {
            if object.contains_key("properties") {
                assert_eq!(
                    object.get("additionalProperties"),
                    Some(&json!(false)),
                    "{name}: {schema}"
                );
            }
            object.values().for_each(|value| check(name, value));
        } else if let Some(array) = schema.as_array() {
            array.iter().for_each(|value| check(name, value));
        }
    }
    for operation in OPERATIONS {
        check(operation.name, &operation.input_schema());
    }
}

#[test]
fn duplicate_keys_are_refused() {
    let mut api = api();
    for line in [
        r#"{"op":"create_world","seed":1,"seed":2}"#,
        r#"{"op":"get_capabilities","op":"run_diagnostics"}"#,
        r#"{"op":"create_world","seed":1,"obstacles":[{"center":[9,0,1],"center":[0,0,1],"half_extents":[1,1,1]}]}"#,
    ] {
        let reply = serde_json::to_value(api.handle_line(line)).unwrap();
        assert_eq!(reply["error"]["code"], "invalid_request", "{line}: {reply}");
    }
    // The same key in different objects is not a duplicate.
    let reply = api.handle_line(
        r#"{"op":"create_world","seed":1,"obstacles":[{"center":[9,0,1],"half_extents":[1,1,1]},{"center":[19,0,1],"half_extents":[1,1,1]}]}"#,
    );
    assert!(reply.ok);
}
