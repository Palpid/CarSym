//! G08: a world is recorded as its inputs, replayed, and compared by state and
//! event hashes. Recording files are untrusted.

mod common;

use common::{api, call, ok};
use serde_json::{Value, json};
use sim_api::{Api, ErrorCode, FileAccess, Limits, Recording, RecordingStore};

/// Drives two cars on the circuit, one into the barrier, with changing inputs
/// and a vehicle that is removed on the way.
fn record(api: &mut Api) -> (Value, Value) {
    let session = ok(
        api,
        json!({"op": "create_world", "seed": 9, "map": {"package": "carsym-circuit"},
               "vehicle": "compact", "record": true}),
    )["session_id"]
        .clone();
    let spawn = |api: &mut Api, at: Value| {
        ok(
            api,
            json!({"op": "spawn_actor", "session_id": session, "at": at}),
        )["actor_id"]
            .clone()
    };
    let advance = |api: &mut Api, ticks: u32| {
        ok(
            api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": ticks}),
        );
    };
    let control = |api: &mut Api, actor: &Value, throttle: f64, steer: f64, tick: Option<u64>| {
        ok(
            api,
            json!({"op": "control_vehicle", "session_id": session, "actor_id": actor,
                   "throttle": throttle, "steer": steer, "tick": tick}),
        );
    };
    let first = spawn(
        api,
        json!({"lane": {"road": "4", "section": 0, "lane": -1, "s": 50.0}}),
    );
    let second = spawn(api, json!({"spawn_point": "salida"}));
    control(api, &first, 1.0, 0.0, None);
    control(api, &second, 0.4, 0.05, Some(90));
    advance(api, 100);
    control(api, &second, 0.7, -0.03, None);
    advance(api, 233);
    ok(
        api,
        json!({"op": "destroy_actor", "session_id": session, "actor_id": second}),
    );
    let late = spawn(api, json!({"spawn_point": "ramal"}));
    control(api, &late, 0.3, 0.0, None);
    advance(api, 167);
    let snapshot = ok(
        api,
        json!({"op": "get_world_snapshot", "session_id": session}),
    )["snapshot"]
        .clone();
    let saved = ok(api, json!({"op": "save_recording", "session_id": session}));
    (saved, snapshot)
}

fn replay(api: &mut Api, recording: &Value) -> Result<Value, String> {
    call(
        api,
        json!({"op": "replay_recording", "recording": {"inline": recording}}),
    )
}

#[test]
fn a_recorded_drive_replays_to_the_same_state_and_events() {
    let mut api = api();
    let (saved, snapshot) = record(&mut api);
    assert_eq!(saved["ticks"], 500);
    assert_eq!(saved["truncated"], false);
    assert_eq!(saved["checkpoints"], 8);
    let recording = saved["recording"].clone();
    assert_eq!(recording["format"], "carsym-recording");
    assert_eq!(recording["version"], 1);
    assert_eq!(recording["map"]["id"], "carsym-circuit");
    assert_eq!(recording["map"]["version"], "1.1.0");
    assert_eq!(recording["map"]["sha256"].as_str().unwrap().len(), 64);
    // Inputs are kept where they change, not once per step.
    assert!(
        recording["commands"].as_array().unwrap().len() < 12,
        "{recording}"
    );

    // In a process that never saw the drive.
    let report = replay(&mut common::api(), &recording).unwrap();
    assert_eq!(report["matched"], true, "{report}");
    assert_eq!(report["divergence"], Value::Null);
    assert_eq!(report["completed_ticks"], 500);
    assert_eq!(report["checkpoints_checked"], 8);
    assert_eq!(report["actual"], saved["end"]);
    assert_eq!(report["snapshot"].to_string(), snapshot.to_string());
}

