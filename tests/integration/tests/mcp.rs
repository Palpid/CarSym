//! The real MCP server, spoken to over stdio (G05 partial, G11 partial).

use integration_tests::{Mcp, fixtures};
use serde_json::{Value, json};
use sim_api::OPERATIONS;

#[test]
fn the_handshake_advertises_tools_and_nothing_else() {
    let mut mcp = Mcp::start(&[]);
    let info = mcp.initialize();
    assert_eq!(info["serverInfo"]["name"], "carsym-sim", "{info}");
    let capabilities = info["capabilities"].as_object().unwrap();
    assert_eq!(capabilities.keys().collect::<Vec<_>>(), ["tools"]);
    assert!(mcp.close());
}

#[test]
fn every_operation_is_a_tool_with_input_and_output_schemas() {
    let mut mcp = Mcp::connected();
    let tools = mcp.tools();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    let operations: Vec<&str> = OPERATIONS.iter().map(|o| o.name).collect();
    assert_eq!(names, operations);
    for tool in &tools {
        let name = &tool["name"];
        assert_eq!(tool["inputSchema"]["type"], "object", "{name}");
        assert_eq!(tool["outputSchema"]["type"], "object", "{name}");
        assert!(!tool["description"].as_str().unwrap().is_empty(), "{name}");
    }
    let by_name = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap().clone();
    let create = by_name("create_world")["inputSchema"].clone();
    assert_eq!(create["required"], json!(["seed"]));
    assert_eq!(create["additionalProperties"], false);
    assert_eq!(by_name("list_actors")["annotations"]["readOnlyHint"], true);
    assert_eq!(by_name("spawn_actor")["annotations"]["readOnlyHint"], false);
}

/// The members a schema requires, at the top level, must be present.
fn assert_matches_output_schema(tools: &[Value], name: &str, result: &Value) {
    let tool = tools.iter().find(|t| t["name"] == name).unwrap();
    let schema = &tool["outputSchema"];
    for member in schema["required"].as_array().into_iter().flatten() {
        let member = member.as_str().unwrap();
        assert!(!result[member].is_null(), "{name} lacks {member}: {result}");
    }
    for member in result.as_object().unwrap().keys() {
        let declared = schema["properties"].get(member).is_some();
        assert!(declared, "{name} returns undeclared {member}");
    }
}

#[test]
fn an_agent_can_create_drive_and_observe_a_world() {
    let mut mcp = Mcp::connected();
    let tools = mcp.tools();
    let tool = |mcp: &mut Mcp, name: &str, arguments: Value| {
        let result = mcp.tool(name, arguments);
        assert_matches_output_schema(&tools, name, &result);
        result
    };

    let capabilities = tool(&mut mcp, "get_capabilities", json!({}));
    assert_eq!(capabilities["file_access"], "root");
    tool(&mut mcp, "run_diagnostics", json!({}));
    let map = json!({"path": "opendrive/flat.xodr"});
    tool(&mut mcp, "validate_map", json!({"map": map}));
    let info = tool(&mut mcp, "get_map_info", json!({"map": map}));
    let lane = info["lanes"][0]["id"].clone();

    let world = tool(&mut mcp, "create_world", json!({"seed": 9, "map": map}));
    let session = world["session_id"].clone();
    let spawned = tool(
        &mut mcp,
        "spawn_actor",
        json!({"session_id": session, "at": {"lane": lane}}),
    );
    let actor = spawned["actor_id"].clone();
    tool(
        &mut mcp,
        "control_vehicle",
        json!({"session_id": session, "actor_id": actor, "throttle": 1.0}),
    );
    let advanced = tool(
        &mut mcp,
        "advance_simulation",
        json!({"session_id": session, "ticks": 120}),
    );
    assert_eq!(advanced["tick"], 120);
    let listed = tool(&mut mcp, "list_actors", json!({"session_id": session}));
    assert_eq!(listed["actors"].as_array().unwrap().len(), 1);
    let inspected = tool(
        &mut mcp,
        "inspect_actor",
        json!({"session_id": session, "actor_id": actor}),
    );
    assert!(inspected["actor"]["pose"]["x"].as_f64().unwrap() > 1.0);
    let events = tool(&mut mcp, "get_events", json!({"session_id": session}));
    assert_eq!(events["events"][0]["type"], "spawned");
    let snapshot = tool(
        &mut mcp,
        "get_world_snapshot",
        json!({"session_id": session}),
    );
    assert_eq!(snapshot["snapshot"]["seed"], 9);
    tool(
        &mut mcp,
        "destroy_actor",
        json!({"session_id": session, "actor_id": actor}),
    );
    tool(&mut mcp, "destroy_world", json!({"session_id": session}));
    tool(
        &mut mcp,
        "run_scenario",
        json!({"scenario": {"path": "scenarios/two_cars.json"}}),
    );
    assert!(mcp.close());
}

