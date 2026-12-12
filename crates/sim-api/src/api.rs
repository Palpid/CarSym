use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use sim_assets::MapStore;
use sim_core::{EntityId, InputCommand, SurfaceMesh};

use crate::session::{EventLog, Session, Stop, Watch};
use crate::{
    API_VERSION, ActorDestroyed, ActorList, ActorSpawned, ActorState, Advanced, ApiError,
    Capabilities, ControlQueued, DEFAULT_VEHICLE, DemandProfileSpec, EnableTraffic, ErrorCode,
    EventPage, FileAccess, Limits, MapValidation, OPERATIONS, ObstacleList, OperationSummary,
    Request, Response, RoadSurfacePage, SURFACE_VERSION, SignalColor, SignalHeadState, SignalMode,
    SignalTimings, SignalsEnabled, SignalsState, SurfaceSummary, TrafficCollisionState,
    TrafficDemandState, TrafficEnabled, TrafficPhysics, TrafficState, TrafficVehicleState,
    TrafficVehicleStatus, WorldCreated, WorldDestroyed, WorldState, vehicle,
};
use crate::{catalogue, diagnostics, map, maps, replay, scenario, strict};
use sim_replay::Setup;
use sim_traffic::{DemandConfig, DemandProfile, SignalConfig, VehicleStatus};

const LIMITATIONS: &[&str] = &[
    "Without a map the ground is flat at z = 0; with one, the road surface lies over a flat ground 0.1 m under its lowest point. Boxes are the only obstacles; guard rails are chains of boxes up to 3 m long.",
    "The road surface is level across: no superelevation, raised kerbs or terrain, and no markings.",
    "Where the lanes of a sloping junction overlap at different heights the highest one is driven on.",
    "The tyre model does not hold a rolling car on a slope; only a braked, nearly still one does not creep.",
    "The three first vehicles of list_vehicles have placeholder values not measured from real cars; for those of the vehicle catalogue the size, wheelbase and mass come from CARLA blueprints (wheelbase and mass are mostly estimates, see list_vehicle_catalogue) and the suspension, tyres and engine are derived from the class. Two-wheeled vehicles are listed but cannot be driven. A world uses one kind.",
    "Map packages hold OpenDRIVE only: no scenery, no markings and no signature; there is no uninstall.",
    "Traffic is AI vehicles that follow lane centrelines, do not change lanes, include no pedestrians and are not recorded. Only those within 40 m of a managed vehicle (default) have a physical body; one that a managed vehicle hits leaves its lane, becomes a wreck for 10 s (default) and is then replaced. Traffic vehicles do not collide with each other or with fixed boxes. Other actors only count as leaders when ahead, in line and heading the same way. Traffic signals are opt-in, fixed-time, two-phase and synthetic (no real cycles exist, and map signals are not read); they do not detect traffic or turn arrows. There are no sensors, weather or benchmarks.",
    "A recording replays only with the same build on the same platform and the same map package; it needs a map package or no map, and holds at most 36000 ticks.",
    "Repeatability is only claimed for the same build on the same platform.",
    "Sessions live in the memory of one process; a request runs while no other does.",
    "A request stops with deadline_exceeded once its time is up; a step is never interrupted.",
    "Collisions between vehicles are tested up to 300 m/s of closing speed at steps of 1/60 and 1/30 s.",
];

/// The sessions of one process and the rules that apply to them.
pub struct Api {
    limits: Limits,
    files: FileAccess,
    /// Where map packages are installed.
    maps: MapStore,
    sessions: BTreeMap<String, Session>,
    /// Never decreases, so that a stale id cannot reach a newer session.
    sessions_created: u64,
}

/// The envelope of one answer in the JSON request form.
#[derive(Debug, Serialize)]
pub struct Reply {
    pub api_version: u32,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// Copied from the request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Response>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
}

impl Reply {
    pub fn new(
        op: Option<String>,
        request_id: Option<Value>,
        outcome: Result<Response, ApiError>,
    ) -> Self {
        let (result, error) = match outcome {
            Ok(result) => (Some(result), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            api_version: API_VERSION,
            ok: error.is_none(),
            op,
            request_id,
            result,
            error,
        }
    }
}

impl Api {
    /// Uses the map packages of the current user.
    pub fn new(limits: Limits, files: FileAccess) -> Self {
        Self {
            limits,
            files,
            maps: MapStore::from_environment(),
            sessions: BTreeMap::new(),
            sessions_created: 0,
        }
    }

