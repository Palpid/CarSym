//! `docs/CAPABILITY_MATRIX.md` is generated from what the binaries answer.
//! Regenerate it with `UPDATE_CAPABILITY_MATRIX=1 cargo test -p
//! integration-tests --test capability_matrix`.

use std::fmt::Write;

use integration_tests::{Mcp, simctl, workspace};
use serde_json::json;
use sim_api::OPERATIONS;

const MATRIX: &str = "docs/CAPABILITY_MATRIX.md";

const API_SESSION: &str = "crates/sim-api/tests/session.rs";
const API_FILES: &str = "crates/sim-api/tests/maps_files_scenarios.rs";
const API_EVENTS: &str = "crates/sim-api/tests/events.rs";
const CLI: &str = "apps/cli/tests/cli.rs";
const MCP: &str = "tests/integration/tests/mcp.rs";
const G03: &str = "tests/integration/tests/equivalence.rs";
const API_CIRCUIT: &str = "crates/sim-api/tests/circuit.rs";
const G08: &str = "tests/integration/tests/replay.rs";
const API_REPLAY: &str = "crates/sim-api/tests/replay.rs";
const API_PACKAGES: &str = "crates/sim-api/tests/packages.rs";
const API_VEHICLES: &str = "crates/sim-api/tests/vehicles.rs";
const API_TRAFFIC: &str = "crates/sim-api/tests/traffic.rs";
const API_COLLISIONS: &str = "crates/sim-api/tests/traffic_collisions.rs";
const API_DEMAND: &str = "crates/sim-api/tests/traffic_demand.rs";
const API_CAP: &str = "crates/sim-api/tests/traffic_cap.rs";
const BRIDGE: &str = "crates/godot-bridge/src/driver.rs";

/// One-shot `simctl` commands; every operation is also a `session` request.
const COMMANDS: &[(&str, &[&str])] = &[
    ("get_capabilities", &["capabilities"]),
    ("run_diagnostics", &["doctor"]),
    ("validate_map", &["map", "validate"]),
    ("get_map_info", &["map", "info"]),
    ("list_maps", &["map", "list"]),
    ("get_map_package", &["map", "info"]),
    ("validate_map_package", &["map", "validate"]),
    ("create_map_package", &["map", "pack"]),
    ("install_map_package", &["map", "install"]),
    ("list_vehicles", &["vehicle", "list"]),
    ("list_vehicle_catalogue", &["vehicle", "catalogue"]),
    ("replay_recording", &["replay", "run"]),
    ("run_scenario", &["scenario", "run"]),
];

type Tests = &'static [(&'static str, &'static str)];

const DRIVE: (&str, &str) = (API_SESSION, "a_vehicle_can_be_spawned_driven_and_observed");
const AGENT: (&str, &str) = (MCP, "an_agent_can_create_drive_and_observe_a_world");
const PACKAGES: (&str, &str) = (
    API_PACKAGES,
    "a_package_is_created_validated_installed_and_driven_on",
);
const AGENT_PACKAGES: (&str, &str) = (MCP, "an_agent_can_package_install_and_drive_a_map");
const CLI_PACKAGES: (&str, &str) = (CLI, "map_packages_are_managed_from_the_command_line");
const SAME: (&str, &str) = (G03, "the_same_requests_give_identical_snapshots_everywhere");
/// Needs Godot, so it runs from `ci/godot-smoke.sh`.
const GODOT: (&str, &str) = (G03, "the_godot_render_loop_matches_the_api");