#[test]
fn an_agent_can_add_traffic_to_a_world_and_read_it() {
    let mut mcp = Mcp::connected();
    let tools = mcp.tools();
    let tool = |mcp: &mut Mcp, name: &str, arguments: Value| {
        let result = mcp.tool(name, arguments);
        assert_matches_output_schema(&tools, name, &result);
        result
    };
    let world = tool(
        &mut mcp,
        "create_world",
        json!({"seed": 1, "map": {"package": "carsym-circuit"}}),
    );
    let session = world["session_id"].clone();
    tool(
        &mut mcp,
        "enable_traffic",
        json!({"session_id": session, "seed": 4, "vehicles": 15}),
    );
    tool(
        &mut mcp,
        "advance_simulation",
        json!({"session_id": session, "ticks": 300}),
    );
    let state = tool(&mut mcp, "get_traffic", json!({"session_id": session}));
    assert_eq!(state["tick"], 300);
    assert_eq!(state["vehicles"].as_array().unwrap().len(), 15);
    assert!(mcp.close());
}

#[test]
fn an_agent_can_set_the_hour_and_read_the_demand_with_its_source() {
    let mut mcp = Mcp::connected();
    let tools = mcp.tools();
    let tool = |mcp: &mut Mcp, name: &str, arguments: Value| {
        let result = mcp.tool(name, arguments);
        assert_matches_output_schema(&tools, name, &result);
        result
    };
    let world = tool(
        &mut mcp,
        "create_world",
        json!({"seed": 1, "map": {"package": "carsym-circuit"}}),
    );
    let session = world["session_id"].clone();
    let enabled = tool(
        &mut mcp,
        "enable_traffic",
        json!({"session_id": session, "seed": 4, "vehicles": 20, "start_hour": 18.0,
               "time_scale": 60.0}),
    );
    assert_eq!(enabled["profile_source"], "estimate");
    tool(
        &mut mcp,
        "advance_simulation",
        json!({"session_id": session, "ticks": 3600}),
    );
    let state = tool(&mut mcp, "get_traffic", json!({"session_id": session}));
    // A simulated minute at 60x is an hour: 19:00.
    assert!((state["hour"].as_f64().unwrap() - 19.0).abs() < 1e-6);
    assert_eq!(state["profile_source"], "estimate");
    assert_eq!(state["segment_weights_source"], "estimate");
    assert!(state["demand_factor"].as_f64().unwrap() < 1.0);
    assert!(state["target_vehicles"].as_u64().unwrap() <= 20);
    assert!(mcp.close());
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

/// The same ram as the CLI and the API tests: the contact reaches an agent.
#[test]
fn an_agent_sees_the_player_hit_traffic_in_get_traffic() {
    let mut mcp = Mcp::connected();
    let tools = mcp.tools();
    let tool = |mcp: &mut Mcp, name: &str, arguments: Value| {
        let result = mcp.tool(name, arguments);
        assert_matches_output_schema(&tools, name, &result);
        result
    };
    let world = tool(
        &mut mcp,
        "create_world",
        json!({"seed": 1, "map": {"xodr": straight_road()}}),
    );
    let session = world["session_id"].clone();
    let actor = tool(
        &mut mcp,
        "spawn_actor",
        json!({"session_id": session, "at": {"pose": {"x": -30.0, "y": -1.75, "yaw": 0.0}}}),
    )["actor_id"]
        .clone();
    tool(
        &mut mcp,
        "enable_traffic",
        json!({"session_id": session, "seed": 1, "vehicles": 1, "wreck_seconds": 10.0}),
    );
    tool(
        &mut mcp,
        "control_vehicle",
        json!({"session_id": session, "actor_id": actor, "throttle": 1.0}),
    );
    tool(
        &mut mcp,
        "advance_simulation",
        json!({"session_id": session, "ticks": 600}),
    );
    let state = tool(&mut mcp, "get_traffic", json!({"session_id": session}));
    assert_eq!(state["collisions_total"], 1);
    assert_eq!(state["collisions"][0]["actor_id"], actor);
    assert_eq!(state["collisions"][0]["traffic_id"], 1);
    assert_eq!(state["vehicles"][0]["status"], "wrecked");
    assert!(mcp.close());
}

#[test]
fn an_agent_can_add_signals_to_traffic_and_read_them() {
    let mut mcp = Mcp::connected();
    let tools = mcp.tools();
    let tool = |mcp: &mut Mcp, name: &str, arguments: Value| {
        let result = mcp.tool(name, arguments);
        assert_matches_output_schema(&tools, name, &result);
        result
    };
    let world = tool(
        &mut mcp,
        "create_world",
        json!({"seed": 1, "map": {"package": "carsym-circuit"}}),
    );
    let session = world["session_id"].clone();
    tool(
        &mut mcp,
        "enable_traffic",
        json!({"session_id": session, "seed": 4, "vehicles": 15}),
    );
    let enabled = tool(
        &mut mcp,
        "enable_signals",
        json!({"session_id": session, "mode": "synthetic", "seed": 6}),
    );
    assert_eq!(enabled["timings"]["plan_source"], "synthetic");
    tool(
        &mut mcp,
        "advance_simulation",
        json!({"session_id": session, "ticks": 300}),
    );
    let state = tool(&mut mcp, "get_signals", json!({"session_id": session}));
    assert_eq!(state["tick"], 300);
    assert!(!state["signals"].as_array().unwrap().is_empty());
    assert_eq!(
        mcp.call(
            "enable_signals",
            json!({"session_id": session, "mode": "synthetic", "amber_seconds": 0.1})
        ),
        Err("invalid_argument".into())
    );
    assert!(mcp.close());
}

#[test]
fn invalid_calls_are_answered_and_the_server_stays_up() {
    let mut mcp = Mcp::connected();
    let unknown_session = mcp.call("list_actors", json!({"session_id": "s-99"}));
    assert_eq!(unknown_session, Err("unknown_session".into()));
    for arguments in [json!({}), json!({"seed": "x"}), json!({"seed": 1, "x": 2})] {
        let result = mcp.call("create_world", arguments);
        assert_eq!(result, Err("invalid_request".into()));
    }
    let response = mcp.request("tools/call", json!({"name": "run_shell", "arguments": {}}));
    assert_eq!(response["error"]["code"], -32602, "{response}");
    mcp.send_line("this is not JSON");
    mcp.send_line(r#"{"jsonrpc":"2.0","id":"x","method":7}"#);
    assert!(mcp.call("get_capabilities", json!({})).is_ok());
}

#[test]
fn files_outside_the_configured_root_are_refused() {
    let mut mcp = Mcp::connected();
    let absolute = fixtures().join("opendrive/flat.xodr");
    for path in [
        "../../Cargo.toml",
        "opendrive/../../architecture/Cargo.toml",
        "/etc/passwd",
        absolute.to_str().unwrap(),
    ] {
        let map = mcp.call("validate_map", json!({"map": {"path": path}}));
        assert_eq!(map, Err("path_not_allowed".into()), "{path}");
        let scenario = mcp.call("run_scenario", json!({"scenario": {"path": path}}));
        assert_eq!(scenario, Err("path_not_allowed".into()), "{path}");
    }
    // A scenario cannot reach outside through its own map either.
    let sneaky = json!({"version": 1, "seed": 1, "ticks": 1,
                        "map": {"path": "../../Cargo.toml"}});
    let result = mcp.call("run_scenario", json!({"scenario": {"inline": sneaky}}));
    assert_eq!(result, Err("path_not_allowed".into()));
}

#[test]
fn without_a_root_the_server_reads_no_file() {
    let mut mcp = Mcp::start(&[]);
    mcp.initialize();
    let result = mcp.call("validate_map", json!({"map": {"path": "/etc/hostname"}}));
    assert_eq!(result, Err("file_access_disabled".into()));
}

#[test]
fn a_root_that_does_not_exist_stops_the_server() {
    let mcp = Mcp::start(&["--root", "/nonexistent/carsym"]);
    assert!(!mcp.close());
}

#[test]
fn resource_limits_and_oversized_input_are_refused() {
    let mut mcp = Mcp::connected();
    let sessions: Vec<Value> = (0..8)
        .map(|seed| mcp.tool("create_world", json!({"seed": seed}))["session_id"].clone())
        .collect();
    let ninth = mcp.call("create_world", json!({"seed": 9}));
    assert_eq!(ninth, Err("limit_exceeded".into()));
    let long = json!({"session_id": sessions[0], "ticks": 36_001});
    assert_eq!(
        mcp.call("advance_simulation", long),
        Err("limit_exceeded".into())
    );
    // The map limit (16 MiB) is above the request-line limit (8 MiB), so a map
    // sent inline is bounded by the line; a 5 MiB one is under both and is
    // refused only as not being a map. Files and packages go up to the map limit.
    let map = json!({"map": {"xodr": "x".repeat(5 << 20)}});
    assert_eq!(mcp.call("validate_map", map), Err("invalid_map".into()));

    // Beyond the line limit the transport drops the message unread.
    let id = mcp.post(
        "tools/call",
        json!({"name": "validate_map", "arguments": {"map": {"xodr": "x".repeat(9 << 20)}}}),
    );
    let response = mcp.response(id);
    assert_eq!(response["error"]["code"], -32600, "{response}");
    assert!(mcp.call("get_capabilities", json!({})).is_ok());
}

#[test]
fn a_cancelled_advance_stops_early() {
    let mut mcp = Mcp::connected();
    let session = mcp.tool("create_world", json!({"seed": 1}))["session_id"].clone();
    for i in 0..128 {
        let at = json!({"pose": {"x": 0.0, "y": f64::from(i) * 4.0, "yaw": 0.0}});
        mcp.tool("spawn_actor", json!({"session_id": session, "at": at}));
    }
    let arguments = json!({"session_id": session, "ticks": 36_000});
    let id = mcp.post(
        "tools/call",
        json!({"name": "advance_simulation", "arguments": arguments}),
    );
    // Let the stepping start before cancelling it.
    std::thread::sleep(std::time::Duration::from_millis(500));
    mcp.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                     "params": {"requestId": id}}),
    );
    let snapshot = mcp.tool("get_world_snapshot", json!({"session_id": session}));
    let tick = snapshot["snapshot"]["tick"].as_u64().unwrap();
    assert!(tick > 0 && tick < 36_000, "ran to {tick}");
}

