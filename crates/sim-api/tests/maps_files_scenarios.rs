//! Maps, confined file access and declarative scenarios.

mod common;

use std::path::PathBuf;

use common::{api, call, fixture, fixtures, ok};
use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits};

fn inline(name: &str) -> Value {
    json!({"xodr": fixture(name)})
}

#[test]
fn a_map_is_validated_and_described() {
    let mut api = api();
    let map = inline("opendrive/flat.xodr");
    let validated = ok(&mut api, json!({"op": "validate_map", "map": map}));
    assert_eq!(validated["valid"], true);
    assert_eq!(validated["summary"]["driving_lanes"], 2);
    assert_eq!(validated["summary"]["revision"], "1.6");

    let info = ok(&mut api, json!({"op": "get_map_info", "map": map}));
    assert_eq!(info["truncated"], false);
    let lanes = info["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 2);
    // Lane -1 drives towards +X from s = 0, lane 1 the other way from s = 200;
    // a vehicle is spawned half its length inside.
    assert_eq!(lanes[0]["id"]["lane"], -1);
    assert_eq!(lanes[0]["spawn_pose"]["x"], 2.2);
    assert_eq!(lanes[1]["spawn_pose"]["x"], 197.8);
}

#[test]
fn bad_maps_are_rejected_with_a_stable_code() {
    let mut api = api();
    for (map, code) in [
        (inline("opendrive/malformed.xodr"), "invalid_map"),
        (json!({"xodr": "<html/>"}), "invalid_map"),
        (
            json!({"xodr": fixture("opendrive/flat.xodr").replace("<line/>", "<poly3/>")}),
            "unsupported_map",
        ),
    ] {
        let result = call(&mut api, json!({"op": "validate_map", "map": map}));
        assert_eq!(result, Err(code.to_string()));
    }
}

#[test]
fn a_world_with_a_map_spawns_on_its_lanes() {
    let mut api = api();
    let created = ok(
        &mut api,
        json!({"op": "create_world", "seed": 3, "map": inline("opendrive/flat.xodr")}),
    );
    assert_eq!(created["map"]["driving_lanes"], 2);
    let session = created["session_id"].clone();
    let at = |lane: i32, s: Option<f64>| {
        json!({"op": "spawn_actor", "session_id": session,
               "at": {"lane": {"road": "1", "section": 0, "lane": lane, "s": s}}})
    };
    let spawned = ok(&mut api, at(-1, Some(25.0)));
    assert_eq!(spawned["pose"]["x"], 25.0);
    assert_eq!(spawned["pose"]["y"], -1.75);
    assert!(spawned["pose"]["z"].as_f64().unwrap() > 0.5);
    assert_eq!(call(&mut api, at(-7, None)), Err("unknown_lane".into()));
    assert_eq!(
        call(&mut api, at(-1, Some(500.0))),
        Err("invalid_argument".into())
    );

    // straight.xodr climbs along +Y at 1 % from 2 m, and starts with no road
    // behind it: the default spawn stands wholly on it.
    let hilly = ok(
        &mut api,
        json!({"op": "create_world", "seed": 3, "map": inline("opendrive/straight.xodr")}),
    );
    let request = json!({"op": "spawn_actor", "session_id": hilly["session_id"],
                         "at": {"lane": {"road": "1", "section": 0, "lane": -1}}});
    let spawned = ok(&mut api, request);
    let rest = sim_api::vehicle_spec().rest_height();
    let z = spawned["pose"]["z"].as_f64().unwrap();
    assert!((z - (2.022 + rest)).abs() < 0.001, "{z}");
    // A pose without a height stands on the road below.
    let request = json!({"op": "spawn_actor", "session_id": hilly["session_id"],
                         "at": {"pose": {"x": 11.25, "y": 70.0, "yaw": std::f64::consts::FRAC_PI_2}}});
    let z = ok(&mut api, request)["pose"]["z"].as_f64().unwrap();
    assert!((z - (2.5 + rest)).abs() < 0.001, "{z}");

    let plain = common::world(&mut api);
    let request = json!({"op": "spawn_actor", "session_id": plain,
                         "at": {"lane": {"road": "1", "section": 0, "lane": -1}}});
    assert_eq!(call(&mut api, request), Err("unknown_lane".into()));
}

/// A root directory with symlinks pointing out of it, removed on drop.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("sim-api-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        std::fs::create_dir_all(root.join("maps")).unwrap();
        std::fs::write(root.join("maps/flat.xodr"), fixture("opendrive/flat.xodr")).unwrap();
        std::fs::write(base.join("secret.xodr"), "top secret").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(base.join("secret.xodr"), root.join("leak.xodr")).unwrap();
            symlink(&base, root.join("up")).unwrap();
            symlink(root.join("maps/flat.xodr"), root.join("alias.xodr")).unwrap();
        }
        Self(base)
    }

    fn api(&self) -> Api {
        let files = FileAccess::root(&self.0.join("root")).unwrap();
        Api::new(Limits::default(), files)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn validate_path(api: &mut Api, path: &str) -> Result<Value, String> {
    call(api, json!({"op": "validate_map", "map": {"path": path}}))
}

#[test]
fn files_are_read_only_from_inside_the_root() {
    let sandbox = Sandbox::new("root");
    let mut api = sandbox.api();
    for inside in ["maps/flat.xodr", "maps/../maps/flat.xodr", "alias.xodr"] {
        assert!(validate_path(&mut api, inside).is_ok(), "{inside}");
    }
    let absolute = sandbox.0.join("secret.xodr");
    for escape in [
        "../secret.xodr",
        "maps/../../secret.xodr",
        "../root/maps/flat.xodr",
        absolute.to_str().unwrap(),
        "/etc/passwd",
        "leak.xodr",
        "up/secret.xodr",
        "",
    ] {
        assert_eq!(
            validate_path(&mut api, escape),
            Err("path_not_allowed".into()),
            "{escape}"
        );
    }
    assert_eq!(
        validate_path(&mut api, "maps/none.xodr"),
        Err("file_not_found".into())
    );
    assert_eq!(
        validate_path(&mut api, "maps"),
        Err("path_not_allowed".into())
    );
}

#[test]
fn file_errors_do_not_reveal_the_root() {
    let sandbox = Sandbox::new("reveal");
    let mut api = sandbox.api();
    for path in ["maps/none.xodr", "leak.xodr", "maps"] {
        let request = json!({"op": "validate_map", "map": {"path": path}});
        let reply = serde_json::to_string(&api.handle_line(&request.to_string())).unwrap();
        assert!(!reply.contains(sandbox.0.to_str().unwrap()), "{reply}");
    }
}

#[test]
fn without_a_root_no_file_is_read() {
    let result = validate_path(&mut api(), "flat.xodr");
    assert_eq!(result, Err("file_access_disabled".into()));
}

fn fixtures_api() -> Api {
    Api::new(Limits::default(), FileAccess::root(&fixtures()).unwrap())
}

fn scenario() -> Value {
    serde_json::from_str(&fixture("scenarios/two_cars.json")).unwrap()
}

#[test]
fn a_scenario_runs_and_repeats_exactly() {
    let mut api = fixtures_api();
    let run = json!({"op": "run_scenario", "scenario": {"path": "scenarios/two_cars.json"}});
    let first = ok(&mut api, run.clone());
    assert_eq!(first["completed_ticks"], 480);
    assert_eq!(first["snapshot"]["tick"], 480);
    assert_eq!(first["actors"]["ego"], 1);
    assert_eq!(first["actors"]["other"], 2);
    let events = first["events"].as_array().unwrap();
    assert!(
        events.iter().any(|e| e["type"] == "collision"),
        "ego should hit the obstacle: {events:?}"
    );
    assert_eq!(ok(&mut api, run), first);
}

/// The scenario runner is not a second way to drive the world.
#[test]
fn a_scenario_equals_the_same_requests_sent_one_by_one() {
    let mut api = fixtures_api();
    let run = json!({"op": "run_scenario", "scenario": {"path": "scenarios/two_cars.json"}});
    let expected = ok(&mut api, run)["snapshot"].clone();

    let declared = scenario();
    let created = ok(
        &mut api,
        json!({"op": "create_world", "seed": declared["seed"],
               "map": {"path": "opendrive/flat.xodr"}, "obstacles": declared["obstacles"]}),
    );
    let session = created["session_id"].clone();
    let mut ids = std::collections::BTreeMap::new();
    for spawn in declared["spawns"].as_array().unwrap() {
        let spawned = ok(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session, "at": spawn["at"]}),
        );
        ids.insert(
            spawn["name"].as_str().unwrap().to_string(),
            spawned["actor_id"].clone(),
        );
    }
    for input in declared["inputs"].as_array().unwrap() {
        let mut request = input.clone();
        let fields = request.as_object_mut().unwrap();
        let actor = fields.remove("actor").unwrap();
        fields.insert("actor_id".into(), ids[actor.as_str().unwrap()].clone());
        fields.insert("op".into(), json!("control_vehicle"));
        fields.insert("session_id".into(), session.clone());
        ok(&mut api, request);
    }
    ok(
        &mut api,
        json!({"op": "advance_simulation", "session_id": session, "ticks": declared["ticks"]}),
    );
    let snapshot = ok(
        &mut api,
        json!({"op": "get_world_snapshot", "session_id": session}),
    );
    assert_eq!(snapshot["snapshot"], expected);
}

