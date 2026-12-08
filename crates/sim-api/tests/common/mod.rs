#![allow(dead_code)]

use std::path::PathBuf;

use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits};

pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

pub fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).unwrap()
}

pub fn api() -> Api {
    Api::new(Limits::default(), FileAccess::Disabled)
}

/// Sends one JSON request and returns the result, or the error code.
pub fn call(api: &mut Api, request: Value) -> Result<Value, String> {
    let reply = serde_json::to_value(api.handle_line(&request.to_string())).unwrap();
    if reply["ok"] == true {
        Ok(reply["result"].clone())
    } else {
        Err(reply["error"]["code"].as_str().unwrap().to_string())
    }
}

pub fn ok(api: &mut Api, request: Value) -> Value {
    let shown = request.to_string();
    call(api, request).unwrap_or_else(|code| panic!("{shown}: {code}"))
}

pub fn world(api: &mut Api) -> String {
    let created = ok(api, json!({"op": "create_world", "seed": 1}));
    created["session_id"].as_str().unwrap().to_string()
}

pub fn spawn(api: &mut Api, session: &str, x: f64, y: f64) -> u64 {
    let request = json!({
        "op": "spawn_actor",
        "session_id": session,
        "at": {"pose": {"x": x, "y": y, "yaw": 0.0}},
    });
    ok(api, request)["actor_id"].as_u64().unwrap()
}
