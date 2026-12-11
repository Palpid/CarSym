//! The single list of operations. Requests, responses, schemas and the
//! advertised capabilities are all generated from it, so they cannot disagree.

use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    ActorDestroyed, ActorList, ActorRef, ActorSpawned, ActorState, AdvanceSimulation, Advanced,
    ApiError, Capabilities, ControlQueued, ControlVehicle, CreateMapPackage, CreateWorld,
    Diagnostics, EnableSignals, EnableTraffic, ErrorCode, EventPage, GetEvents, GetRoadSurface,
    MapInfo, MapList, MapPackageInfo, MapQuery, MapValidation, NoArguments, ObstacleList,
    PackageCreated, PackageFile, PackageId, PackageInstalled, PackageValidation, RecordingSaved,
    ReplayOpened, ReplayReport, ReplayRequest, RoadSurfacePage, RunScenario, SaveRecording,
    ScenarioResult, SessionRef, SignalsEnabled, SignalsState, SpawnActor, TrafficEnabled,
    TrafficState, VehicleCatalogueInfo, VehicleList, WorldCreated, WorldDestroyed, WorldState,
};

/// One implemented operation.
pub struct Operation {
    /// The `op` of a JSON request and the name of the MCP tool.
    pub name: &'static str,
    pub summary: &'static str,
    pub mutates: bool,
    /// The core item that does the work.
    pub core: &'static str,
    input: fn() -> Value,
    output: fn() -> Value,
}

impl Operation {
    /// JSON Schema of the arguments.
    pub fn input_schema(&self) -> Value {
        (self.input)()
    }

    /// JSON Schema of the result.
    pub fn output_schema(&self) -> Value {
        (self.output)()
    }
}