#[test]
fn invalid_scenarios_are_rejected() {
    let mut api = api();
    let base = json!({
        "version": 1, "seed": 1, "ticks": 10,
        "spawns": [{"name": "a", "at": {"pose": {"x": 0.0, "y": 0.0, "yaw": 0.0}}}],
    });
    let run = |api: &mut Api, scenario: &Value| {
        call(
            api,
            json!({"op": "run_scenario", "scenario": {"inline": scenario}}),
        )
    };
    assert!(run(&mut api, &base).is_ok());
    let spawn = base["spawns"][0].clone();
    for (field, value, code) in [
        ("version", json!(2), "unsupported_version"),
        ("ticks", json!(0), "invalid_scenario"),
        ("ticks", json!(1_000_000), "limit_exceeded"),
        ("spawns", json!([spawn, spawn]), "invalid_scenario"),
        (
            "inputs",
            json!([{"tick": 0, "actor": "b"}]),
            "invalid_scenario",
        ),
        (
            "inputs",
            json!([{"tick": 10, "actor": "a"}]),
            "invalid_scenario",
        ),
        (
            "inputs",
            json!([{"tick": 0, "actor": "a", "brake": 7.0}]),
            "invalid_argument",
        ),
        ("sead", json!(1), "invalid_request"),
    ] {
        let mut scenario = base.clone();
        scenario[field] = value;
        assert_eq!(
            run(&mut api, &scenario),
            Err(code.to_string()),
            "{scenario}"
        );
    }
}