fn tests_of(operation: &str) -> Tests {
    match operation {
        "get_capabilities" => &[(
            API_SESSION,
            "capabilities_list_exactly_the_implemented_operations",
        )],
        "run_diagnostics" => &[
            (API_SESSION, "diagnostics_pass_here"),
            (CLI, "one_shot_commands_answer_in_json"),
        ],
        "validate_map" => &[
            (API_FILES, "bad_maps_are_rejected_with_a_stable_code"),
            (MCP, "files_outside_the_configured_root_are_refused"),
        ],
        "get_map_info" => &[(API_FILES, "a_map_is_validated_and_described"), AGENT],
        "list_maps"
        | "get_map_package"
        | "validate_map_package"
        | "create_map_package"
        | "install_map_package" => &[PACKAGES, CLI_PACKAGES, AGENT_PACKAGES],
        "list_vehicles" => &[
            (
                API_PACKAGES,
                "vehicles_are_listed_as_placeholders_and_chosen_per_world",
            ),
            CLI_PACKAGES,
            AGENT_PACKAGES,
            (
                API_VEHICLES,
                "list_vehicles_adds_the_drivable_rows_after_the_hand_picked_ones",
            ),
        ],
        "list_vehicle_catalogue" => &[
            (
                API_VEHICLES,
                "the_catalogue_is_listed_with_its_sources_and_estimates",
            ),
            CLI_PACKAGES,
            AGENT_PACKAGES,
            (G03, "a_drive_on_a_map_is_identical_everywhere"),
        ],
        "create_world" => &[DRIVE, SAME, GODOT],
        "destroy_world" => &[
            (
                API_SESSION,
                "sessions_are_isolated_and_their_ids_are_never_reused",
            ),
            AGENT,
        ],
        "spawn_actor" => &[
            (API_FILES, "a_world_with_a_map_spawns_on_its_lanes"),
            SAME,
            GODOT,
        ],
        "destroy_actor" | "list_actors" | "inspect_actor" => &[DRIVE, AGENT],
        "control_vehicle" | "advance_simulation" | "get_world_snapshot" => &[DRIVE, SAME, GODOT],
        "get_events" => &[
            (API_EVENTS, "events_beyond_one_reply_are_paged"),
            (
                API_EVENTS,
                "the_history_is_bounded_and_reports_what_it_dropped",
            ),
            AGENT,
        ],
        "get_road_surface" => &[
            (API_FILES, "the_road_surface_of_a_world_is_read_in_pages"),
            (G03, "a_drive_on_a_map_is_identical_everywhere"),
        ],
        "get_obstacles" => &[
            (
                API_CIRCUIT,
                "a_car_leaving_the_high_corner_at_speed_is_stopped_by_the_barrier",
            ),
            (G03, "a_drive_on_a_map_is_identical_everywhere"),
        ],
        "save_recording" | "open_replay" => &[
            (
                API_REPLAY,
                "a_replay_can_be_stepped_and_watched_but_not_driven",
            ),
            (
                G08,
                "a_drive_recorded_in_godot_replays_identically_in_cli_and_mcp",
            ),
            (
                G08,
                "recordings_from_cli_and_mcp_replay_identically_in_godot",
            ),
        ],
        "replay_recording" => &[
            (
                API_REPLAY,
                "a_recorded_drive_replays_to_the_same_state_and_events",
            ),
            (API_REPLAY, "hostile_recordings_are_refused"),
            (
                G08,
                "a_recording_replays_identically_through_the_api_cli_and_mcp",
            ),
        ],
        "run_scenario" => &[
            (API_FILES, "a_scenario_runs_and_repeats_exactly"),
            (G03, "the_same_scenario_gives_identical_outcomes_everywhere"),
        ],
        "enable_traffic" | "get_traffic" => &[
            (
                API_TRAFFIC,
                "traffic_is_enabled_stepped_with_the_world_and_read",
            ),
            (
                API_TRAFFIC,
                "the_same_seed_gives_the_same_traffic_through_the_api",
            ),
            (
                API_COLLISIONS,
                "a_player_that_rams_a_traffic_car_gets_the_contact_reported_and_the_car_becomes_a_wreck",
            ),
            (API_COLLISIONS, "runs_with_collisions_are_deterministic"),
            (API_CAP, "the_cap_is_accepted_and_one_more_is_refused"),
            (API_CAP, "a_limit_chosen_by_the_caller_is_the_one_enforced"),
            (
                API_DEMAND,
                "the_default_is_the_labelled_estimate_from_eight_in_the_morning",
            ),
            (
                API_DEMAND,
                "a_supplied_profile_keeps_its_source_and_attribution",
            ),
            (CLI, "the_time_of_day_demand_is_driven_from_a_session"),
            (
                MCP,
                "an_agent_can_set_the_hour_and_read_the_demand_with_its_source",
            ),
            (CLI, "traffic_is_driven_from_a_session"),
            (CLI, "a_player_hitting_traffic_is_reported_in_get_traffic"),
            (MCP, "an_agent_can_add_traffic_to_a_world_and_read_it"),
            (MCP, "an_agent_sees_the_player_hit_traffic_in_get_traffic"),
            (
                BRIDGE,
                "traffic_arrives_as_the_core_reports_it_in_the_godot_frame",
            ),
        ],
        "enable_signals" | "get_signals" => &[
            (
                API_TRAFFIC,
                "signals_are_enabled_read_labelled_synthetic_and_repeatable",
            ),
            (API_TRAFFIC, "signal_requests_are_validated_and_bounded"),
            (CLI, "signals_are_driven_from_a_session"),
            (MCP, "an_agent_can_add_signals_to_traffic_and_read_them"),
            (
                BRIDGE,
                "signals_are_placed_at_the_stop_lines_and_show_the_core_colour",
            ),
        ],
        other => panic!("{other} has no tests listed in the capability matrix"),
    }
}

/// What the Godot game uses, as (operation, `sim_api::Request` variant).
const GUI: &[(&str, &str)] = &[
    ("create_world", "CreateWorld"),
    ("destroy_world", "DestroyWorld"),
    ("spawn_actor", "SpawnActor"),
    ("control_vehicle", "ControlVehicle"),
    ("advance_simulation", "AdvanceSimulation"),
    ("get_world_snapshot", "GetWorldSnapshot"),
    ("get_road_surface", "GetRoadSurface"),
    ("get_obstacles", "GetObstacles"),
    ("enable_traffic", "EnableTraffic"),
    ("get_traffic", "GetTraffic"),
    ("enable_signals", "EnableSignals"),
    ("save_recording", "SaveRecording"),
    ("open_replay", "OpenReplay"),
    ("list_maps", "ListMaps"),
    ("list_vehicles", "ListVehicles"),
    ("install_map_package", "InstallMapPackage"),
];