#[test]
fn the_first_divergence_is_reported() {
    let mut api = api();
    let (saved, _) = record(&mut api);
    let mut recording = saved["recording"].clone();
    // The second input of the second car, at tick 100.
    let commands = recording["commands"].as_array_mut().unwrap();
    let changed = commands
        .iter_mut()
        .find(|command| command["tick"] == 100 && command["type"] == "input")
        .unwrap();
    changed["throttle"] = 0.71.into();
    let report = replay(&mut api, &recording).unwrap();
    assert_eq!(report["matched"], false, "{report}");
    let divergence = &report["divergence"];
    assert_eq!(divergence["kind"], "state", "{divergence}");
    assert_eq!(divergence["tick"], 120);
    assert_eq!(divergence["last_matching_tick"], 60);

    // A command that the world refuses is a divergence too.
    let mut recording = saved["recording"].clone();
    recording["commands"][0]["pose"]["z"] = (-50.0).into();
    let report = replay(&mut api, &recording).unwrap();
    assert_eq!(report["divergence"]["kind"], "command", "{report}");
    assert_eq!(report["divergence"]["tick"], 0);
}

#[test]
fn a_replay_can_be_stepped_and_watched_but_not_driven() {
    let mut api = api();
    let (saved, snapshot) = record(&mut api);
    let opened = ok(
        &mut api,
        json!({"op": "open_replay", "recording": {"inline": saved["recording"]}}),
    );
    assert_eq!(opened["ticks"], 500);
    assert_eq!(opened["vehicle"], "compact");
    let session = opened["session_id"].clone();
    let actors = ok(
        &mut api,
        json!({"op": "list_actors", "session_id": session}),
    );
    assert_eq!(actors["actors"].as_array().unwrap().len(), 2);
    for request in [
        json!({"op": "control_vehicle", "session_id": session, "actor_id": 1}),
        json!({"op": "destroy_actor", "session_id": session, "actor_id": 1}),
        json!({"op": "spawn_actor", "session_id": session,
               "at": {"spawn_point": "salida"}}),
    ] {
        assert_eq!(call(&mut api, request).unwrap_err(), "invalid_argument");
    }
    let mut advanced = Value::Null;
    for _ in 0..80 {
        advanced = ok(
            &mut api,
            json!({"op": "advance_simulation", "session_id": session, "ticks": 7}),
        );
    }
    assert_eq!(advanced["tick"], 500);
    assert_eq!(advanced["replay"]["finished"], true, "{advanced}");
    assert_eq!(advanced["replay"]["divergence"], Value::Null);
    let after = ok(
        &mut api,
        json!({"op": "get_world_snapshot", "session_id": session}),
    );
    assert_eq!(after["snapshot"].to_string(), snapshot.to_string());
}

#[test]
fn a_recording_of_another_map_build_or_platform_is_refused() {
    let mut api = api();
    let (saved, _) = record(&mut api);
    let changed = |pointer: &str, value: Value| {
        let mut recording = saved["recording"].clone();
        *recording.pointer_mut(pointer).unwrap() = value;
        recording
    };
    let zeros = "0".repeat(64);
    for (pointer, value, code) in [
        ("/map/version", json!("1.0.0"), "recording_mismatch"),
        ("/map/sha256", json!(zeros), "recording_mismatch"),
        ("/map/id", json!("nowhere"), "unknown_map"),
        ("/version", json!(2), "unsupported_recording"),
        ("/app_version", json!("9.9.9"), "unsupported_recording"),
        ("/platform", json!("plan9-mips"), "unsupported_recording"),
        ("/vehicle", json!("tank"), "invalid_argument"),
    ] {
        let found = replay(&mut api, &changed(pointer, value)).unwrap_err();
        assert_eq!(found, code, "{pointer}");
    }
}

