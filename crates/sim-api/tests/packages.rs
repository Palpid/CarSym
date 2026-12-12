//! Map packages and vehicles through the application layer.

mod common;

use std::path::PathBuf;

use common::{call, fixtures, ok};
use serde_json::{Value, json};
use sim_api::{Api, FileAccess, Limits, MapStore};

/// An empty directory under the target directory of the tests.
fn scratch(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// An API rooted at a copy of the package sources, with its own map store.
fn api(name: &str) -> (Api, PathBuf) {
    let root = scratch(name);
    let source = root.join("hill");
    std::fs::create_dir(&source).unwrap();
    for file in ["manifest.json", "map.xodr", "LICENSES"] {
        std::fs::copy(
            fixtures().join("packages/hill").join(file),
            source.join(file),
        )
        .unwrap();
    }
    let api = Api::new(Limits::default(), FileAccess::root(&root).unwrap())
        .with_map_store(MapStore::new(&root.join("data")));
    (api, root)
}

fn listed(api: &mut Api) -> Vec<String> {
    ok(api, json!({"op": "list_maps"}))["maps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|map| map["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_package_is_created_validated_installed_and_driven_on() {
    let (mut api, _) = api("lifecycle");
    assert_eq!(listed(&mut api), ["carsym-circuit"]);

    let pack = json!({"op": "create_map_package", "source": "hill", "output": "hill.carsymmap"});
    let created = ok(&mut api, pack.clone());
    assert_eq!(created["id"], "hill-junction");
    // Never overwrites.
    assert_eq!(call(&mut api, pack), Err("invalid_argument".into()));

    let file = json!({"op": "validate_map_package", "path": "hill.carsymmap"});
    assert_eq!(ok(&mut api, file)["manifest"]["version"], "1.0.0");
    assert_eq!(listed(&mut api), ["carsym-circuit"]);

    let install = json!({"op": "install_map_package", "path": "hill.carsymmap"});
    let installed = ok(&mut api, install.clone());
    assert_eq!(installed["id"], "hill-junction");
    assert_eq!(installed["replaced_version"], Value::Null);
    assert_eq!(ok(&mut api, install)["replaced_version"], "1.0.0");
    assert_eq!(listed(&mut api), ["carsym-circuit", "hill-junction"]);

    let info = ok(
        &mut api,
        json!({"op": "get_map_package", "id": "hill-junction"}),
    );
    assert_eq!(info["included"], false);
    assert_eq!(info["spawn_points"][0]["name"], "salida");
    assert!(info["spawn_points"][0]["pose"]["x"].as_f64().unwrap() > 4.9);
    assert_eq!(info["map"]["junctions"], 1);

    // The same map through every operation that takes one.
    let source = json!({"package": "hill-junction"});
    assert_eq!(
        ok(&mut api, json!({"op": "validate_map", "map": source}))["valid"],
        true
    );
    let session = ok(
        &mut api,
        json!({"op": "create_world", "seed": 1, "map": source}),
    )["session_id"]
        .clone();
    let spawned = ok(
        &mut api,
        json!({"op": "spawn_actor", "session_id": session, "at": {"spawn_point": "salida"}}),
    );
    assert!(spawned["pose"]["x"].as_f64().unwrap() > 4.9);
    assert_eq!(
        call(
            &mut api,
            json!({"op": "spawn_actor", "session_id": session, "at": {"spawn_point": "nope"}})
        ),
        Err("invalid_argument".into())
    );
}

#[test]
fn package_files_follow_the_file_rules() {
    let (mut api, root) = api("rules");
    for output in ["../out.carsymmap", "/tmp/out.carsymmap", "out.bin"] {
        let pack = json!({"op": "create_map_package", "source": "hill", "output": output});
        let error = call(&mut api, pack).unwrap_err();
        assert!(
            ["path_not_allowed", "invalid_argument"].contains(&error.as_str()),
            "{output}: {error}"
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/tmp", root.join("elsewhere")).unwrap();
        let pack = json!({"op": "create_map_package", "source": "hill",
                          "output": "elsewhere/out.carsymmap"});
        assert_eq!(call(&mut api, pack), Err("path_not_allowed".into()));
    }
    let outside = json!({"op": "install_map_package", "path": "../x.carsymmap"});
    assert_eq!(call(&mut api, outside), Err("path_not_allowed".into()));

    std::fs::write(root.join("junk.carsymmap"), b"junk").unwrap();
    let junk = json!({"op": "install_map_package", "path": "junk.carsymmap"});
    assert_eq!(call(&mut api, junk), Err("invalid_package".into()));
    assert_eq!(listed(&mut api), ["carsym-circuit"]);

    let unknown = json!({"op": "create_world", "seed": 1, "map": {"package": "nope"}});
    assert_eq!(call(&mut api, unknown), Err("unknown_map".into()));

    let mut closed = common::api();
    for request in [
        json!({"op": "install_map_package", "path": "junk.carsymmap"}),
        json!({"op": "create_map_package", "source": "hill", "output": "a.carsymmap"}),
    ] {
        assert_eq!(
            call(&mut closed, request),
            Err("file_access_disabled".into())
        );
    }
}

#[test]
fn vehicles_are_listed_as_placeholders_and_chosen_per_world() {
    let mut api = common::api();
    let list = ok(&mut api, json!({"op": "list_vehicles"}));
    let vehicles = list["vehicles"].as_array().unwrap();
    let ids: Vec<&str> = vehicles.iter().map(|v| v["id"].as_str().unwrap()).collect();
    // The catalogue vehicles follow (crates/sim-api/tests/vehicles.rs).
    assert_eq!(ids[..3], ["sedan", "compact", "van"]);
    let ids = &ids[..3];
    assert!(vehicles.iter().all(|v| v["placeholder"] == true));

    let rest: Vec<f64> = ids
        .iter()
        .map(|id| {
            let created = ok(
                &mut api,
                json!({"op": "create_world", "seed": 1, "vehicle": id}),
            );
            assert_eq!(created["vehicle"], *id);
            let session = created["session_id"].clone();
            let pose = json!({"pose": {"x": 0, "y": 0, "yaw": 0}});
            let spawned = ok(
                &mut api,
                json!({"op": "spawn_actor", "session_id": session, "at": pose}),
            );
            ok(
                &mut api,
                json!({"op": "destroy_world", "session_id": session}),
            );
            spawned["pose"]["z"].as_f64().unwrap()
        })
        .collect();
    assert!(rest[1] < rest[0] && rest[0] < rest[2], "{rest:?}");
    let unknown = json!({"op": "create_world", "seed": 1, "vehicle": "tank"});
    assert_eq!(call(&mut api, unknown), Err("invalid_argument".into()));
}

#[test]
fn a_package_with_signals_reports_their_counts_and_others_do_not() {
    use sim_assets::{Package, PackageLimits};
    use sim_map::{Facing, MapObjects, MapSignal, OBJECTS_FORMAT, SignalKind};

    let (mut api, root) = api("objects");
    let source = root.join("hill");
    let read = |name: &str| std::fs::read_to_string(source.join(name)).unwrap();
    let limits = PackageLimits::default();
    let plain = Package::build(
        &read("manifest.json"),
        read("map.xodr"),
        read("LICENSES"),
        &limits,
    )
    .unwrap();
    let road = plain.graph().roads().next().unwrap().id.clone();
    let objects = MapObjects {
        format: OBJECTS_FORMAT,
        signals: vec![MapSignal {
            id: "sg0".into(),
            source_id: None,
            road,
            s: 1.0,
            t: 2.0,
            z_offset: 2.0,
            heading: 0.0,
            facing: Facing::Both,
            dynamic: true,
            kind: SignalKind::TrafficLight,
            signal_type: "1000001".into(),
            subtype: "-1".into(),
            country: "OpenDRIVE".into(),
            value: None,
        }],
        ..MapObjects::default()
    };
    let with = Package::build_with_objects(
        &read("manifest.json"),
        read("map.xodr"),
        read("LICENSES"),
        Some(&objects),
        &limits,
    )
    .unwrap();

    let summary = |api: &mut Api| {
        ok(
            api,
            json!({"op": "get_map_info", "map": {"package": "hill-junction"}}),
        )["summary"]
            .clone()
    };
    std::fs::write(root.join("plain.carsymmap"), plain.to_bytes()).unwrap();
    ok(
        &mut api,
        json!({"op": "install_map_package", "path": "plain.carsymmap"}),
    );
    assert!(
        summary(&mut api).get("objects").is_none(),
        "nothing to count"
    );

    std::fs::write(root.join("with.carsymmap"), with.to_bytes()).unwrap();
    ok(
        &mut api,
        json!({"op": "install_map_package", "path": "with.carsymmap"}),
    );
    let counts = summary(&mut api)["objects"].clone();
    assert_eq!(
        counts,
        json!({"signals": 1, "signal_references": 0, "controllers": 0, "objects": 0})
    );
}
