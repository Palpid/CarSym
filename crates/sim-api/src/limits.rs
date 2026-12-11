use schemars::JsonSchema;
use serde::Serialize;

/// Bounds on what any caller can make the process do or allocate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Limits {
    pub max_sessions: usize,
    pub max_actors_per_session: usize,
    /// Vehicles of the traffic of one world.
    pub max_traffic_vehicles: usize,
    /// Physical bodies the traffic of one world may have at once, wrecks
    /// included: the traffic vehicles near a managed vehicle.
    pub max_traffic_bodies: usize,
    /// Collisions between managed vehicles and traffic that a world keeps for
    /// get_traffic; older ones are dropped and counted in `collisions_total`.
    pub max_traffic_collisions: usize,
    /// Also bounds the length of a scenario.
    pub max_ticks_per_request: u32,
    pub max_queued_inputs_per_actor: usize,
    /// Obstacles a request may add to a world.
    pub max_obstacles: usize,
    /// Boxes that the barriers and obstacles of a map package may amount to.
    pub max_map_boxes: usize,
    pub max_scenario_inputs: usize,
    pub max_map_bytes: usize,
    /// Size of a map package file.
    pub max_package_bytes: usize,
    /// XML nodes of a map, including text and comments.
    pub max_map_nodes: u32,
    /// Attributes of all elements of a map; one element may have 64.
    pub max_map_attributes: usize,
    /// Triangles of the road surface of one map.
    pub max_surface_triangles: usize,
    /// Vertices listed by one get_road_surface reply; a reply holds whole
    /// patches, of at most 4096 vertices each.
    pub max_surface_vertices_per_response: usize,
    /// Size of one request line, and of a scenario file.
    pub max_request_bytes: usize,
    /// Events listed in one response; the total is always reported.
    pub max_events_per_response: usize,
    /// Events a session keeps for get_events; older ones are dropped and
    /// counted.
    pub max_retained_events: usize,
    /// Roads and lanes listed by get_map_info.
    pub max_listed_map_items: usize,
    /// Steps a recording holds; a longer run is recorded up to here.
    pub max_recording_ticks: u32,
    /// Spawns, removals and changes of controls a recording holds.
    pub max_recording_commands: usize,
    /// Vehicles alive summed over the steps of a recording; replaying costs about
    /// as much as that many steps of one vehicle.
    pub max_recording_actor_ticks: u64,
    pub max_recording_bytes: usize,
    /// Wall-clock time one request may spend simulating, checked before every
    /// step. How far it gets then depends on the machine.
    pub max_request_millis: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_sessions: 8,
            max_actors_per_session: 128,
            max_traffic_vehicles: 2_048,
            max_traffic_bodies: 64,
            max_traffic_collisions: 256,
            max_ticks_per_request: 36_000,
            max_queued_inputs_per_actor: 256,
            max_obstacles: 1_024,
            max_map_boxes: 2_048,
            max_scenario_inputs: 10_000,
            max_map_bytes: 16 << 20,
            max_package_bytes: 32 << 20,
            max_map_nodes: 200_000,
            max_map_attributes: 1_000_000,
            max_surface_triangles: 500_000,
            max_surface_vertices_per_response: 20_000,
            max_request_bytes: 8 << 20,
            max_events_per_response: 1_000,
            max_retained_events: 20_000,
            max_listed_map_items: 2_000,
            max_recording_ticks: 36_000,
            max_recording_commands: 50_000,
            max_recording_actor_ticks: 1_000_000,
            max_recording_bytes: 8 << 20,
            max_request_millis: 60_000,
        }
    }
}