    /// Replaces where map packages are installed.
    #[must_use]
    pub fn with_map_store(mut self, maps: MapStore) -> Self {
        self.maps = maps;
        self
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Answers one request written as a JSON object with an `op` member, the
    /// arguments of that operation and optionally `api_version` and
    /// `request_id`.
    pub fn handle_line(&mut self, line: &str) -> Reply {
        let max = self.limits.max_request_bytes;
        if line.len() > max {
            return Reply::new(None, None, Err(ApiError::limit("bytes in a request", max)));
        }
        let invalid = |message: String| {
            Reply::new(
                None,
                None,
                Err(ApiError::new(ErrorCode::InvalidRequest, message)),
            )
        };
        let mut object = match strict::parse(line) {
            Ok(Value::Object(object)) => object,
            Ok(_) => return invalid("a request is a JSON object".into()),
            Err(error) => return invalid(format!("not valid JSON: {error}")),
        };
        let Some(Value::String(op)) = object.remove("op") else {
            return invalid("a request needs a string member `op`".into());
        };
        let request_id = object.remove("request_id");
        let outcome = match object.remove("api_version") {
            Some(version) if version != API_VERSION => Err(ApiError::new(
                ErrorCode::UnsupportedVersion,
                format!("api_version {version} is not {API_VERSION}"),
            )),
            _ => {
                Request::parse(&op, Value::Object(object)).and_then(|request| self.execute(request))
            }
        };
        Reply::new(Some(op), request_id, outcome)
    }

    pub fn execute(&mut self, request: Request) -> Result<Response, ApiError> {
        self.execute_cancellable(request, &|| false)
    }

    /// `cancel` is asked before every simulation step.
    pub fn execute_cancellable(
        &mut self,
        request: Request,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Response, ApiError> {
        let limits = self.limits;
        Ok(match request {
            Request::GetCapabilities(_) => Response::GetCapabilities(Box::new(self.capabilities())),
            Request::RunDiagnostics(_) => Response::RunDiagnostics(Box::new(diagnostics::run())),
            Request::ValidateMap(query) => {
                let graph = map::load(&query.map, &self.files, &self.maps, None, &limits)?.graph;
                let surface = map::surface(&graph, &limits)?;
                Response::ValidateMap(Box::new(MapValidation {
                    valid: true,
                    summary: map::summary(&graph),
                    surface: SurfaceSummary {
                        patches: surface.mesh.patches.len(),
                        vertices: surface.mesh.vertex_count(),
                        triangles: surface.mesh.triangle_count(),
                        unfilled_junctions: surface.unfilled_junctions,
                    },
                }))
            }
            Request::GetMapInfo(query) => {
                let graph = map::load(&query.map, &self.files, &self.maps, None, &limits)?.graph;
                Response::GetMapInfo(Box::new(map::info(&graph, &limits)?))
            }
            Request::CreateWorld(request) => {
                if self.sessions.len() >= limits.max_sessions {
                    return Err(ApiError::limit("sessions", limits.max_sessions));
                }
                let name = request.vehicle.as_deref().unwrap_or(DEFAULT_VEHICLE);
                let spec = vehicle(name)?;
                let loaded = request
                    .map
                    .as_ref()
                    .map(|source| map::load(source, &self.files, &self.maps, None, &limits))
                    .transpose()?;
                let identity = loaded.as_ref().and_then(|loaded| loaded.identity.clone());
                if request.record && loaded.is_some() && identity.is_none() {
                    return Err(ApiError::new(
                        ErrorCode::InvalidArgument,
                        "a recording names its map by package, and this one is not",
                    )
                    .with_hint("use a map package, or no map"));
                }
                let obstacles = request.record.then(|| request.obstacles.clone());
                let mut session = Session::new(
                    request.seed,
                    request.timestep_seconds,
                    loaded,
                    spec,
                    request.obstacles,
                    &limits,
                )?;
                if let Some(obstacles) = obstacles {
                    let setup = Setup {
                        seed: request.seed,
                        timestep_seconds: session.timestep_seconds(),
                        vehicle: name.to_string(),
                        map: identity,
                        obstacles,
                    };
                    session.record(setup, &limits);
                }
                let mut created = WorldCreated {
                    session_id: String::new(),
                    seed: request.seed,
                    timestep_seconds: session.timestep_seconds(),
                    vehicle: name.to_string(),
                    map: session.map().map(map::summary),
                };
                created.session_id = self.keep(session);
                Response::CreateWorld(Box::new(created))
            }
            Request::DestroyWorld(request) => {
                let session_id = request.session_id;
                self.sessions
                    .remove(&session_id)
                    .ok_or_else(|| unknown_session(&session_id))?;
                Response::DestroyWorld(Box::new(WorldDestroyed { session_id }))
            }
            Request::SpawnActor(request) => {
                let session = self.session(&request.session_id)?;
                let (actor_id, pose) = session.spawn(&request.at, &limits)?;
                Response::SpawnActor(Box::new(ActorSpawned {
                    session_id: request.session_id,
                    actor_id,
                    pose,
                }))
            }
            Request::DestroyActor(request) => {
                self.session(&request.session_id)?
                    .destroy(request.actor_id)?;
                Response::DestroyActor(Box::new(ActorDestroyed {
                    session_id: request.session_id,
                    actor_id: request.actor_id,
                }))
            }
            Request::ListActors(request) => {
                let session = self.session(&request.session_id)?;
                Response::ListActors(Box::new(ActorList {
                    tick: session.tick(),
                    actors: session.snapshot().entities,
                    session_id: request.session_id,
                }))
            }
            Request::InspectActor(request) => {
                let session = self.session(&request.session_id)?;
                let (actor, queued_inputs) = session.actor(request.actor_id)?;
                Response::InspectActor(Box::new(ActorState {
                    tick: session.tick(),
                    session_id: request.session_id,
                    actor,
                    queued_inputs,
                }))
            }
            Request::ControlVehicle(request) => {
                let session = self.session(&request.session_id)?;
                let input = InputCommand {
                    tick: request.tick.unwrap_or_else(|| session.tick()),
                    actor_id: request.actor_id,
                    throttle: request.throttle,
                    brake: request.brake,
                    steer: request.steer,
                    gear: request.gear,
                };
                session.control(input, &limits)?;
                Response::ControlVehicle(Box::new(ControlQueued {
                    session_id: request.session_id,
                    actor_id: input.actor_id,
                    tick: input.tick,
                }))
            }
            Request::AdvanceSimulation(request) => {
                let max = limits.max_ticks_per_request;
                if request.ticks == 0 {
                    return Err(ApiError::new(
                        ErrorCode::InvalidArgument,
                        "ticks must be at least 1",
                    ));
                }
                if request.ticks > max {
                    return Err(ApiError::limit("ticks", max as usize));
                }
                let request_id = request.session_id.clone();
                let session = self.session(&request.session_id)?;
                let mut log = EventLog::default();
                let watch = Watch::start(cancel, &limits);
                let advance = session.advance(request.ticks, &watch, &mut log, &limits);
                if advance.stopped == Some(Stop::Deadline) {
                    return Err(ApiError::deadline(
                        limits.max_request_millis,
                        advance.completed,
                    ));
                }
                Response::AdvanceSimulation(Box::new(Advanced {
                    tick: session.tick(),
                    session_id: request.session_id,
                    completed_ticks: advance.completed,
                    cancelled: advance.stopped == Some(Stop::Cancelled),
                    events: log.events,
                    events_total: log.total,
                    replay: self.session(&request_id)?.replay_state(),
                }))
            }
            Request::GetEvents(request) => {
                let max = limits.max_events_per_response;
                let limit = request.limit.map_or(max, |wanted| max.min(wanted as usize));
                let page = self
                    .session(&request.session_id)?
                    .events(request.from, limit);
                Response::GetEvents(Box::new(EventPage {
                    session_id: request.session_id,
                    next: page.from + page.events.len() as u64,
                    events: page.events,
                    from: page.from,
                    total: page.total,
                    dropped: page.dropped,
                }))
            }
            Request::GetWorldSnapshot(request) => {
                let mut snapshot = self.session(&request.session_id)?.snapshot();
                let events_total = snapshot.events.len();
                snapshot.events.truncate(limits.max_events_per_response);
                Response::GetWorldSnapshot(Box::new(WorldState {
                    session_id: request.session_id,
                    snapshot,
                    events_total,
                }))
            }
            Request::GetRoadSurface(request) => {
                let session = self.session(&request.session_id)?;
                let empty = SurfaceMesh::default();
                let mesh = session.surface().unwrap_or(&empty);
                let (from, total) = (request.from_patch as usize, mesh.patches.len());
                if from > 0 && from >= total {
                    return Err(ApiError::new(
                        ErrorCode::InvalidArgument,
                        format!("from_patch {from} is beyond the {total} patches"),
                    ));
                }
                let mut room = limits.max_surface_vertices_per_response;
                let patches: Vec<_> = mesh.patches[from..]
                    .iter()
                    .enumerate()
                    .take_while(|(index, patch)| {
                        // At least one, so that paging always advances.
                        let fits = *index == 0 || patch.vertices.len() <= room;
                        room = room.saturating_sub(patch.vertices.len());
                        fits
                    })
                    .map(|(_, patch)| patch.clone())
                    .collect();
                let next = from + patches.len();
                Response::GetRoadSurface(Box::new(RoadSurfacePage {
                    surface_version: SURFACE_VERSION,
                    patches_total: total,
                    vertices_total: mesh.vertex_count(),
                    triangles_total: mesh.triangle_count(),
                    ground_z: session.ground_height(),
                    from_patch: request.from_patch,
                    next_patch: (next < total).then_some(next as u32),
                    patches,
                    session_id: request.session_id,
                }))
            }
            Request::GetObstacles(request) => {
                let obstacles = self.session(&request.session_id)?.boxes().to_vec();
                Response::GetObstacles(Box::new(ObstacleList {
                    session_id: request.session_id,
                    obstacles,
                }))
            }
            Request::SaveRecording(request) => {
                let recording = self.session(&request.session_id)?.recording()?;
                Response::SaveRecording(Box::new(replay::save(
                    request,
                    recording,
                    &self.files,
                    &limits,
                )?))
            }
            Request::OpenReplay(request) => {
                if self.sessions.len() >= limits.max_sessions {
                    return Err(ApiError::limit("sessions", limits.max_sessions));
                }
                let (session, mut opened) =
                    replay::open(request.recording, &self.files, &self.maps, &limits)?;
                opened.session_id = self.keep(session);
                Response::OpenReplay(Box::new(opened))
            }
            Request::ReplayRecording(request) => Response::ReplayRecording(Box::new(replay::run(
                request.recording,
                &self.files,
                &self.maps,
                &limits,
                cancel,
            )?)),
            Request::ListMaps(_) => Response::ListMaps(Box::new(maps::list(&self.maps, &limits)?)),
            Request::GetMapPackage(request) => {
                Response::GetMapPackage(Box::new(maps::describe(&request.id, &self.maps, &limits)?))
            }
            Request::ValidateMapPackage(request) => Response::ValidateMapPackage(Box::new(
                maps::validate(&request.path, &self.files, &limits)?,
            )),
            Request::CreateMapPackage(request) => {
                Response::CreateMapPackage(Box::new(maps::create(request, &self.files, &limits)?))
            }
            Request::InstallMapPackage(request) => Response::InstallMapPackage(Box::new(
                maps::install(&request.path, &self.files, &self.maps, &limits)?,
            )),
            Request::ListVehicles(_) => Response::ListVehicles(Box::new(catalogue::vehicles()?)),
            Request::ListVehicleCatalogue(_) => {
                Response::ListVehicleCatalogue(Box::new(catalogue::catalogue()?))
            }
            Request::EnableTraffic(request) => {
                let demand = demand_config(&request, &self.files)?;
                let session = self.session(&request.session_id)?;
                session.enable_traffic(
                    request.seed,
                    request.vehicles,
                    (
                        request.near_radius,
                        request.far_radius,
                        request.wreck_seconds,
                    ),
                    demand,
                    &limits,
                )?;
                Response::EnableTraffic(Box::new(TrafficEnabled {
                    physics: traffic_physics(session.traffic()?),
                    demand: demand_state(session.traffic()?),
                    session_id: request.session_id,
                    seed: request.seed,
                    vehicles: request.vehicles,
                }))
            }
            Request::EnableSignals(request) => {
                let config = match request.mode {
                    SignalMode::Off => None,
                    SignalMode::Synthetic => {
                        let mut config = SignalConfig::new(request.seed);
                        if let Some(v) = request.green_seconds {
                            config.green_seconds = v;
                        }
                        if let Some(v) = request.amber_seconds {
                            config.amber_seconds = v;
                        }
                        if let Some(v) = request.all_red_seconds {
                            config.all_red_seconds = v;
                        }
                        config.junctions = request.junctions;
                        Some(config)
                    }
                };
                let session = self.session(&request.session_id)?;
                session.enable_signals(config.as_ref())?;
                let traffic = session.traffic()?;
                Response::EnableSignals(Box::new(SignalsEnabled {
                    session_id: request.session_id,
                    mode: request.mode,
                    timings: traffic.signal_settings().map(timings),
                    signals: traffic.signal_heads().len() as u32,
                }))
            }
            Request::GetSignals(request) => {
                let traffic = self.session(&request.session_id)?.traffic()?;
                Response::GetSignals(Box::new(SignalsState {
                    session_id: request.session_id,
                    tick: traffic.tick(),
                    timings: traffic.signal_settings().map(timings),
                    signals: signal_heads(traffic),
                }))
            }
            Request::GetTraffic(request) => {
                let traffic = self.session(&request.session_id)?.traffic()?;
                Response::GetTraffic(Box::new(TrafficState {
                    session_id: request.session_id,
                    tick: traffic.tick(),
                    seed: traffic.seed(),
                    vehicles: traffic
                        .vehicles()
                        .into_iter()
                        .map(|v| TrafficVehicleState {
                            id: v.id,
                            lane: v.lane,
                            junction: v.junction,
                            distance: v.distance,
                            pose: v.pose,
                            speed: v.speed,
                            acceleration: v.acceleration,
                            length: v.length,
                            width: v.width,
                            desired_speed: v.desired_speed,
                            status: match v.status {
                                VehicleStatus::Driving => TrafficVehicleStatus::Driving,
                                VehicleStatus::Wrecked => TrafficVehicleStatus::Wrecked,
                            },
                            physical: v.body,
                        })
                        .collect(),
                    signals: signal_heads(traffic),
                    physics: traffic_physics(traffic),
                    bodies: (traffic.body_count() + traffic.wreck_count()) as u32,
                    wrecks: traffic.wreck_count() as u32,
                    collisions: traffic
                        .collisions()
                        .iter()
                        .map(|c| TrafficCollisionState {
                            tick: c.tick,
                            traffic_id: c.traffic_id,
                            actor_id: EntityId(c.actor_id),
                            impulse: c.impulse,
                        })
                        .collect(),
                    collisions_total: traffic.collisions_total(),
                    demand: demand_state(traffic),
                    despawned: traffic.despawned(),
                    state_hash: format!("{:016x}", traffic.state_hash()),
                }))
            }
            Request::RunScenario(request) => Response::RunScenario(Box::new(scenario::run(
                request.scenario,
                request.events_from,
                &self.files,
                &self.maps,
                &limits,
                cancel,
            )?)),
        })
    }

    /// Stores a session under a new id.
    fn keep(&mut self, session: Session) -> String {
        self.sessions_created += 1;
        let session_id = format!("s-{}", self.sessions_created);
        self.sessions.insert(session_id.clone(), session);
        session_id
    }

    fn session(&mut self, session_id: &str) -> Result<&mut Session, ApiError> {
        self.sessions
            .get_mut(session_id)
            .ok_or_else(|| unknown_session(session_id))
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            api_version: API_VERSION,
            version: env!("CARGO_PKG_VERSION"),
            operations: OPERATIONS
                .iter()
                .map(|operation| OperationSummary {
                    name: operation.name,
                    summary: operation.summary,
                    mutates: operation.mutates,
                })
                .collect(),
            limits: self.limits,
            limitations: LIMITATIONS.to_vec(),
            file_access: match self.files {
                FileAccess::Disabled => "disabled",
                FileAccess::Root(_) => "root",
                FileAccess::Unrestricted => "unrestricted",
            },
        }
    }
}

fn unknown_session(session_id: &str) -> ApiError {
    ApiError::new(
        ErrorCode::UnknownSession,
        format!("unknown session `{session_id}`"),
    )
    .with_hint("create_world returns the session_id to use")
}

/// Largest profile file or inline profile the server reads, in bytes.
const MAX_PROFILE_BYTES: usize = 64 * 1024;

/// The clock and curve a request asks for: the built-in estimate unless a
/// profile is given inline or in a file.
fn demand_config(request: &EnableTraffic, files: &FileAccess) -> Result<DemandConfig, ApiError> {
    let spec = match (&request.profile, &request.profile_path) {
        (Some(_), Some(_)) => {
            return Err(ApiError::new(
                ErrorCode::InvalidArgument,
                "give either `profile` or `profile_path`, not both",
            ));
        }
        (Some(spec), None) => Some(spec.clone()),
        (None, Some(path)) => {
            let text = files.read(path, None, MAX_PROFILE_BYTES)?;
            Some(serde_json::from_str::<DemandProfileSpec>(&text).map_err(|error| {
                ApiError::new(
                    ErrorCode::InvalidArgument,
                    format!("{path} is not a demand profile: {error}"),
                )
                .with_hint("it needs `source`, `attribution` (unless `estimate`) and 24 `hourly` factors")
            })?)
        }
        (None, None) => None,
    };
    let profile = match spec {
        None => DemandProfile::estimate(),
        Some(spec) => DemandProfile::new(
            &spec.source,
            spec.attribution.as_deref(),
            &spec.hourly,
            spec.segment_weights.unwrap_or_default(),
        )?,
    };
    let mut config = DemandConfig::new(profile);
    if let Some(hour) = request.start_hour {
        config.start_hour = hour;
    }
    if let Some(scale) = request.time_scale {
        config.time_scale = scale;
    }
    Ok(config)
}

fn demand_state(traffic: &sim_traffic::Traffic) -> Option<TrafficDemandState> {
    let status = traffic.demand_status()?;
    Some(TrafficDemandState {
        hour: status.hour,
        demand_factor: status.factor,
        target_vehicles: status.target_vehicles as u32,
        profile_source: status.profile_source,
        profile_attribution: status.profile_attribution,
        segment_weights_source: status.segment_weights_source,
        time_scale: status.time_scale,
        removed_by_demand: status.removed,
    })
}

fn traffic_physics(traffic: &sim_traffic::Traffic) -> TrafficPhysics {
    let lod = traffic.lod().copied().unwrap_or_default();
    TrafficPhysics {
        near_radius: lod.near,
        far_radius: lod.far,
        wreck_seconds: lod.wreck_seconds,
        max_bodies: lod.max_bodies as u32,
        impulse_threshold: lod.impulse_threshold,
    }
}

fn plan_source(source: sim_traffic::PlanSource) -> crate::PlanSource {
    match source {
        sim_traffic::PlanSource::Synthetic => crate::PlanSource::Synthetic,
        sim_traffic::PlanSource::Map => crate::PlanSource::Map,
    }
}

fn timings(settings: sim_traffic::SignalSettings) -> SignalTimings {
    SignalTimings {
        seed: settings.seed,
        green_seconds: settings.green_seconds,
        amber_seconds: settings.amber_seconds,
        all_red_seconds: settings.all_red_seconds,
        cycle_seconds: settings.cycle_seconds,
        plan_source: plan_source(settings.plan_source),
    }
}

fn signal_heads(traffic: &sim_traffic::Traffic) -> Vec<SignalHeadState> {
    traffic
        .signal_heads()
        .into_iter()
        .map(|head| SignalHeadState {
            junction: head.junction,
            lane: head.lane,
            stop_line: head.stop_line,
            phase: head.phase,
            state: match head.state {
                sim_traffic::SignalState::Green => SignalColor::Green,
                sim_traffic::SignalState::Amber => SignalColor::Amber,
                sim_traffic::SignalState::Red => SignalColor::Red,
            },
            seconds_to_change: head.seconds_to_change,
            plan_source: plan_source(head.plan_source),
        })
        .collect()
}
