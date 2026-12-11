//! The binary as a script would use it.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use sim_api::OPERATIONS;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn simctl(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_simctl"))
        .args(args)
        .current_dir(fixtures())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let input = stdin.as_bytes().to_vec();
    let writer = std::thread::spawn(move || pipe.write_all(&input));
    let output = child.wait_with_output().unwrap();
    // A command that reads nothing may close the pipe before the write.
    let _ = writer.join().unwrap();
    output
}

fn replies(output: &Output) -> Vec<Value> {
    let text = String::from_utf8(output.stdout.clone()).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}")))
        .collect()
}

/// Runs a one-shot command and returns its exit code and single reply.
fn one(args: &[&str]) -> (i32, Value) {
    let output = simctl(args, "");
    let mut replies = replies(&output);
    assert_eq!(replies.len(), 1, "{replies:?}");
    (output.status.code().unwrap(), replies.remove(0))
}

#[test]
fn one_shot_commands_answer_in_json() {
    let (code, reply) = one(&["capabilities"]);
    assert_eq!((code, &reply["ok"]), (0, &json!(true)));
    assert_eq!(
        reply["result"]["operations"].as_array().unwrap().len(),
        OPERATIONS.len()
    );

    let (code, reply) = one(&["doctor"]);
    assert_eq!(code, 0);
    assert_eq!(reply["result"]["healthy"], true);

    let (code, reply) = one(&["map", "validate", "opendrive/flat.xodr"]);
    assert_eq!(code, 0);
    assert_eq!(reply["result"]["summary"]["driving_lanes"], 2);

    let (code, reply) = one(&["map", "info", "opendrive/junction.xodr"]);
    assert_eq!(code, 0);
    assert_eq!(reply["result"]["summary"]["junctions"], 1);

    let (code, reply) = one(&["scenario", "run", "scenarios/two_cars.json"]);
    assert_eq!(code, 0);
    assert_eq!(reply["result"]["snapshot"]["tick"], 480);
}

#[test]
fn failures_have_a_stable_code_and_exit_status() {
    for (args, status, code) in [
        (
            &["map", "validate", "opendrive/none.xodr"][..],
            4,
            "file_not_found",
        ),
        (
            &["map", "validate", "opendrive/malformed.xodr"],
            3,
            "invalid_map",
        ),
        (
            &["scenario", "run", "opendrive/flat.xodr"],
            3,
            "invalid_scenario",
        ),
        (&["map", "validate"], 2, "invalid_request"),
        (&["fly"], 2, "invalid_request"),
        (&[], 2, "invalid_request"),
    ] {
        let (exit, reply) = one(args);
        assert_eq!(
            (exit, reply["error"]["code"].as_str().unwrap()),
            (status, code),
            "{args:?}"
        );
        assert_eq!(reply["ok"], false);
    }
}

#[test]
fn help_names_every_command() {
    let output = simctl(&["--help"], "");
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8(output.stdout).unwrap();
    for command in ["capabilities", "doctor", "map", "scenario", "session"] {
        assert!(help.contains(command), "{help}");
    }
}

