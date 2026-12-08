//! G03: the same configuration, seed, commands and ticks give the same snapshot
//! through the Rust API, the command line, MCP and Godot. The tolerance is zero:
//! one build on one platform.
//!
//! The Godot tests are ignored by default because they need Godot and the built
//! extension; `ci/godot-smoke.sh` runs them.

use integration_tests::{Mcp, fixtures, simctl, workspace};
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

/// Runs `res://tests/replay.gd` inside Godot and returns what it wrote.
fn godot(output: &str, args: &[&str]) -> String {
    let output = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(output);
    let _ = std::fs::remove_file(&output);
    let program = std::env::var_os("GODOT").unwrap_or_else(|| "godot".into());
    let run = std::process::Command::new(program)
        .args(["--headless", "--path"])
        .arg(workspace().join("apps/godot-project"))
        .args(["--script", "res://tests/replay.gd", "--"])
        .args(args)
        .arg(&output)
        .output()
        .expect("godot");
    let log = [run.stdout, run.stderr].concat();
    let log = String::from_utf8_lossy(&log);
    assert!(
        run.status.success() && !log.contains("SCRIPT ERROR"),
        "{log}"
    );
    std::fs::read_to_string(output).unwrap()
}

/// The last result of the steps sent as JSON lines through the GDExtension.
fn through_godot(name: &str, steps: &[(&str, Value)]) -> Value {
    let lines: String = steps
        .iter()
        .map(|(op, arguments)| {
            let mut line = arguments.clone();
            line["op"] = json!(op);
            format!("{line}\n")
        })
        .collect();
    let requests = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&requests, lines).unwrap();
    let root = fixtures();
    let args = [
        "requests",
        root.to_str().unwrap(),
        requests.to_str().unwrap(),
    ];
    let replies: Vec<Value> = godot(&format!("{name}.replies"), &args)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), steps.len());
    assert!(replies.iter().all(|r| r["ok"] == true), "{replies:?}");
    replies.last().unwrap()["result"].clone()
}

#[test]
#[ignore = "needs Godot and the built extension: ci/godot-smoke.sh"]
fn godot_requests_and_scenarios_match_the_api() {
    let steps = requests();
    let api = snapshot_of(&through_the_api(&steps));
    assert_eq!(snapshot_of(&through_godot("drive.jsonl", &steps)), api);

    let steps = [(
        "run_scenario",
        json!({"scenario": {"path": "scenarios/two_cars.json"}}),
    )];
    let api = through_the_api(&steps).to_string();
    assert_eq!(
        through_godot("scenario.jsonl", &steps).to_string(),
        api,
        "scenario"
    );
}

