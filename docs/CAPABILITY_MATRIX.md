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
| `get_road_surface` | `sim_map::LaneGraph::surface` | `session` | `get_road_surface` | NO | `the_road_surface_of_a_world_is_read_in_pages`, `a_drive_on_a_map_is_identical_everywhere` |
| `run_scenario` | `sim_physics::Simulation` | `scenario run`, `session` | `run_scenario` | NO | `a_scenario_runs_and_repeats_exactly`, `the_same_scenario_gives_identical_outcomes_everywhere` |

## Gaps

Capacidades del núcleo sin acceso desde CLI ni MCP.

| CAPABILITY | CORE | CLI | MCP | GUI | MOTIVO |
|---|---|---|---|---|---|
| especificación de vehículo propia | `sim_physics::VehicleSpec` | NO | NO | NO | solo se usa la especificación por defecto; la GUI lee sus dimensiones para dibujar, CLI y MCP no las exponen |
| muestreo de la línea central de un carril | `sim_map::LaneGraph::centerline` | NO | NO | NO | `get_map_info` solo da el punto de entrada de cada carril |
| generador aleatorio del mundo | `sim_core::World::rng_mut` | NO | NO | NO | ninguna operación consume aleatoriedad todavía |