#[test]
fn a_session_keeps_state_across_lines_under_an_explicit_id() {
    let requests = [
        json!({"op": "create_world", "seed": 5, "request_id": 1}),
        json!({"op": "spawn_actor", "session_id": "s-1",
               "at": {"pose": {"x": 0.0, "y": 0.0, "yaw": 0.0}}}),
        json!({"op": "control_vehicle", "session_id": "s-1", "actor_id": 1, "throttle": 1.0}),
        json!({"op": "advance_simulation", "session_id": "s-1", "ticks": 120}),
        json!({"op": "get_world_snapshot", "session_id": "s-1"}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n\n")).collect();
    let output = simctl(&["session"], &input);
    assert_eq!(output.status.code(), Some(0));
    let replies = replies(&output);
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[0]["request_id"], 1);
    assert_eq!(replies[4]["result"]["snapshot"]["tick"], 120);
    assert!(
        replies[4]["result"]["snapshot"]["entities"][0]["pose"]["x"]
            .as_f64()
            .unwrap()
            > 1.0
    );
}

/// One straight road of 600 m along +X with a driving lane on each side.
fn straight_road() -> String {
    "<?xml version=\"1.0\"?><OpenDRIVE><header revMajor=\"1\" revMinor=\"6\" name=\"t\"/>\
     <road id=\"1\" length=\"600\" junction=\"-1\"><planView>\
     <geometry s=\"0\" x=\"0\" y=\"0\" hdg=\"0\" length=\"600\"><line/></geometry>\
     </planView><lanes><laneSection s=\"0\">\
     <left><lane id=\"1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></left>\
     <center><lane id=\"0\" type=\"none\"/></center>\
     <right><lane id=\"-1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></right>\
     </laneSection></lanes></road></OpenDRIVE>"
        .to_string()
}

/// Seed 1 puts the only vehicle on the right lane near the start of the road,
/// where a player that arrives from behind at full throttle hits it.
#[test]
fn a_player_hitting_traffic_is_reported_in_get_traffic() {
    let requests = [
        json!({"op": "create_world", "seed": 1, "map": {"xodr": straight_road()}}),
        json!({"op": "spawn_actor", "session_id": "s-1",
               "at": {"pose": {"x": -30.0, "y": -1.75, "yaw": 0.0}}}),
        json!({"op": "enable_traffic", "session_id": "s-1", "seed": 1, "vehicles": 1,
               "near_radius": 40.0, "far_radius": 60.0, "wreck_seconds": 10.0}),
        json!({"op": "control_vehicle", "session_id": "s-1", "actor_id": 1,
               "throttle": 1.0, "brake": 0.0, "steer": 0.0, "gear": 1}),
        json!({"op": "advance_simulation", "session_id": "s-1", "ticks": 600}),
        json!({"op": "get_traffic", "session_id": "s-1"}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let output = simctl(&["session"], &input);
    assert_eq!(output.status.code(), Some(0));
    let replies = replies(&output);
    assert_eq!(replies[2]["result"]["physics"]["near_radius"], 40.0);
    let state = &replies[5]["result"];
    assert_eq!(state["collisions_total"], 1);
    let collision = &state["collisions"][0];
    assert_eq!(collision["actor_id"], 1);
    assert_eq!(collision["traffic_id"], 1);
    assert!(collision["impulse"].as_f64().unwrap() > 300.0);
    assert_eq!(state["vehicles"][0]["status"], "wrecked");
}

#[test]
fn traffic_is_driven_from_a_session() {
    let requests = [
        json!({"op": "create_world", "seed": 5, "map": {"package": "carsym-circuit"}}),
        json!({"op": "enable_traffic", "session_id": "s-1", "seed": 3, "vehicles": 12}),
        json!({"op": "advance_simulation", "session_id": "s-1", "ticks": 300}),
        json!({"op": "get_traffic", "session_id": "s-1"}),
        json!({"op": "enable_traffic", "session_id": "s-1", "seed": 3, "vehicles": 0}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let output = simctl(&["session"], &input);
    assert_eq!(output.status.code(), Some(3));
    let replies = replies(&output);
    assert_eq!(replies[3]["result"]["tick"], 300);
    assert_eq!(
        replies[3]["result"]["vehicles"].as_array().unwrap().len(),
        12
    );
    assert_eq!(replies[4]["error"]["code"], "invalid_argument");
}

#[test]
fn the_time_of_day_demand_is_driven_from_a_session() {
    let requests = [
        json!({"op": "create_world", "seed": 5, "map": {"package": "carsym-circuit"}}),
        json!({"op": "enable_traffic", "session_id": "s-1", "seed": 3, "vehicles": 20,
               "start_hour": 3.0, "time_scale": 600.0}),
        json!({"op": "advance_simulation", "session_id": "s-1", "ticks": 600}),
        json!({"op": "get_traffic", "session_id": "s-1"}),
        json!({"op": "enable_traffic", "session_id": "s-1", "seed": 3, "vehicles": 20,
               "profile": {"source": "survey", "hourly": [0.5, 0.5, 0.5, 0.5, 0.5, 0.5,
                 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5,
                 0.5, 0.5, 0.5, 0.5]}}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let output = simctl(&["session"], &input);
    assert_eq!(output.status.code(), Some(3));
    let replies = replies(&output);
    assert_eq!(replies[1]["result"]["profile_source"], "estimate");
    assert_eq!(replies[1]["result"]["target_vehicles"], 2);
    let state = &replies[3]["result"];
    // 10 simulated seconds at 600x from 03:00 is 04:40.
    let hour = state["hour"].as_f64().unwrap();
    assert!(
        (hour - (3.0 + 10.0 * 600.0 / 3600.0)).abs() < 1e-6,
        "{hour}"
    );
    assert_eq!(state["profile_source"], "estimate");
    assert!(state["target_vehicles"].as_u64().unwrap() >= 2);
    // A source that is not the estimate needs an attribution.
    assert_eq!(replies[4]["error"]["code"], "invalid_argument");
}

#[test]
fn signals_are_driven_from_a_session() {
    let requests = [
        json!({"op": "create_world", "seed": 5, "map": {"package": "carsym-circuit"}}),
        json!({"op": "enable_traffic", "session_id": "s-1", "seed": 3, "vehicles": 12}),
        json!({"op": "enable_signals", "session_id": "s-1", "mode": "synthetic", "seed": 2}),
        json!({"op": "advance_simulation", "session_id": "s-1", "ticks": 300}),
        json!({"op": "get_signals", "session_id": "s-1"}),
        json!({"op": "enable_signals", "session_id": "s-1", "mode": "synthetic", "green_seconds": 1}),
    ];
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let output = simctl(&["session"], &input);
    assert_eq!(output.status.code(), Some(3));
    let replies = replies(&output);
    let signals = replies[4]["result"]["signals"].as_array().unwrap();
    assert!(!signals.is_empty());
    assert!(signals.iter().all(|s| s["plan_source"] == "synthetic"));
    assert_eq!(replies[5]["error"]["code"], "invalid_argument");
}

#[test]
fn state_does_not_survive_the_process() {
    let create = format!("{}\n", json!({"op": "create_world", "seed": 5}));
    assert_eq!(replies(&simctl(&["session"], &create))[0]["ok"], true);
    let list = format!("{}\n", json!({"op": "list_actors", "session_id": "s-1"}));
    let output = simctl(&["session"], &list);
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(replies(&output)[0]["error"]["code"], "unknown_session");
}

#[test]
fn a_session_continues_after_bad_and_oversized_lines() {
    let capabilities = json!({"op": "get_capabilities"}).to_string();
    let huge = "x".repeat(9 << 20);
    let input = format!("nonsense\n{huge}\n{capabilities}\n");
    let output = simctl(&["session"], &input);
    // The status of the first failure.
    assert_eq!(output.status.code(), Some(2));
    let replies = replies(&output);
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["error"]["code"], "invalid_request");
    assert_eq!(replies[1]["error"]["code"], "limit_exceeded");
    assert_eq!(replies[2]["ok"], true);
}

/// A user at their own shell is not confined to a directory.
#[test]
fn the_command_line_reads_files_outside_the_working_directory() {
    let outside = fixtures().join("opendrive/flat.xodr");
    let (code, _) = one(&["map", "validate", outside.to_str().unwrap()]);
    assert_eq!(code, 0);
    let (code, _) = one(&["map", "validate", "../fixtures/opendrive/flat.xodr"]);
    assert_eq!(code, 0);
}

#[test]
fn a_device_and_an_oversized_file_are_refused() {
    // Endless: nothing but a regular file is opened.
    #[cfg(unix)]
    {
        let (code, reply) = one(&["map", "validate", "/dev/zero"]);
        assert_eq!(code, 6, "{reply}");
    }
    let big = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("oversized.xodr");
    std::fs::File::create(&big)
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    let (code, reply) = one(&["map", "validate", big.to_str().unwrap()]);
    assert_eq!(code, 5, "{reply}");
    std::fs::remove_file(big).unwrap();
}

#[test]
fn map_packages_are_managed_from_the_command_line() {
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli-packages");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_simctl"))
            .args(args)
            .current_dir(&scratch)
            .env("CARSYM_DATA_DIR", scratch.join("data"))
            .output()
            .unwrap();
        let reply = replies(&output).remove(0);
        (output.status.code().unwrap(), reply)
    };
    let source = fixtures().join("packages/hill");
    let (code, reply) = run(&["map", "pack", source.to_str().unwrap(), "hill.carsymmap"]);
    assert_eq!(code, 0, "{reply}");

    let (code, reply) = run(&["map", "validate", "hill.carsymmap"]);
    assert_eq!((code, &reply["op"]), (0, &json!("validate_map_package")));

    let (code, reply) = run(&["map", "install", "hill.carsymmap"]);
    assert_eq!((code, &reply["result"]["id"]), (0, &json!("hill-junction")));

    let (code, reply) = run(&["map", "list"]);
    assert_eq!(code, 0);
    assert_eq!(reply["result"]["maps"][1]["id"], "hill-junction");

    let (code, reply) = run(&["map", "info", "hill-junction"]);
    assert_eq!((code, &reply["op"]), (0, &json!("get_map_package")));
    assert_eq!(reply["result"]["spawn_points"][0]["name"], "salida");

    let (code, reply) = run(&["vehicle", "list"]);
    assert_eq!(code, 0);
    assert_eq!(reply["result"]["vehicles"][0]["id"], "sedan");

    let (code, reply) = run(&["vehicle", "catalogue"]);
    assert_eq!((code, &reply["op"]), (0, &json!("list_vehicle_catalogue")));
    assert_eq!(reply["result"]["vehicles"].as_array().unwrap().len(), 39);
    assert_eq!(reply["result"]["vehicles"][0]["id"], "ambulance");
    assert_eq!(
        reply["result"]["vehicles"][0]["provenance"],
        "vehicle.ford.ambulance"
    );

    let (code, reply) = run(&["map", "info", "nothing"]);
    assert_eq!((code, &reply["error"]["code"]), (4, &json!("unknown_map")));

    std::fs::write(scratch.join("junk.carsymmap"), b"junk").unwrap();
    let (code, reply) = run(&["map", "install", "junk.carsymmap"]);
    assert_eq!(
        (code, &reply["error"]["code"]),
        (3, &json!("invalid_package"))
    );
}

/// Reading a pipe would block for ever, so only regular files are read.
#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_instead_of_waited_for() {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("fifo");
    std::fs::create_dir_all(&directory).unwrap();
    let pipe = directory.join("pipe.carsymmap");
    let _ = std::fs::remove_file(&pipe);
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    for command in [["map", "install"], ["map", "validate"], ["scenario", "run"]] {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_simctl"))
            .args(command)
            .arg(&pipe)
            .env("CARSYM_DATA_DIR", directory.join("data"))
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > std::time::Duration::from_secs(10) {
                child.kill().unwrap();
                panic!("{command:?} hangs on a pipe");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let output = child.wait_with_output().unwrap();
        let reply = String::from_utf8(output.stdout).unwrap();
        assert!(reply.contains("path_not_allowed"), "{command:?}: {reply}");
        assert_eq!(output.status.code(), Some(6), "{command:?}");
    }
}

#[test]
fn a_recording_is_saved_by_a_session_and_checked_by_replay_run() {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-replay");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("drive.carsymrec");
    let session = [
        json!({"op": "create_world", "seed": 4, "record": true,
               "map": {"package": "carsym-circuit"}}),
        json!({"op": "spawn_actor", "session_id": "s-1", "at": {"spawn_point": "salida"}}),
        json!({"op": "control_vehicle", "session_id": "s-1", "actor_id": 1, "throttle": 0.6}),
        json!({"op": "advance_simulation", "session_id": "s-1", "ticks": 150}),
        json!({"op": "save_recording", "session_id": "s-1", "path": file}),
    ];
    let lines: String = session.iter().map(|line| format!("{line}\n")).collect();
    assert!(simctl(&["session"], &lines).status.success());

    let path = file.to_str().unwrap();
    let (code, reply) = one(&["replay", "run", path]);
    assert_eq!(code, 0, "{reply}");
    assert_eq!(reply["result"]["matched"], true);
    assert_eq!(reply["result"]["completed_ticks"], 150);

    // A divergence is a reply, and a failing exit status.
    let text = std::fs::read_to_string(&file).unwrap();
    let changed = text.replacen("\"throttle\":0.6", "\"throttle\":0.61", 1);
    assert_ne!(changed, text);
    std::fs::write(&file, changed).unwrap();
    let (code, reply) = one(&["replay", "run", path]);
    assert_eq!((code, &reply["ok"]), (3, &json!(true)), "{reply}");
    assert_eq!(reply["result"]["matched"], false);
    assert_eq!(reply["result"]["divergence"]["tick"], 60);

    std::fs::write(&file, "{}").unwrap();
    let (code, reply) = one(&["replay", "run", path]);
    assert_eq!(code, 3);
    assert_eq!(reply["error"]["code"], "invalid_recording");
}