#[test]
fn hostile_recordings_are_refused() {
    let mut api = api();
    let (saved, _) = record(&mut api);
    let recording = saved["recording"].clone();
    let refused = |api: &mut Api, change: &dyn Fn(&mut Value)| {
        let mut hostile = recording.clone();
        change(&mut hostile);
        replay(api, &hostile).unwrap_err()
    };
    // Skipping checks, disorder and commands that never apply.
    assert_eq!(
        refused(&mut api, &|r| {
            r["checkpoints"].as_array_mut().unwrap().remove(2);
        }),
        "invalid_recording"
    );
    assert_eq!(
        refused(&mut api, &|r| r["checkpoint_interval"] = 0.into()),
        "invalid_recording"
    );
    assert_eq!(
        refused(&mut api, &|r| {
            r["commands"].as_array_mut().unwrap().reverse();
        }),
        "invalid_recording"
    );
    assert_eq!(
        refused(&mut api, &|r| r["end"]["state"] = "abc".into()),
        "invalid_recording"
    );
    // Unbounded work.
    assert_eq!(
        refused(&mut api, &|r| r["ticks"] = u64::MAX.into()),
        "limit_exceeded"
    );
    assert_eq!(
        refused(&mut api, &|r| {
            let spawn = r["commands"][0].clone();
            let commands = r["commands"].as_array_mut().unwrap();
            commands.splice(0..0, std::iter::repeat_n(spawn, 200));
        }),
        "limit_exceeded"
    );
    // Not the schema: refused while the request is read.
    assert_eq!(
        refused(&mut api, &|r| r["on_load"] = "x".into()),
        "invalid_request"
    );
}

/// A copy of `recording` whose commands are `commands`, over `ticks` steps,
/// with the right number of checkpoints.
fn with_commands(recording: &Value, ticks: u64, commands: Vec<Value>) -> Value {
    let mut hostile = recording.clone();
    hostile["ticks"] = ticks.into();
    hostile["commands"] = commands.into();
    // Hashes that no run gives, but well formed and in the right places.
    let hash = "0".repeat(64);
    hostile["checkpoints"] = (1..=ticks / 60)
        .map(|n| json!({"tick": n * 60, "state": hash, "events": hash}))
        .collect();
    hostile
}

fn spawn_command(tick: u64, x: f64) -> Value {
    json!({"type": "spawn", "tick": tick, "pose": {"x": x, "y": 0.0, "z": 0.5, "yaw": 0.0}})
}

#[test]
fn a_recording_cannot_outlive_its_actor_limit_with_commands_that_do_nothing() {
    let mut api = api();
    let (saved, _) = record(&mut api);
    let recording = &saved["recording"];
    // A spawn, then the removal of an actor that never existed, over and over:
    // the old count went down for each removal and never reached the limit.
    let commands: Vec<Value> = (0..2_000)
        .flat_map(|i| {
            [
                spawn_command(0, 10.0 * f64::from(i)),
                json!({"type": "destroy", "tick": 0, "actor_id": 900_000 + i}),
            ]
        })
        .collect();
    let hostile = with_commands(recording, 36_000, commands);
    assert_eq!(replay(&mut api, &hostile).unwrap_err(), "invalid_recording");
    // Removing an actor twice, or one that is already gone.
    let twice = vec![
        spawn_command(0, 0.0),
        json!({"type": "destroy", "tick": 1, "actor_id": 1}),
        json!({"type": "destroy", "tick": 1, "actor_id": 1}),
    ];
    let hostile = with_commands(recording, 10, twice);
    assert_eq!(replay(&mut api, &hostile).unwrap_err(), "invalid_recording");
}

#[test]
fn a_recording_cannot_demand_more_work_than_the_server_allows() {
    let mut api = api();
    let (saved, _) = record(&mut api);
    // The most vehicles for the most ticks: far more work than a replay may take.
    let commands: Vec<Value> = (0..128)
        .map(|i| spawn_command(0, 10.0 * f64::from(i)))
        .collect();
    let hostile = with_commands(&saved["recording"], 36_000, commands);
    assert_eq!(replay(&mut api, &hostile).unwrap_err(), "limit_exceeded");
}

#[test]
fn a_recording_must_carry_the_checkpoints_of_its_length() {
    let mut api = api();
    let (saved, _) = record(&mut api);
    let mut hostile = saved["recording"].clone();
    hostile["checkpoint_interval"] = 3_600.into();
    hostile["checkpoints"] = json!([]);
    assert_eq!(replay(&mut api, &hostile).unwrap_err(), "invalid_recording");
}