#[test]
fn a_scenario_does_not_take_a_session_slot() {
    let mut api = Api::new(
        Limits {
            max_sessions: 1,
            ..Limits::default()
        },
        FileAccess::root(&fixtures()).unwrap(),
    );
    common::world(&mut api);
    ok(
        &mut api,
        json!({"op": "run_scenario", "scenario": {"path": "scenarios/two_cars.json"}}),
    );
}

#[test]
fn a_broken_scenario_file_names_the_problem() {
    let mut api = fixtures_api();
    let run = json!({"op": "run_scenario", "scenario": {"path": "opendrive/flat.xodr"}});
    assert_eq!(call(&mut api, run), Err("invalid_scenario".into()));
}

#[test]
fn the_road_surface_of_a_world_is_read_in_pages() {
    let limits = sim_api::Limits {
        max_surface_vertices_per_response: 1_000,
        ..sim_api::Limits::default()
    };
    let mut api = sim_api::Api::new(limits, sim_api::FileAccess::Disabled);
    let map = inline("opendrive/hill.xodr");
    let validated = ok(&mut api, json!({"op": "validate_map", "map": map}));
    let created = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "map": map}),
    );
    let session = created["session_id"].clone();

    let expected = sim_map::LaneGraph::from_xodr(&fixture("opendrive/hill.xodr"))
        .unwrap()
        .surface(sim_map::SurfaceLimits::default())
        .unwrap()
        .mesh;
    let mut patches = Vec::new();
    let mut from = Some(0);
    let mut pages = 0;
    while let Some(next) = from {
        let page = ok(
            &mut api,
            json!({"op": "get_road_surface", "session_id": session, "from_patch": next}),
        );
        assert_eq!(page["surface_version"], 1);
        assert_eq!(page["patches_total"], expected.patches.len());
        assert_eq!(page["vertices_total"], expected.vertex_count());
        assert_eq!(page["triangles_total"], expected.triangle_count());
        assert_eq!(page["ground_z"], -0.1);
        let listed = page["patches"].as_array().unwrap();
        let vertices: usize = listed
            .iter()
            .map(|p| p["vertices"].as_array().unwrap().len())
            .sum();
        assert!(listed.len() == 1 || vertices <= 1_000, "{vertices}");
        patches.extend(listed.clone());
        from = page["next_patch"].as_u64();
        pages += 1;
    }
    assert!(pages > 1);
    // The geometry that physics collides with, bit for bit.
    assert_eq!(
        serde_json::Value::Array(patches).to_string(),
        serde_json::to_value(&expected.patches).unwrap().to_string()
    );
    assert_eq!(validated["surface"]["triangles"], expected.triangle_count());
    assert_eq!(validated["surface"]["unfilled_junctions"], json!([]));

    let past = json!({"op": "get_road_surface", "session_id": session, "from_patch": 9999});
    assert_eq!(call(&mut api, past), Err("invalid_argument".into()));
    let plain = common::world(&mut api);
    let page = ok(
        &mut api,
        json!({"op": "get_road_surface", "session_id": plain}),
    );
    assert_eq!(page["patches"], json!([]));
    assert_eq!(page["ground_z"], 0.0);
}

#[test]
fn a_map_without_a_buildable_surface_is_refused() {
    let mut api = api();
    let cliff = fixture("opendrive/flat.xodr").replace(
        "</planView>",
        r#"</planView><elevationProfile><elevation s="0" a="0" b="3" c="0" d="0"/></elevationProfile>"#,
    );
    for op in ["validate_map", "create_world"] {
        let mut request = json!({"op": op, "map": {"xodr": cliff}});
        if op == "create_world" {
            request["seed"] = json!(1);
        }
        assert_eq!(call(&mut api, request), Err("invalid_map".into()), "{op}");
    }
    let limits = sim_api::Limits {
        max_surface_triangles: 100,
        ..sim_api::Limits::default()
    };
    let mut api = sim_api::Api::new(limits, sim_api::FileAccess::Disabled);
    let request = json!({"op": "create_world", "seed": 1, "map": inline("opendrive/flat.xodr")});
    assert_eq!(call(&mut api, request), Err("limit_exceeded".into()));
}
