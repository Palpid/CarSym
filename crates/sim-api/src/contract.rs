//! Request and response bodies. These types are the versioned contract.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sim_assets::{CatalogueVehicle, Manifest, SpawnPoint};
use sim_core::{EntityId, EntitySnapshot, Event, Pose, SurfacePatch, WorldSnapshot};
use sim_map::{DrivingDirection, LaneId, LaneType, Road};
use sim_physics::{BoxObstacle, VehicleSpec};
use sim_replay::{Digest, Divergence, Recording};

use crate::Limits;

/// The body of an operation that takes no arguments.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArguments {}

/// Where an OpenDRIVE document comes from.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MapSource {
    /// A file, subject to the file access of this process.
    Path(String),
    /// The document itself.
    Xodr(String),
    /// The id of an included or installed map package.
    Package(String),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MapQuery {
    pub map: MapSource,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWorld {
    pub seed: u64,
    /// Defaults to 1/60.
    #[serde(default)]
    pub timestep_seconds: Option<f64>,
    /// Its lanes give spawn points, and its road surface is what vehicles
    /// drive on. Without one the ground is flat at `z = 0`.
    #[serde(default)]
    pub map: Option<MapSource>,
    /// The kind of every vehicle of the world, from list_vehicles. Defaults to
    /// `sedan`.
    #[serde(default)]
    pub vehicle: Option<String>,
    /// Record the inputs of the world from the start, for save_recording. Only
    /// without a map or with a map package.
    #[serde(default)]
    pub record: bool,
    /// Fixed boxes, added to those of a map package.
    #[serde(default)]
    pub obstacles: Vec<BoxObstacle>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionRef {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActorRef {
    pub session_id: String,
    pub actor_id: EntityId,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PoseSpec {
    pub x: f64,
    pub y: f64,
    /// Height of the chassis centre. Defaults to where the vehicle rests on the
    /// highest road surface below, or on the ground.
    #[serde(default)]
    pub z: Option<f64>,
    /// Radians, counter-clockwise from +X.
    pub yaw: f64,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LanePoint {
    pub road: String,
    pub section: u32,
    pub lane: i32,
    /// Road coordinate in metres; defaults to half a vehicle length inside the
    /// end where traffic enters the lane.
    #[serde(default)]
    pub s: Option<f64>,
}

/// Where to put a new vehicle.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpawnAt {
    Pose(PoseSpec),
    /// A point on a lane centerline of the world's map.
    Lane(LanePoint),
    /// A spawn point of the world's map package, by name.
    SpawnPoint(String),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpawnActor {
    pub session_id: String,
    pub at: SpawnAt,
}

fn first_gear() -> i8 {
    1
}

/// The complete state of the driver's controls from `tick` on.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ControlVehicle {
    pub session_id: String,
    pub actor_id: EntityId,
    /// In `[0, 1]`.
    #[serde(default)]
    pub throttle: f64,
    /// In `[0, 1]`.
    #[serde(default)]
    pub brake: f64,
    /// In `[-1, 1]`; positive turns left.
    #[serde(default)]
    pub steer: f64,
    /// `-1` reverse, `0` neutral, `1` or more forward.
    #[serde(default = "first_gear")]
    pub gear: i8,
    /// Defaults to the current tick, that is, the next step.
    #[serde(default)]
    pub tick: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetEvents {
    pub session_id: String,
    /// Position of the first event wanted, counted from the start of the
    /// session; `next` of the previous reply.
    #[serde(default)]
    pub from: u64,
    /// Defaults to, and cannot exceed, the limit of events in a response.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetRoadSurface {
    pub session_id: String,
    /// Index of the first patch wanted; `next_patch` of the previous reply.
    #[serde(default)]
    pub from_patch: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdvanceSimulation {
    pub session_id: String,
    pub ticks: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScenarioSpawn {
    /// How inputs refer to this vehicle.
    pub name: String,
    pub at: SpawnAt,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScenarioInput {
    pub tick: u64,
    pub actor: String,
    #[serde(default)]
    pub throttle: f64,
    #[serde(default)]
    pub brake: f64,
    #[serde(default)]
    pub steer: f64,
    #[serde(default = "first_gear")]
    pub gear: i8,
}

/// A complete, self-contained run.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub version: u32,
    pub seed: u64,
    #[serde(default)]
    pub timestep_seconds: Option<f64>,
    /// A relative path is resolved from the directory of the scenario file.
    #[serde(default)]
    pub map: Option<MapSource>,
    /// As in create_world.
    #[serde(default)]
    pub vehicle: Option<String>,
    #[serde(default)]
    pub obstacles: Vec<BoxObstacle>,
    /// Spawned in this order before the first step.
    #[serde(default)]
    pub spawns: Vec<ScenarioSpawn>,
    #[serde(default)]
    pub inputs: Vec<ScenarioInput>,
    /// Number of steps to run.
    pub ticks: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioSource {
    /// A JSON file, subject to the file access of this process.
    Path(String),
    Inline(Box<Scenario>),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunScenario {
    pub scenario: ScenarioSource,
    /// How many events to pass over before listing them. A run repeats exactly,
    /// so this pages through a long one.
    #[serde(default)]
    pub events_from: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveRecording {
    pub session_id: String,
    /// A new file to write, subject to the file access of this process; the
    /// recording is returned when absent.
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecordingSource {
    /// A recording file, subject to the file access of this process.
    Path(String),
    Inline(Box<Recording>),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplayRequest {
    pub recording: RecordingSource,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct RecordingSaved {
    pub session_id: String,
    pub ticks: u64,
    pub commands: usize,
    pub checkpoints: usize,
    /// The world went on after the recording reached its limit.
    pub truncated: bool,
    /// Hashes at the last recorded tick.
    pub end: Digest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording: Option<Box<Recording>>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ReplayOpened {
    pub session_id: String,
    pub ticks: u64,
    pub seed: u64,
    pub timestep_seconds: f64,
    pub vehicle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map: Option<MapSummary>,
}

/// How a replay session stands.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ReplayState {
    /// Length of the recording.
    pub ticks: u64,
    pub finished: bool,
    pub checkpoints_checked: u32,
    /// The first difference from the recording, if any so far.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divergence: Option<Divergence>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ReplayReport {
    /// Every command applied and every hash agreed, to the end. Holds for the
    /// same build on the same platform only.
    pub matched: bool,
    pub ticks: u64,
    pub completed_ticks: u32,
    pub cancelled: bool,
    pub checkpoints_checked: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divergence: Option<Divergence>,
    /// Hashes the recording ends with.
    pub expected: Digest,
    /// Hashes of this run where it stopped.
    pub actual: Digest,
    pub snapshot: WorldSnapshot,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OperationSummary {
    pub name: &'static str,
    pub summary: &'static str,
    /// Whether it changes the state of a session or writes a file.
    pub mutates: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Capabilities {
    pub api_version: u32,
    pub version: &'static str,
    pub operations: Vec<OperationSummary>,
    pub limits: Limits,
    /// What a caller might expect and does not get.
    pub limitations: Vec<&'static str>,
    /// `disabled`, `root` or `unrestricted`.
    pub file_access: &'static str,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Diagnostics {
    pub healthy: bool,
    pub version: &'static str,
    pub api_version: u32,
    pub os: &'static str,
    pub arch: &'static str,
    pub checks: Vec<Check>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MapSummary {
    pub name: String,
    pub revision: String,
    pub roads: usize,
    pub junctions: usize,
    pub driving_lanes: usize,
    /// What the map package carries as `map.objects.json`; absent when it has
    /// none or the map did not come from a package.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub objects: Option<MapObjectCounts>,
}

/// Signals and road objects of a map package, counted. Their data is neutral:
/// positions, kinds and signal grouping, no names (`docs/MAP_FORMAT.md`).
#[derive(Debug, Serialize, JsonSchema)]
pub struct MapObjectCounts {
    pub signals: usize,
    pub signal_references: usize,
    pub controllers: usize,
    pub objects: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MapValidation {
    /// Always true: an invalid map is reported as an error.
    pub valid: bool,
    pub summary: MapSummary,
    pub surface: SurfaceSummary,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SurfaceSummary {
    pub patches: usize,
    pub vertices: usize,
    pub triangles: usize,
    /// Junctions whose lanes are at too different heights to be paved between.
    pub unfilled_junctions: Vec<String>,
}

/// Whole patches of the road surface that vehicles of a world collide with, in
/// the world frame.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoadSurfacePage {
    pub session_id: String,
    /// Version of this geometry format.
    pub surface_version: u32,
    pub patches_total: usize,
    pub vertices_total: usize,
    pub triangles_total: usize,
    /// Height of the infinite flat ground under the surface.
    pub ground_z: f64,
    pub from_patch: u32,
    /// Where to continue, absent on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_patch: Option<u32>,
    pub patches: Vec<SurfacePatch>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnableTraffic {
    pub session_id: String,
    /// Seeds the choice of lanes, routes and driver parameters. Traffic with the
    /// same map, seed and count drives identically.
    pub seed: u64,
    /// Vehicles kept on the road, from 1 to `max_traffic_vehicles`. One that
    /// reaches a dead end is replaced at the start of another lane.
    pub vehicles: u32,
    /// A traffic vehicle gets a physical body when it is this near (metres, on
    /// the ground) a managed vehicle: 5 to 200, default 40.
    #[serde(default)]
    pub near_radius: Option<f64>,
    /// It loses the body when it is farther than this from every managed
    /// vehicle: at least `near_radius` + 1, up to 400, default 60.
    #[serde(default)]
    pub far_radius: Option<f64>,
    /// How long a traffic vehicle that a managed vehicle has hit stays as a
    /// wreck before it is removed, in seconds: 1 to 120, default 10.
    #[serde(default)]
    pub wreck_seconds: Option<f64>,
    /// Hour of the simulated day at the start, in `[0, 24)`. Default 8. The
    /// number of vehicles follows a demand profile through the day: `vehicles`
    /// is the count at the peak (factor 1).
    #[serde(default)]
    pub start_hour: Option<f64>,
    /// Simulated seconds of the day per simulated second of the world, 0 to
    /// 3600. Default 1 (real time); 60 makes an hour pass in a minute; 0 stops
    /// the clock.
    #[serde(default)]
    pub time_scale: Option<f64>,
    /// A demand profile given inline. Without `profile` and `profile_path` the
    /// built-in generic estimate is used, with `profile_source: "estimate"`.
    #[serde(default)]
    pub profile: Option<DemandProfileSpec>,
    /// Path of a JSON file with the same shape as `profile`, read through the
    /// file access of the server. Not together with `profile`.
    #[serde(default)]
    pub profile_path: Option<String>,
}

/// A demand profile supplied by the caller, so that real data can be plugged in.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DemandProfileSpec {
    /// What the numbers are: `estimate` for assumptions, or a short name for
    /// the kind of data (for example `"measured"`). It is repeated in every
    /// output and in the HUD, so it must not overstate the data.
    pub source: String,
    /// Who made the data: dataset, publisher and licence. Required unless
    /// `source` is `estimate`.
    #[serde(default)]
    pub attribution: Option<String>,
    /// Exactly 24 factors, from 0 to 1, the fraction of the peak at the start
    /// of hours 0 to 23. The curve between hours is linear and wraps at
    /// midnight.
    pub hourly: Vec<f64>,
    /// Multiplier from 0 to 100 of how likely a road, by OpenDRIVE road id, is
    /// to receive a new vehicle, relative to its number of lanes. Absent roads
    /// count as 1.
    #[serde(default)]
    pub segment_weights: Option<std::collections::BTreeMap<String, f64>>,
}

/// What the time-of-day demand of a world's traffic is doing.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct TrafficDemandState {
    /// Hour of the simulated day, in `[0, 24)`.
    pub hour: f64,
    /// Fraction of the peak that is wanted at `hour`.
    pub demand_factor: f64,
    /// Vehicles wanted now: `round(vehicles * demand_factor)`, wrecks included.
    /// The count on the road follows it at a few vehicles per second.
    pub target_vehicles: u32,
    /// Where the hourly curve comes from: `estimate` (generic, made up, not
    /// measured) or the `source` of a supplied profile.
    pub profile_source: String,
    /// Who the supplied profile is attributed to; absent for the estimate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_attribution: Option<String>,
    /// Where the per-road weights come from: `estimate` (proportional to the
    /// number of lanes) or the profile's `source` when it carries weights.
    pub segment_weights_source: String,
    pub time_scale: f64,
    /// Vehicles taken off the road because demand fell, since traffic was
    /// enabled.
    pub removed_by_demand: u64,
}

/// How the signals of a world are planned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SignalMode {
    /// No signals; removes them if there were any.
    Off,
    /// Fixed-time plans generated from the seed. No real cycle data exists, so
    /// the durations are assumptions. Where the map has signal controllers
    /// (`.carsymmap` with `map.objects.json`), the lanes they govern and their
    /// phase order come from the map and their heads say `plan_source: map`;
    /// every other head is `plan_source: synthetic`.
    Synthetic,
}

/// Where a signal plan comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanSource {
    /// Generated, not real.
    Synthetic,
    /// The lane and its phase come from the map's own signals and controllers.
    /// The durations are assumptions all the same.
    Map,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnableSignals {
    pub session_id: String,
    pub mode: SignalMode,
    /// Seeds the offset of each junction's cycle. Ignored by `off`.
    #[serde(default)]
    pub seed: u64,
    /// Green time of each phase, 5 to 120 s. Default 20.
    #[serde(default)]
    pub green_seconds: Option<f64>,
    /// Amber time of each phase, 1 to 10 s. Default 3.
    #[serde(default)]
    pub amber_seconds: Option<f64>,
    /// Both directions red between phases, 0 to 10 s. Default 2.
    #[serde(default)]
    pub all_red_seconds: Option<f64>,
    /// Junction ids to signal, at most 256; every junction with at least two
    /// incoming lanes when absent.
    #[serde(default)]
    pub junctions: Option<Vec<String>>,
}

/// What a signal shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SignalColor {
    Green,
    Amber,
    Red,
}

/// The signal at the stop line at the end of one incoming lane.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct SignalHeadState {
    pub junction: String,
    /// The lane that stops here; its end is the stop line.
    pub lane: LaneId,
    /// The stop line: the end of the lane centreline in the world frame (`z` is
    /// the height of the road), with the heading of the traffic that stops.
    pub stop_line: Pose,
    /// 0 or 1: lanes of one phase show the same colour.
    pub phase: u8,
    pub state: SignalColor,
    /// Seconds of simulated time until `state` changes.
    pub seconds_to_change: f64,
    pub plan_source: PlanSource,
}

/// The timings of the signals of a world.
#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
pub struct SignalTimings {
    pub seed: u64,
    pub green_seconds: f64,
    pub amber_seconds: f64,
    pub all_red_seconds: f64,
    /// Both phases together.
    pub cycle_seconds: f64,
    pub plan_source: PlanSource,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SignalsEnabled {
    pub session_id: String,
    pub mode: SignalMode,
    /// Absent when the mode is `off`.
    pub timings: Option<SignalTimings>,
    /// Signal heads now in force.
    pub signals: u32,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SignalsState {
    pub session_id: String,
    /// Steps the traffic, and so the signals, have taken.
    pub tick: u64,
    /// Absent when the world has no signals.
    pub timings: Option<SignalTimings>,
    /// Ordered by lane.
    pub signals: Vec<SignalHeadState>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TrafficEnabled {
    pub session_id: String,
    pub seed: u64,
    pub vehicles: u32,
    /// The radii, wreck time and body cap in force.
    pub physics: TrafficPhysics,
    /// The demand at the start hour.
    #[serde(flatten)]
    pub demand: Option<TrafficDemandState>,
}

/// When the traffic of a world has physical bodies and what a hit does.
#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
pub struct TrafficPhysics {
    pub near_radius: f64,
    pub far_radius: f64,
    pub wreck_seconds: f64,
    /// Most bodies at once, wrecks included (`max_traffic_bodies`).
    pub max_bodies: u32,
    /// Smallest contact impulse, in newton seconds, that counts as a hit.
    pub impulse_threshold: f64,
}

/// What a traffic vehicle is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrafficVehicleStatus {
    /// An agent on its lane.
    Driving,
    /// Hit by a managed vehicle: off its lane, moved by physics, an obstacle
    /// until its time is up.
    Wrecked,
}

/// A hit of a managed vehicle on a traffic vehicle.
#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
pub struct TrafficCollisionState {
    /// Steps the traffic had taken (`tick` of get_traffic) when it was found.
    pub tick: u64,
    pub traffic_id: u64,
    /// The managed actor.
    pub actor_id: EntityId,
    /// Impulse of the contact in newton seconds.
    pub impulse: f64,
}

/// A vehicle of the traffic of a world.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct TrafficVehicleState {
    /// Never reused within one world.
    pub id: u64,
    pub lane: LaneId,
    /// The junction whose connecting lane the vehicle is on, if any.
    pub junction: Option<String>,
    /// Distance travelled along the lane, in metres, to the vehicle's centre.
    pub distance: f64,
    /// Centre of the vehicle on the lane centreline, in the world frame; `z` is
    /// the height of the road, not of the chassis.
    pub pose: Pose,
    /// Along the lane, in m/s.
    pub speed: f64,
    pub acceleration: f64,
    pub length: f64,
    pub width: f64,
    pub desired_speed: f64,
    /// `wrecked` after a hit: then `pose` is where physics left the vehicle (`z`
    /// is still the height of the road under it), `speed` is its ground speed
    /// and `lane` and `distance` are where it left its lane.
    pub status: TrafficVehicleStatus,
    /// Whether the vehicle has a physical body now: near a managed vehicle, or
    /// wrecked.
    pub physical: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TrafficState {
    pub session_id: String,
    /// Steps the traffic has taken.
    pub tick: u64,
    pub seed: u64,
    /// Ordered by id.
    pub vehicles: Vec<TrafficVehicleState>,
    /// Vehicles that reached a dead end since traffic was enabled.
    pub despawned: u64,
    /// The signals of the world, in the same form as `get_signals`; empty when
    /// there are none. They are part of `state_hash`.
    pub signals: Vec<SignalHeadState>,
    /// The radii, wreck time and body cap in force.
    pub physics: TrafficPhysics,
    /// Vehicles that have a body now, wrecks included.
    pub bodies: u32,
    /// Vehicles that are wrecks now.
    pub wrecks: u32,
    /// The most recent hits of managed vehicles on traffic, oldest first; at
    /// most `max_traffic_collisions` (256).
    pub collisions: Vec<TrafficCollisionState>,
    /// Hits since traffic was enabled, those dropped from `collisions` included.
    pub collisions_total: u64,
    /// Time of day, demand factor, target count and where the profile comes
    /// from.
    #[serde(flatten)]
    pub demand: Option<TrafficDemandState>,
    /// 64-bit FNV-1a digest of the whole traffic state as 16 hex digits, for
    /// comparing runs. Not cryptographic.
    pub state_hash: String,
}

/// Where a fixed box of a world comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObstacleKind {
    /// Added by create_world.
    Request,
    /// A guard rail of the map package.
    Barrier,
    /// Another fixed object of the map package.
    Obstacle,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
pub struct ObstacleView {
    /// What a collision event with an obstacle names.
    pub index: u32,
    pub kind: ObstacleKind,
    #[serde(flatten)]
    pub shape: BoxObstacle,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ObstacleList {
    pub session_id: String,
    /// Ordered by index.
    pub obstacles: Vec<ObstacleView>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct LaneInfo {
    pub id: LaneId,
    /// The OpenDRIVE lane type, kept as imported.
    pub lane_type: LaneType,
    pub direction: DrivingDirection,
    pub s_start: f64,
    pub s_end: f64,
    pub predecessors: Vec<LaneId>,
    pub successors: Vec<LaneId>,
    /// Centre of the lane at its default spawn point; `z` is the height of the
    /// road there, not of a vehicle.
    pub spawn_pose: Pose,
    pub width: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MapInfo {
    pub summary: MapSummary,
    pub roads: Vec<Road>,
    pub lanes: Vec<LaneInfo>,
    /// Whether `roads` or `lanes` were cut at the listing limit.
    pub truncated: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WorldCreated {
    pub session_id: String,
    pub seed: u64,
    pub timestep_seconds: f64,
    pub vehicle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map: Option<MapSummary>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WorldDestroyed {
    pub session_id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActorSpawned {
    pub session_id: String,
    pub actor_id: EntityId,
    pub pose: Pose,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActorDestroyed {
    pub session_id: String,
    pub actor_id: EntityId,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActorList {
    pub session_id: String,
    pub tick: u64,
    /// Ordered by id.
    pub actors: Vec<EntitySnapshot>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActorState {
    pub session_id: String,
    pub tick: u64,
    pub actor: EntitySnapshot,
    /// Inputs waiting for their tick.
    pub queued_inputs: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ControlQueued {
    pub session_id: String,
    pub actor_id: EntityId,
    /// The input takes effect on the step that starts at this tick.
    pub tick: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Advanced {
    pub session_id: String,
    pub tick: u64,
    pub completed_ticks: u32,
    /// The caller cancelled; the completed ticks stay applied.
    pub cancelled: bool,
    pub events: Vec<Event>,
    pub events_total: usize,
    /// Only in a session made by open_replay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay: Option<ReplayState>,
}

/// Events are recorded by the step that follows them.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EventPage {
    pub session_id: String,
    pub events: Vec<Event>,
    /// Position of the first listed event. Larger than asked when older events
    /// had been dropped.
    pub from: u64,
    /// Where to continue.
    pub next: u64,
    /// Events recorded since the session began.
    pub total: u64,
    /// The oldest of them, no longer held.
    pub dropped: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WorldState {
    pub session_id: String,
    pub snapshot: WorldSnapshot,
    /// Events of the last step; `snapshot.events` lists no more than a reply
    /// may, and get_events pages through all of them.
    pub events_total: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ScenarioResult {
    pub completed_ticks: u32,
    pub cancelled: bool,
    /// Actor id given to each spawn name.
    pub actors: BTreeMap<String, EntityId>,
    pub events: Vec<Event>,
    pub events_total: usize,
    pub snapshot: WorldSnapshot,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackageId {
    pub id: String,
}

/// A map package file, subject to the file access of this process.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackageFile {
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateMapPackage {
    /// A directory holding `manifest.json` (without `bounds` and `files`),
    /// `map.xodr` and `LICENSES`.
    pub source: String,
    /// The `.carsymmap` file to write. It must not exist.
    pub output: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MapListing {
    pub id: String,
    /// Part of the application rather than installed by the user.
    pub included: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Names, for `{"spawn_point": name}` of spawn_actor.
    pub spawn_points: Vec<String>,
    /// Why an installed file cannot be used. Listing checks the container, the
    /// manifest and the hashes; the map itself is judged when it is loaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MapList {
    pub maps: Vec<MapListing>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SpawnPose {
    #[serde(flatten)]
    pub point: SpawnPoint,
    /// On the road, not at the height of a vehicle.
    pub pose: Pose,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MapPackageInfo {
    pub included: bool,
    pub manifest: Manifest,
    pub map: MapSummary,
    pub spawn_points: Vec<SpawnPose>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PackageValidation {
    /// Always true: an invalid package is reported as an error.
    pub valid: bool,
    pub manifest: Manifest,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PackageCreated {
    pub id: String,
    pub version: String,
    pub output: String,
    pub bytes: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PackageInstalled {
    pub id: String,
    pub version: String,
    /// The version of the same id that this one replaced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_version: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct VehicleInfo {
    pub id: String,
    /// True: the dynamics (suspension, tyres, engine, brakes) are hand-picked or
    /// derived from the class, not measured from a real vehicle. The body of a
    /// catalogue vehicle is in `catalogue`.
    pub placeholder: bool,
    pub spec: VehicleSpec,
    /// The row of the vehicle catalogue that `spec` was built from. Absent for
    /// the hand-picked vehicles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalogue: Option<CatalogueVehicle>,
}

/// One row of the vehicle catalogue.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CatalogueRow {
    #[serde(flatten)]
    pub vehicle: CatalogueVehicle,
    /// Whether `create_world` can use it: only vehicles with four wheels.
    pub drivable: bool,
}

/// The vehicle catalogue: measured bodies with generic names, as data.
#[derive(Debug, Serialize, JsonSchema)]
pub struct VehicleCatalogueInfo {
    pub id: String,
    pub version: String,
    /// Where the readings come from, with the revision.
    pub source: String,
    pub license: String,
    pub attribution: String,
    /// For each estimated number, how it was worked out.
    pub estimate_methods: BTreeMap<String, String>,
    /// Ordered by id.
    pub vehicles: Vec<CatalogueRow>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct VehicleList {
    /// The first is the default.
    pub vehicles: Vec<VehicleInfo>,
}