#[test]
fn recording_files_are_confined_bounded_and_never_overwritten() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("replay-root");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut api = Api::new(Limits::default(), FileAccess::root(&root).unwrap());
    let session = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "record": true}),
    )["session_id"]
        .clone();
    ok(
        &mut api,
        json!({"op": "spawn_actor", "session_id": session,
               "at": {"pose": {"x": 0.0, "y": 0.0, "yaw": 0.0}}}),
    );
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 90}),
    );
    let save = |path: &str| json!({"op": "save_recording", "session_id": session, "path": path});
    let saved = ok(&mut api, save("run.carsymrec"));
    assert_eq!(saved["path"], "run.carsymrec");
    assert_eq!(saved["recording"], Value::Null);
    assert_eq!(
        call(&mut api, save("run.carsymrec")).unwrap_err(),
        "invalid_argument"
    );
    assert_eq!(
        call(&mut api, save("../out.carsymrec")).unwrap_err(),
        "path_not_allowed"
    );
    let from = |path: &str| json!({"op": "replay_recording", "recording": {"path": path}});
    assert_eq!(ok(&mut api, from("run.carsymrec"))["matched"], true);

    std::fs::write(root.join("junk"), "{\"format\":").unwrap();
    std::fs::write(root.join("deep"), "[".repeat(100_000)).unwrap();
    std::fs::write(root.join("big"), vec![b' '; (8 << 20) + 1]).unwrap();
    let text = std::fs::read_to_string(root.join("run.carsymrec")).unwrap();
    let doubled = text.replacen("\"seed\":1", "\"seed\":1,\"seed\":2", 1);
    assert_ne!(doubled, text);
    std::fs::write(root.join("doubled"), doubled).unwrap();
    for (path, code) in [
        ("junk", "invalid_recording"),
        ("deep", "invalid_recording"),
        ("doubled", "invalid_recording"),
        ("big", "limit_exceeded"),
        ("/etc/passwd", "path_not_allowed"),
    ] {
        assert_eq!(call(&mut api, from(path)).unwrap_err(), code, "{path}");
    }
}

#[test]
fn recording_is_bounded_and_only_for_maps_it_can_name() {
    let limits = Limits {
        max_recording_ticks: 100,
        ..Limits::default()
    };
    let mut short = Api::new(limits, FileAccess::Disabled);
    let session = ok(
        &mut short,
        json!({"op": "create_world", "seed": 1, "record": true}),
    )["session_id"]
        .clone();
    ok(
        &mut short,
        json!({"op": "advance_simulation", "session_id": session, "ticks": 150}),
    );
    let saved = ok(
        &mut short,
        json!({"op": "save_recording", "session_id": session}),
    );
    assert_eq!(saved["ticks"], 100);
    assert_eq!(saved["truncated"], true);
    assert_eq!(
        replay(&mut short, &saved["recording"]).unwrap()["matched"],
        true
    );

    let mut api = api();
    let silent = common::world(&mut api);
    assert_eq!(
        call(
            &mut api,
            json!({"op": "save_recording", "session_id": silent})
        )
        .unwrap_err(),
        "invalid_argument"
    );
    let inline = common::fixture("opendrive/flat.xodr");
    assert_eq!(
        call(
            &mut api,
            json!({"op": "create_world", "seed": 1, "record": true, "map": {"xodr": inline}})
        )
        .unwrap_err(),
        "invalid_argument"
    );
}

#[test]
fn the_recording_directory_numbers_lists_and_loads_without_overwriting() {
    let data = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("recording-store");
    let _ = std::fs::remove_dir_all(&data);
    let store = RecordingStore::new(&data);
    assert_eq!(store.list().unwrap(), Vec::<String>::new());
    let mut api = api();
    let (saved, _) = record(&mut api);
    let recording: Recording = serde_json::from_value(saved["recording"].clone()).unwrap();
    let first = store.save(&recording, &Limits::default()).unwrap();
    let second = store.save(&recording, &Limits::default()).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        store.list().unwrap(),
        ["drive-0002.carsymrec", "drive-0001.carsymrec"]
    );
    let loaded = store
        .load("drive-0001.carsymrec", &Limits::default())
        .unwrap();
    assert_eq!(loaded, recording);
    // Only a name in that directory: no paths.
    for name in ["../drive-0001.carsymrec", "/etc/hostname", "drive-0001"] {
        let error = store.load(name, &Limits::default()).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{name}");
    }
}