/// The path the game uses on the included map: one render frame per tick,
/// holding the throttle.
#[test]
#[ignore = "needs Godot and the built extension: ci/godot-smoke.sh"]
fn the_godot_render_loop_matches_the_api() {
    let mut world = json!({"seed": 1, "map": {"package": "carsym-circuit"}, "vehicle": "sedan",
                           "spawn": {"spawn_point": "salida"}});
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("frames-world.json");
    std::fs::write(&file, world.to_string()).unwrap();
    let spawn = world.as_object_mut().unwrap().remove("spawn").unwrap();
    // Long enough to cross the junction.
    let ticks = 600;
    let steps = [
        ("create_world", world),
        ("spawn_actor", json!({"session_id": "s-1", "at": spawn})),
        (
            "control_vehicle",
            json!({"session_id": "s-1", "actor_id": 1, "throttle": 1.0}),
        ),
        (
            "advance_simulation",
            json!({"session_id": "s-1", "ticks": ticks}),
        ),
        ("get_world_snapshot", json!({"session_id": "s-1"})),
    ];
    let api = snapshot_of(&through_the_api(&steps));

    let written = godot(
        "frames.json",
        &["frames", &ticks.to_string(), file.to_str().unwrap()],
    );
    let snapshot: Value = serde_json::from_str(&written).unwrap();
    assert!(
        snapshot["entities"][0]["pose"]["x"].as_f64().unwrap() > 90.0,
        "{snapshot}"
    );
    assert_eq!(snapshot.to_string(), api);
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

/// A drive on an elevated map: the outcome, and the surface it happened on.
fn map_requests() -> Vec<Vec<(&'static str, Value)>> {
    let create = (
        "create_world",
        json!({"seed": 11, "map": {"path": "opendrive/hill-junction.xodr"}}),
    );
    let lane = json!({"road": "1", "section": 0, "lane": -1});
    let drive = vec![
        create.clone(),
        (
            "spawn_actor",
            json!({"session_id": "s-1", "at": {"lane": lane}}),
        ),
        (
            "control_vehicle",
            json!({"session_id": "s-1", "actor_id": 1, "throttle": 0.8, "steer": 0.02}),
        ),
        (
            "advance_simulation",
            json!({"session_id": "s-1", "ticks": 420}),
        ),
        ("get_world_snapshot", json!({"session_id": "s-1"})),
    ];
    let surface = vec![create, ("get_road_surface", json!({"session_id": "s-1"}))];
    let scenario = vec![(
        "run_scenario",
        json!({"scenario": {"path": "scenarios/hill_drive.json"}}),
    )];
    // The included map package: a spawn point, another vehicle and a drive
    // into the junction.
    let circuit = (
        "create_world",
        json!({"seed": 3, "map": {"package": "carsym-circuit"}, "vehicle": "compact"}),
    );
    let package = vec![
        circuit.clone(),
        (
            "spawn_actor",
            json!({"session_id": "s-1", "at": {"spawn_point": "salida"}}),
        ),
        (
            "control_vehicle",
            json!({"session_id": "s-1", "actor_id": 1, "throttle": 0.9}),
        ),
        (
            "advance_simulation",
            json!({"session_id": "s-1", "ticks": 600}),
        ),
        ("get_world_snapshot", json!({"session_id": "s-1"})),
    ];
    // Into the barrier at the top of the climb.
    let crash = vec![
        circuit.clone(),
        (
            "spawn_actor",
            json!({"session_id": "s-1",
                   "at": {"lane": {"road": "4", "section": 0, "lane": -1, "s": 50.0}}}),
        ),
        (
            "control_vehicle",
            json!({"session_id": "s-1", "actor_id": 1, "throttle": 1.0}),
        ),
        (
            "advance_simulation",
            json!({"session_id": "s-1", "ticks": 480}),
        ),
        ("get_events", json!({"session_id": "s-1"})),
    ];
    let boxes = vec![circuit, ("get_obstacles", json!({"session_id": "s-1"}))];
    let catalogue = vec![
        ("list_vehicles", json!({})),
        ("get_map_package", json!({"id": "carsym-circuit"})),
    ];
    vec![drive, surface, scenario, package, catalogue, crash, boxes]
}

#[test]
fn a_drive_on_a_map_is_identical_everywhere() {
    for steps in map_requests() {
        let api = through_the_api(&steps).to_string();
        assert_eq!(through_the_command_line(&steps).to_string(), api, "CLI");
        assert_eq!(through_mcp(&steps).to_string(), api, "MCP");
    }
    let [drive, surface, scenario, package, _, crash, _] = &map_requests()[..] else {
        panic!("seven runs");
    };
    let events = through_the_api(crash)["events"].to_string();
    assert!(events.contains(r#""kind":"obstacle""#), "{events}");
    // Through the junction and beyond, still on the road.
    let car = through_the_api(package)["snapshot"]["entities"][0]["pose"].clone();
    assert!(car["x"].as_f64().unwrap() > 90.0, "{car}");
    assert!(car["z"].as_f64().unwrap() < 1.0, "{car}");
    // The car really climbed, and the surface really is there.
    let car = through_the_api(drive)["snapshot"]["entities"][0]["pose"].clone();
    assert!(car["x"].as_f64().unwrap() > 20.0, "{car}");
    assert!(car["z"].as_f64().unwrap() > 2.0, "{car}");
    assert!(through_the_api(surface)["triangles_total"].as_u64() > Some(100));
    assert_eq!(through_the_api(scenario)["events_total"], 3);
}

#[test]
#[ignore = "needs Godot and the built extension: ci/godot-smoke.sh"]
fn godot_drives_on_a_map_like_the_api() {
    for (index, steps) in map_requests().iter().enumerate() {
        let api = through_the_api(steps).to_string();
        let godot = through_godot(&format!("map-{index}.jsonl"), steps).to_string();
        assert_eq!(godot, api, "run {index}");
    }
}