fn call_params(tool: &str, arguments: Value) -> Value {
    json!({"name": tool, "arguments": arguments})
}

/// A control for tick `t` followed, without waiting, by the advance that
/// consumes tick `t`: run in the other order, the control is stale.
#[test]
fn pipelined_requests_run_in_arrival_order() {
    let mut mcp = Mcp::connected();
    let session = mcp.tool("create_world", json!({"seed": 1}))["session_id"].clone();
    let at = json!({"pose": {"x": 0.0, "y": 0.0, "yaw": 0.0}});
    mcp.tool("spawn_actor", json!({"session_id": session, "at": at}));
    for tick in 0..300 {
        let control = json!({"session_id": session, "actor_id": 1, "throttle": 0.5,
                             "tick": tick});
        let control = mcp.post("tools/call", call_params("control_vehicle", control));
        let advance = json!({"session_id": session, "ticks": 1});
        let advance = mcp.post("tools/call", call_params("advance_simulation", advance));
        for _ in 0..2 {
            let response = mcp.receive();
            let id = response["id"].as_u64().unwrap();
            assert!(id == control || id == advance, "{response}");
            assert_ne!(
                response["result"]["isError"], true,
                "tick {tick}: {response}"
            );
        }
    }
}

#[test]
fn requests_in_flight_are_bounded() {
    let mut mcp = Mcp::connected();
    let session = mcp.tool("create_world", json!({"seed": 1}))["session_id"].clone();
    for i in 0..128 {
        let at = json!({"pose": {"x": 0.0, "y": f64::from(i) * 4.0, "yaw": 0.0}});
        mcp.tool("spawn_actor", json!({"session_id": session, "at": at}));
    }
    let long = json!({"session_id": session, "ticks": 36_000});
    let long = mcp.post("tools/call", call_params("advance_simulation", long));
    let flood: Vec<u64> = (0..200)
        .map(|_| mcp.post("tools/call", call_params("get_capabilities", json!({}))))
        .collect();
    // Those that did not fit are answered while the long one still runs.
    let refused = mcp.receive();
    assert!(
        flood.contains(&refused["id"].as_u64().unwrap()),
        "{refused}"
    );
    let text = refused["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("limit_exceeded"), "{refused}");
    mcp.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                "params": {"requestId": long}}),
    );
    // Every other request is answered one way or the other.
    let mut answered = 1;
    let mut accepted = 0;
    while answered < flood.len() {
        let response = mcp.receive();
        if response["id"] != long {
            answered += 1;
            accepted += usize::from(response["result"]["isError"] != true);
        }
    }
    assert!((1..=64).contains(&accepted), "{accepted} were queued");
    assert!(mcp.call("get_capabilities", json!({})).is_ok());
}