fn input<T: JsonSchema>() -> Value {
    SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

fn output<T: JsonSchema>() -> Value {
    SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

fn arguments<T: DeserializeOwned>(name: &str, value: Value) -> Result<T, ApiError> {
    serde_json::from_value(value).map_err(|error| {
        ApiError::new(
            ErrorCode::InvalidRequest,
            format!("invalid arguments for {name}: {error}"),
        )
    })
}

macro_rules! operations {
    ($($variant:ident($input:ty) -> $output:ty, $name:literal, $mutates:literal, $core:literal,
       $summary:literal;)*) => {
        /// A request for one operation.
        #[derive(Debug)]
        pub enum Request {
            $($variant($input),)*
        }

        /// The result of an operation, serialized without a wrapper.
        #[derive(Debug, Serialize)]
        #[serde(untagged)]
        pub enum Response {
            $($variant(Box<$output>),)*
        }

        impl Request {
            /// Builds the request for operation `name` from its arguments.
            pub fn parse(name: &str, value: Value) -> Result<Self, ApiError> {
                match name {
                    $($name => arguments(name, value).map(Self::$variant),)*
                    _ => Err(ApiError::new(
                        ErrorCode::UnknownOperation,
                        format!("unknown operation `{name}`"),
                    )
                    .with_hint("get_capabilities lists the operations")),
                }
            }
        }

        pub const OPERATIONS: &[Operation] = &[
            $(Operation {
                name: $name,
                summary: $summary,
                mutates: $mutates,
                core: $core,
                input: input::<$input>,
                output: output::<$output>,
            },)*
        ];
    };
}

operations! {
    GetCapabilities(NoArguments) -> Capabilities, "get_capabilities", false,
        "sim_api::OPERATIONS",
        "List the implemented operations, the resource limits and the known limitations.";
    RunDiagnostics(NoArguments) -> Diagnostics, "run_diagnostics", false,
        "sim_map + sim_physics",
        "Check that map import and repeatable headless physics work on this machine.";
    ValidateMap(MapQuery) -> MapValidation, "validate_map", false,
        "sim_map::LaneGraph::from_xodr",
        "Import an OpenDRIVE map and report whether it is usable.";
    GetMapInfo(MapQuery) -> MapInfo, "get_map_info", false,
        "sim_map::LaneGraph",
        "Describe the roads, driving lanes, connections and spawn points of a map.";
    ListMaps(NoArguments) -> MapList, "list_maps", false,
        "sim_assets::MapStore::list",
        "List the included and installed map packages, checking containers and hashes but not their maps.";
    GetMapPackage(PackageId) -> MapPackageInfo, "get_map_package", false,
        "sim_assets::MapStore::load",
        "Describe one map package: manifest, map and spawn points.";
    ValidateMapPackage(PackageFile) -> PackageValidation, "validate_map_package", false,
        "sim_assets::Package::read",
        "Check a map package file without installing it.";
    CreateMapPackage(CreateMapPackage) -> PackageCreated, "create_map_package", true,
        "sim_assets::Package::build",
        "Make a map package file from a directory with a manifest, a map and licences.";
    InstallMapPackage(PackageFile) -> PackageInstalled, "install_map_package", true,
        "sim_assets::MapStore::install",
        "Validate a local map package file and install it for the current user.";
    ListVehicles(NoArguments) -> VehicleList, "list_vehicles", false,
        "sim_physics::VehicleSpec::catalog + from_body",
        "List the vehicles that a world can use: three hand-picked ones and those of the vehicle catalogue with four wheels. Their dynamics are placeholders.";
    ListVehicleCatalogue(NoArguments) -> VehicleCatalogueInfo, "list_vehicle_catalogue", false,
        "sim_assets::VehicleCatalogue",
        "List the vehicle catalogue: generic names, class, size, wheelbase and mass of road vehicles read from CARLA blueprints, with their provenance and which numbers are estimates.";
    CreateWorld(CreateWorld) -> WorldCreated, "create_world", true,
        "sim_physics::Simulation::new",
        "Create a session holding one world with an explicit seed.";
    DestroyWorld(SessionRef) -> WorldDestroyed, "destroy_world", true,
        "sim_api::Api",
        "Destroy a session and free its slot.";
    SpawnActor(SpawnActor) -> ActorSpawned, "spawn_actor", true,
        "sim_core::Command::Spawn",
        "Spawn a vehicle at a pose or on a lane of the world's map.";
    DestroyActor(ActorRef) -> ActorDestroyed, "destroy_actor", true,
        "sim_core::Command::Destroy",
        "Remove a vehicle.";
    ListActors(SessionRef) -> ActorList, "list_actors", false,
        "sim_core::World::snapshot",
        "List the vehicles of a world with their state.";
    InspectActor(ActorRef) -> ActorState, "inspect_actor", false,
        "sim_core::World::snapshot",
        "Get the state of one vehicle.";
    ControlVehicle(ControlVehicle) -> ControlQueued, "control_vehicle", true,
        "sim_core::Command::Input",
        "Set throttle, brake, steering and gear of a vehicle from a tick on.";
    AdvanceSimulation(AdvanceSimulation) -> Advanced, "advance_simulation", true,
        "sim_physics::Simulation::step",
        "Advance a world by a number of fixed timesteps and return the events.";
    GetEvents(GetEvents) -> EventPage, "get_events", false,
        "sim_core::Event",
        "Page through the recorded events of a world, saying how many were dropped.";
    GetWorldSnapshot(SessionRef) -> WorldState, "get_world_snapshot", false,
        "sim_core::World::snapshot",
        "Get the complete observable state of a world.";
    GetRoadSurface(GetRoadSurface) -> RoadSurfacePage, "get_road_surface", false,
        "sim_map::LaneGraph::surface",
        "Page through the road surface triangles that the vehicles of a world drive on.";
    GetObstacles(SessionRef) -> ObstacleList, "get_obstacles", false,
        "sim_assets::Package::barriers",
        "List the fixed boxes of a world: guard rails and obstacles that vehicles collide with.";
    SaveRecording(SaveRecording) -> RecordingSaved, "save_recording", true,
        "sim_replay::Recorder",
        "Save the inputs and state hashes of a world created with record.";
    ReplayRecording(ReplayRequest) -> ReplayReport, "replay_recording", false,
        "sim_replay::Player",
        "Run a recording in a temporary world and report the first divergence from it.";
    OpenReplay(ReplayRequest) -> ReplayOpened, "open_replay", true,
        "sim_replay::Player",
        "Create a session that advance_simulation drives from a recording.";
    RunScenario(RunScenario) -> ScenarioResult, "run_scenario", false,
        "sim_physics::Simulation",
        "Run a declarative scenario in a temporary world and return the outcome.";
    EnableTraffic(EnableTraffic) -> TrafficEnabled, "enable_traffic", true,
        "sim_traffic::Traffic::with_demand",
        "Fill the lanes of a world's map with AI vehicles from a seed, their number following a demand profile by time of day (a labelled estimate unless a profile is given); advance_simulation then drives them and the clock. Those near a managed vehicle get a physical body and can be hit.";
    GetTraffic(SessionRef) -> TrafficState, "get_traffic", false,
        "sim_traffic::Traffic::vehicles",
        "Get the pose, speed, lane and status of every AI vehicle of a world, the hits of managed vehicles on them, its signals, the time of day with the demand factor, target count and profile source, and a hash of their state.";
    EnableSignals(EnableSignals) -> SignalsEnabled, "enable_signals", true,
        "sim_traffic::Traffic::enable_signals",
        "Put deterministic fixed-time traffic signals (synthetic plans, from a seed) on the junctions of a world's traffic, or remove them.";
    GetSignals(SessionRef) -> SignalsState, "get_signals", false,
        "sim_traffic::Traffic::signal_heads",
        "Get the state of every traffic signal of a world, the time to its next change and where its plan comes from.";
}
