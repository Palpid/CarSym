//! G08: a run recorded through one interface replays through the others to the
//! same state and event hashes, bit for bit. One build on one platform: nothing
//! is claimed across either.
//!
//! The Godot tests are ignored by default because they need Godot and the built
//! extension; `ci/godot-smoke.sh` runs them.

use std::path::{Path, PathBuf};

use integration_tests::{Mcp, godot, simctl};
use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits, Request};

/// An empty directory for one test.
fn scratch(name: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(directory.join("recordings")).unwrap();
    directory
}

fn mcp_in(root: &Path) -> Mcp {
    let mut mcp = Mcp::start(&["--root", root.to_str().unwrap()]);
    mcp.initialize();
    mcp
}

/// Two vehicles on the circuit, one of them into the barrier, and a save.
fn drive(save_as: &str) -> Vec<(&'static str, Value)> {
    let control = |actor: u64, tick: u64, throttle: f64, steer: f64| {
        (
            "control_vehicle",
            json!({"session_id": "s-1", "actor_id": actor, "tick": tick,
                   "throttle": throttle, "steer": steer}),
        )
    };
    let spawn = |at: Value| ("spawn_actor", json!({"session_id": "s-1", "at": at}));
    vec![
        (
            "create_world",
            json!({"seed": 13, "map": {"package": "carsym-circuit"}, "record": true}),
        ),
        spawn(json!({"lane": {"road": "4", "section": 0, "lane": -1, "s": 50.0}})),
        spawn(json!({"spawn_point": "salida"})),
        control(1, 0, 1.0, 0.0),
        control(2, 30, 0.5, 0.04),
        control(2, 200, 0.8, -0.02),
        (
            "advance_simulation",
            json!({"session_id": "s-1", "ticks": 480}),
        ),
        (
            "save_recording",
            json!({"session_id": "s-1", "path": save_as}),
        ),
    ]
}

fn record_with_the_command_line(file: &Path) {
    let lines: Vec<Value> = drive(file.to_str().unwrap())
        .into_iter()
        .map(|(op, mut arguments)| {
            arguments["op"] = json!(op);
            arguments
        })
        .collect();
    let replies = simctl(&["session"], &lines);
    assert!(replies.iter().all(|r| r["ok"] == true), "{replies:?}");
}

fn record_with_mcp(root: &Path, name: &str) {
    let mut mcp = mcp_in(root);
    for (op, arguments) in drive(name) {
        mcp.tool(op, arguments);
    }
}

/// Replays a file through the API, the command line and MCP, which must agree
/// with the recording and with each other; returns the final snapshot.
fn replayed_everywhere(root: &Path, name: &str) -> String {
    let file = root.join(name);
    let recording: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut api = Api::new(Limits::default(), FileAccess::root(root).unwrap());
    let request = Request::parse("replay_recording", json!({"recording": {"path": name}})).unwrap();
    let through_api = serde_json::to_value(api.execute(request).unwrap()).unwrap();
    let through_cli =
        simctl(&["replay", "run", file.to_str().unwrap()], &[]).remove(0)["result"].clone();
    let through_mcp = mcp_in(root).tool("replay_recording", json!({"recording": {"path": name}}));

    assert_eq!(through_api["matched"], true, "{through_api}");
    assert_eq!(through_api["actual"], recording["end"]);
    let checkpoints = recording["checkpoints"].as_array().unwrap().len();
    assert_eq!(through_api["checkpoints_checked"], checkpoints);
    assert_eq!(through_cli.to_string(), through_api.to_string(), "CLI");
    assert_eq!(through_mcp.to_string(), through_api.to_string(), "MCP");
    through_api["snapshot"].to_string()
}

/// The snapshot Godot wrote, in the key order of the others; every bit of every
/// number stays.
fn snapshot_of(written: &Value) -> String {
    let snapshot: Value = serde_json::from_str(written["snapshot"].as_str().unwrap()).unwrap();
    snapshot.to_string()
}

#[test]
fn a_recording_replays_identically_through_the_api_cli_and_mcp() {
    let root = scratch("g08-interfaces");
    record_with_the_command_line(&root.join("cli.carsymrec"));
    record_with_mcp(&root, "mcp.carsymrec");
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    // The same run recorded by two processes is the same file.
    assert_eq!(read("cli.carsymrec"), read("mcp.carsymrec"));
    replayed_everywhere(&root, "cli.carsymrec");
    replayed_everywhere(&root, "mcp.carsymrec");
}

#[test]
#[ignore = "needs Godot and the built extension: ci/godot-smoke.sh"]
fn a_drive_recorded_in_godot_replays_identically_in_cli_and_mcp() {
    let data = scratch("g08-from-godot");
    // Into the barrier at the top of the climb, with uneven render frames.
    let world = data.join("world.json");
    std::fs::write(
        &world,
        json!({"seed": 5, "map": {"package": "carsym-circuit"}, "vehicle": "van",
               "spawn": {"lane": {"road": "4", "section": 0, "lane": -1, "s": 40.0}}})
        .to_string(),
    )
    .unwrap();
    let written = godot(
        &Path::new(env!("CARGO_TARGET_TMPDIR")).join("g08-record.json"),
        &["record", "420", world.to_str().unwrap()],
        &[("CARSYM_DATA_DIR", &data)],
    );
    let written: Value = serde_json::from_str(&written).unwrap();
    let name = format!("recordings/{}", written["name"].as_str().unwrap());
    let recording = std::fs::read_to_string(data.join(&name)).unwrap();
    assert!(
        recording.contains(r#""id":"carsym-circuit""#),
        "{recording}"
    );
    assert_eq!(replayed_everywhere(&data, &name), snapshot_of(&written));
}

#[test]
#[ignore = "needs Godot and the built extension: ci/godot-smoke.sh"]
fn recordings_from_cli_and_mcp_replay_identically_in_godot() {
    let data = scratch("g08-into-godot");
    record_with_the_command_line(&data.join("recordings/drive-0001.carsymrec"));
    record_with_mcp(&data, "recordings/drive-0002.carsymrec");
    for name in ["drive-0001.carsymrec", "drive-0002.carsymrec"] {
        let expected = replayed_everywhere(&data, &format!("recordings/{name}"));
        // Godot compares the same hashes at every checkpoint and at the end.
        let written = godot(
            &Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("g08-{name}.json")),
            &["playback", name],
            &[("CARSYM_DATA_DIR", &data)],
        );
        let written: Value = serde_json::from_str(&written).unwrap();
        assert_eq!(written["divergence"], -1, "{written}");
        assert_eq!(snapshot_of(&written), expected);
    }
}