/// Checks [`GUI`] against the code of the bridge. Skipped when it was deleted
/// (gauntlet G01), so that the rest of the matrix is still verified.
fn check_gui_column() {
    let Ok(driver) = std::fs::read_to_string(workspace().join("crates/godot-bridge/src/driver.rs"))
    else {
        return;
    };
    let code = driver.split("#[cfg(test)]").next().unwrap();
    for operation in OPERATIONS {
        // `spawn_actor` is built from JSON, the others as typed requests.
        let variant = GUI.iter().find(|(name, _)| *name == operation.name);
        let sent = code.contains(&format!("\"{}\"", operation.name))
            || variant.is_some_and(|(_, v)| code.contains(&format!("Request::{v}(")));
        assert_eq!(sent, variant.is_some(), "GUI column of {}", operation.name);
    }
}

/// Core abilities that no interface offers yet: (name, core item, reason).
const GAPS: &[(&str, &str, &str)] = &[
    (
        "especificación de vehículo propia",
        "sim_physics::VehicleSpec",
        "solo se puede elegir uno de los vehículos de `list_vehicles` (provisionales o del catálogo); no se aceptan especificaciones nuevas",
    ),
    (
        "muestreo de la línea central de un carril",
        "sim_map::LaneGraph::centerline",
        "`get_map_info` solo da el punto de entrada de cada carril",
    ),
    (
        "generador aleatorio del mundo",
        "sim_core::World::rng_mut",
        "ninguna operación consume aleatoriedad todavía",
    ),
];

fn render() -> String {
    let mut mcp = Mcp::connected();
    let tools: Vec<String> = mcp
        .tools()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    let probes: Vec<_> = OPERATIONS.iter().map(|o| json!({"op": o.name})).collect();
    let replies = simctl(&["session"], &probes);
    assert_eq!(replies.len(), OPERATIONS.len());

    let mut text = String::from(
        "# Matriz de capacidades\n\n\
         Archivo generado por `tests/integration/tests/capability_matrix.rs`. No se edita a mano:\n\n\
         ```sh\n\
         UPDATE_CAPABILITY_MATRIX=1 cargo test -p integration-tests --test capability_matrix\n\
         ```\n\n\
         Las columnas CLI y MCP se rellenan preguntando a los binarios reales. \
         En CLI, `session` significa una petición JSON de `simctl session` con ese `op`. \
         En GUI, `juego` significa que el proyecto Godot usa la operación a través de `godot-bridge`; \
         es un subconjunto para conducir, no una interfaz completa.\n\n\
         | CAPABILITY | CORE | CLI | MCP | GUI | TESTS |\n\
         |---|---|---|---|---|---|\n",
    );
    for (operation, reply) in OPERATIONS.iter().zip(&replies) {
        let name = operation.name;
        assert_ne!(reply["error"]["code"], "unknown_operation", "{name}");
        let mut cli = String::from("`session`");
        if let Some((_, command)) = COMMANDS.iter().find(|(op, _)| *op == name) {
            let mut args = command.to_vec();
            args.push("--help");
            let status = std::process::Command::new(integration_tests::binary("simctl"))
                .args(&args)
                .output()
                .unwrap()
                .status;
            assert!(status.success(), "{command:?}");
            cli = format!("`{}`, {cli}", command.join(" "));
        }
        let mcp = if tools.iter().any(|t| t == name) {
            format!("`{name}`")
        } else {
            "NO".to_string()
        };
        let gui = if GUI.iter().any(|(op, _)| *op == name) {
            "juego"
        } else {
            "NO"
        };
        let tests: Vec<String> = tests_of(name)
            .iter()
            .map(|(file, test)| {
                let read = std::fs::read_to_string(workspace().join(file));
                // The bridge is deleted by gauntlet G01; its tests are then not there.
                if read.is_err() && *file == BRIDGE {
                    return format!("`{test}`");
                }
                let source = read.unwrap();
                assert!(
                    source.contains(&format!("fn {test}(")),
                    "{file} has no test {test}"
                );
                format!("`{test}`")
            })
            .collect();
        writeln!(
            text,
            "| `{name}` | `{}` | {cli} | {mcp} | {gui} | {} |",
            operation.core,
            tests.join(", ")
        )
        .unwrap();
    }
    text.push_str(
        "\n## Gaps\n\nCapacidades del núcleo sin acceso desde CLI ni MCP.\n\n\
         | CAPABILITY | CORE | CLI | MCP | GUI | MOTIVO |\n|---|---|---|---|---|---|\n",
    );
    for (name, core, reason) in GAPS {
        writeln!(text, "| {name} | `{core}` | NO | NO | NO | {reason} |").unwrap();
    }
    text
}

#[test]
fn the_capability_matrix_is_up_to_date() {
    check_gui_column();
    let path = workspace().join(MATRIX);
    let expected = render();
    if std::env::var_os("UPDATE_CAPABILITY_MATRIX").is_some() {
        std::fs::write(&path, &expected).unwrap();
    }
    let actual = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(actual, expected, "{MATRIX} is out of date, see this test");
}
