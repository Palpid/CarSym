# Matriz de capacidades

Archivo generado por `tests/integration/tests/capability_matrix.rs`. No se edita a mano:

```sh
UPDATE_CAPABILITY_MATRIX=1 cargo test -p integration-tests --test capability_matrix
```

Las columnas CLI y MCP se rellenan preguntando a los binarios reales. En CLI, `session` significa una petición JSON de `simctl session` con ese `op`. En GUI, `juego` significa que el proyecto Godot usa la operación a través de `godot-bridge`; es un subconjunto para conducir, no una interfaz completa.

| CAPABILITY | CORE | CLI | MCP | GUI | TESTS |
|---|---|---|---|---|---|
| `get_capabilities` | `sim_api::OPERATIONS` | `capabilities`, `session` | `get_capabilities` | NO | `capabilities_list_exactly_the_implemented_operations` |
| `run_diagnostics` | `sim_map + sim_physics` | `doctor`, `session` | `run_diagnostics` | NO | `diagnostics_pass_here`, `one_shot_commands_answer_in_json` |
| `validate_map` | `sim_map::LaneGraph::from_xodr` | `map validate`, `session` | `validate_map` | NO | `bad_maps_are_rejected_with_a_stable_code`, `files_outside_the_configured_root_are_refused` |
| `get_map_info` | `sim_map::LaneGraph` | `map info`, `session` | `get_map_info` | NO | `a_map_is_validated_and_described`, `an_agent_can_create_drive_and_observe_a_world` |
| `list_maps` | `sim_assets::MapStore::list` | `map list`, `session` | `list_maps` | juego | `a_package_is_created_validated_installed_and_driven_on`, `map_packages_are_managed_from_the_command_line`, `an_agent_can_package_install_and_drive_a_map` |
| `get_map_package` | `sim_assets::MapStore::load` | `map info`, `session` | `get_map_package` | NO | `a_package_is_created_validated_installed_and_driven_on`, `map_packages_are_managed_from_the_command_line`, `an_agent_can_package_install_and_drive_a_map` |
| `validate_map_package` | `sim_assets::Package::read` | `map validate`, `session` | `validate_map_package` | NO | `a_package_is_created_validated_installed_and_driven_on`, `map_packages_are_managed_from_the_command_line`, `an_agent_can_package_install_and_drive_a_map` |
| `create_map_package` | `sim_assets::Package::build` | `map pack`, `session` | `create_map_package` | NO | `a_package_is_created_validated_installed_and_driven_on`, `map_packages_are_managed_from_the_command_line`, `an_agent_can_package_install_and_drive_a_map` |
| `install_map_package` | `sim_assets::MapStore::install` | `map install`, `session` | `install_map_package` | juego | `a_package_is_created_validated_installed_and_driven_on`, `map_packages_are_managed_from_the_command_line`, `an_agent_can_package_install_and_drive_a_map` |
| `list_vehicles` | `sim_physics::VehicleSpec::catalog + from_body` | `vehicle list`, `session` | `list_vehicles` | juego | `vehicles_are_listed_as_placeholders_and_chosen_per_world`, `map_packages_are_managed_from_the_command_line`, `an_agent_can_package_install_and_drive_a_map`, `list_vehicles_adds_the_drivable_rows_after_the_hand_picked_ones` |
| `list_vehicle_catalogue` | `sim_assets::VehicleCatalogue` | `vehicle catalogue`, `session` | `list_vehicle_catalogue` | NO | `the_catalogue_is_listed_with_its_sources_and_estimates`, `map_packages_are_managed_from_the_command_line`, `an_agent_can_package_install_and_drive_a_map`, `a_drive_on_a_map_is_identical_everywhere` |
| `create_world` | `sim_physics::Simulation::new` | `session` | `create_world` | juego | `a_vehicle_can_be_spawned_driven_and_observed`, `the_same_requests_give_identical_snapshots_everywhere`, `the_godot_render_loop_matches_the_api` |
| `destroy_world` | `sim_api::Api` | `session` | `destroy_world` | juego | `sessions_are_isolated_and_their_ids_are_never_reused`, `an_agent_can_create_drive_and_observe_a_world` |
| `spawn_actor` | `sim_core::Command::Spawn` | `session` | `spawn_actor` | juego | `a_world_with_a_map_spawns_on_its_lanes`, `the_same_requests_give_identical_snapshots_everywhere`, `the_godot_render_loop_matches_the_api` |
| `destroy_actor` | `sim_core::Command::Destroy` | `session` | `destroy_actor` | NO | `a_vehicle_can_be_spawned_driven_and_observed`, `an_agent_can_create_drive_and_observe_a_world` |
| `list_actors` | `sim_core::World::snapshot` | `session` | `list_actors` | NO | `a_vehicle_can_be_spawned_driven_and_observed`, `an_agent_can_create_drive_and_observe_a_world` |
| `inspect_actor` | `sim_core::World::snapshot` | `session` | `inspect_actor` | NO | `a_vehicle_can_be_spawned_driven_and_observed`, `an_agent_can_create_drive_and_observe_a_world` |
| `control_vehicle` | `sim_core::Command::Input` | `session` | `control_vehicle` | juego | `a_vehicle_can_be_spawned_driven_and_observed`, `the_same_requests_give_identical_snapshots_everywhere`, `the_godot_render_loop_matches_the_api` |
| `advance_simulation` | `sim_physics::Simulation::step` | `session` | `advance_simulation` | juego | `a_vehicle_can_be_spawned_driven_and_observed`, `the_same_requests_give_identical_snapshots_everywhere`, `the_godot_render_loop_matches_the_api` |
| `get_events` | `sim_core::Event` | `session` | `get_events` | NO | `events_beyond_one_reply_are_paged`, `the_history_is_bounded_and_reports_what_it_dropped`, `an_agent_can_create_drive_and_observe_a_world` |
| `get_world_snapshot` | `sim_core::World::snapshot` | `session` | `get_world_snapshot` | juego | `a_vehicle_can_be_spawned_driven_and_observed`, `the_same_requests_give_identical_snapshots_everywhere`, `the_godot_render_loop_matches_the_api` |
| `get_road_surface` | `sim_map::LaneGraph::surface` | `session` | `get_road_surface` | juego | `the_road_surface_of_a_world_is_read_in_pages`, `a_drive_on_a_map_is_identical_everywhere` |
| `get_obstacles` | `sim_assets::Package::barriers` | `session` | `get_obstacles` | juego | `a_car_leaving_the_high_corner_at_speed_is_stopped_by_the_barrier`, `a_drive_on_a_map_is_identical_everywhere` |
| `save_recording` | `sim_replay::Recorder` | `session` | `save_recording` | juego | `a_replay_can_be_stepped_and_watched_but_not_driven`, `a_drive_recorded_in_godot_replays_identically_in_cli_and_mcp`, `recordings_from_cli_and_mcp_replay_identically_in_godot` |
| `replay_recording` | `sim_replay::Player` | `replay run`, `session` | `replay_recording` | NO | `a_recorded_drive_replays_to_the_same_state_and_events`, `hostile_recordings_are_refused`, `a_recording_replays_identically_through_the_api_cli_and_mcp` |
| `open_replay` | `sim_replay::Player` | `session` | `open_replay` | juego | `a_replay_can_be_stepped_and_watched_but_not_driven`, `a_drive_recorded_in_godot_replays_identically_in_cli_and_mcp`, `recordings_from_cli_and_mcp_replay_identically_in_godot` |
| `run_scenario` | `sim_physics::Simulation` | `scenario run`, `session` | `run_scenario` | NO | `a_scenario_runs_and_repeats_exactly`, `the_same_scenario_gives_identical_outcomes_everywhere` |
| `enable_traffic` | `sim_traffic::Traffic::with_demand` | `session` | `enable_traffic` | juego | `traffic_is_enabled_stepped_with_the_world_and_read`, `the_same_seed_gives_the_same_traffic_through_the_api`, `a_player_that_rams_a_traffic_car_gets_the_contact_reported_and_the_car_becomes_a_wreck`, `runs_with_collisions_are_deterministic`, `the_cap_is_accepted_and_one_more_is_refused`, `a_limit_chosen_by_the_caller_is_the_one_enforced`, `the_default_is_the_labelled_estimate_from_eight_in_the_morning`, `a_supplied_profile_keeps_its_source_and_attribution`, `the_time_of_day_demand_is_driven_from_a_session`, `an_agent_can_set_the_hour_and_read_the_demand_with_its_source`, `traffic_is_driven_from_a_session`, `a_player_hitting_traffic_is_reported_in_get_traffic`, `an_agent_can_add_traffic_to_a_world_and_read_it`, `an_agent_sees_the_player_hit_traffic_in_get_traffic`, `traffic_arrives_as_the_core_reports_it_in_the_godot_frame` |
| `get_traffic` | `sim_traffic::Traffic::vehicles` | `session` | `get_traffic` | juego | `traffic_is_enabled_stepped_with_the_world_and_read`, `the_same_seed_gives_the_same_traffic_through_the_api`, `a_player_that_rams_a_traffic_car_gets_the_contact_reported_and_the_car_becomes_a_wreck`, `runs_with_collisions_are_deterministic`, `the_cap_is_accepted_and_one_more_is_refused`, `a_limit_chosen_by_the_caller_is_the_one_enforced`, `the_default_is_the_labelled_estimate_from_eight_in_the_morning`, `a_supplied_profile_keeps_its_source_and_attribution`, `the_time_of_day_demand_is_driven_from_a_session`, `an_agent_can_set_the_hour_and_read_the_demand_with_its_source`, `traffic_is_driven_from_a_session`, `a_player_hitting_traffic_is_reported_in_get_traffic`, `an_agent_can_add_traffic_to_a_world_and_read_it`, `an_agent_sees_the_player_hit_traffic_in_get_traffic`, `traffic_arrives_as_the_core_reports_it_in_the_godot_frame` |
| `enable_signals` | `sim_traffic::Traffic::enable_signals` | `session` | `enable_signals` | juego | `signals_are_enabled_read_labelled_synthetic_and_repeatable`, `signal_requests_are_validated_and_bounded`, `signals_are_driven_from_a_session`, `an_agent_can_add_signals_to_traffic_and_read_them`, `signals_are_placed_at_the_stop_lines_and_show_the_core_colour` |
| `get_signals` | `sim_traffic::Traffic::signal_heads` | `session` | `get_signals` | NO | `signals_are_enabled_read_labelled_synthetic_and_repeatable`, `signal_requests_are_validated_and_bounded`, `signals_are_driven_from_a_session`, `an_agent_can_add_signals_to_traffic_and_read_them`, `signals_are_placed_at_the_stop_lines_and_show_the_core_colour` |

## Gaps

Capacidades del núcleo sin acceso desde CLI ni MCP.

| CAPABILITY | CORE | CLI | MCP | GUI | MOTIVO |
|---|---|---|---|---|---|
| especificación de vehículo propia | `sim_physics::VehicleSpec` | NO | NO | NO | solo se puede elegir uno de los vehículos de `list_vehicles` (provisionales o del catálogo); no se aceptan especificaciones nuevas |
| muestreo de la línea central de un carril | `sim_map::LaneGraph::centerline` | NO | NO | NO | `get_map_info` solo da el punto de entrada de cada carril |
| generador aleatorio del mundo | `sim_core::World::rng_mut` | NO | NO | NO | ninguna operación consume aleatoriedad todavía |