#[test]
fn arguments_that_are_not_an_object_are_invalid_params() {
    let mut mcp = Mcp::connected();
    let response = mcp.request(
        "tools/call",
        json!({"name": "get_capabilities", "arguments": "x"}),
    );
    assert_eq!(response["error"]["code"], -32602, "{response}");
}

#[test]
fn an_agent_can_package_install_and_drive_a_map() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("mcp-packages");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("hill")).unwrap();
    for file in ["manifest.json", "map.xodr", "LICENSES"] {
        let from = fixtures().join("packages/hill").join(file);
        std::fs::copy(from, root.join("hill").join(file)).unwrap();
    }
    let data = root.join("data");
    let mut mcp = Mcp::start_with(
        &["--root", root.to_str().unwrap()],
        &[("CARSYM_DATA_DIR", &data)],
    );
    mcp.initialize();

    let escape = json!({"source": "hill", "output": "../escaped.carsymmap"});
    assert_eq!(
        mcp.call("create_map_package", escape),
        Err("path_not_allowed".into())
    );
    let pack = json!({"source": "hill", "output": "hill.carsymmap"});
    mcp.tool("create_map_package", pack);
    let file = json!({"path": "hill.carsymmap"});
    assert_eq!(
        mcp.tool("validate_map_package", file.clone())["valid"],
        true
    );
    assert_eq!(mcp.tool("install_map_package", file)["id"], "hill-junction");
    let maps = mcp.tool("list_maps", json!({}))["maps"].to_string();
    assert!(maps.contains("hill-junction"), "{maps}");
    let info = mcp.tool("get_map_package", json!({"id": "hill-junction"}));
    assert_eq!(info["spawn_points"][0]["name"], "salida");
    assert_eq!(
        mcp.tool("list_vehicles", json!({}))["vehicles"][1]["id"],
        "compact"
    );
    // The vehicle catalogue is data: generic names with the CARLA blueprint as
    // provenance, and a drivable row can be chosen for a world.
    let catalogue = mcp.tool("list_vehicle_catalogue", json!({}));
    let rows = catalogue["vehicles"].as_array().unwrap();
    assert_eq!(rows.len(), 39);
    let pickup = rows.iter().find(|r| r["id"] == "electric-pickup").unwrap();
    assert_eq!(pickup["provenance"], "vehicle.tesla.cybertruck");
    assert_eq!(pickup["drivable"], true);
    let created = mcp.tool(
        "create_world",
        json!({"seed": 1, "vehicle": "electric-pickup"}),
    );
    assert_eq!(created["vehicle"], "electric-pickup");

    let session = mcp.tool(
        "create_world",
        json!({"seed": 1, "map": {"package": "hill-junction"}, "vehicle": "compact"}),
    )["session_id"]
        .clone();
    let at = json!({"spawn_point": "salida"});
    mcp.tool("spawn_actor", json!({"session_id": session, "at": at}));
}
