//! One world and the bookkeeping that enforces its limits. Interactive requests
//! and scenarios both go through here.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sim_assets::SpawnPoint;
use sim_core::{
    Command, CommandOutcome, EntityId, EntitySnapshot, Event, InputCommand, Pose, SurfaceMesh,
    Timestep, WorldConfig, WorldSnapshot,
};
use sim_map::LaneGraph;
use sim_physics::{BoxObstacle, Prop, PropDrive, Scene, Simulation, VehicleSpec};
use sim_replay::{Player, Recorder, Recording, RecordingLimits, Setup};
use sim_traffic::{
    BODY_MASS_KG, BodyContact, BodyDrive, BodyState, DemandConfig, ExternalActor, LodConfig,
    SignalConfig, Traffic, TrafficBody, TrafficConfig,
};

use crate::catalogue;
use crate::map::{self, LoadedMap};
use crate::{
    ApiError, ErrorCode, LanePoint, Limits, ObstacleKind, ObstacleView, ReplayState, SpawnAt,
};

/// The vehicle of a world that names none.
pub const DEFAULT_VEHICLE: &str = "sedan";

/// The specification of the default vehicle.
pub fn vehicle_spec() -> VehicleSpec {
    VehicleSpec::default()
}

/// The specification of a vehicle of the catalog. Presentation reads it to draw
/// a car of the size that is simulated.
pub fn vehicle(id: &str) -> Result<VehicleSpec, ApiError> {
    if let Some((_, spec)) = VehicleSpec::catalog()
        .into_iter()
        .find(|(name, _)| *name == id)
    {
        return Ok(spec);
    }
    catalogue::spec(id)?.ok_or_else(|| {
        ApiError::new(
            ErrorCode::InvalidArgument,
            format!("unknown vehicle `{id}`"),
        )
        .with_hint("list_vehicles lists them")
    })
}

pub(crate) struct Session {
    simulation: Simulation,
    map: Option<LaneGraph>,
    /// Of the map package, if the map came from one.
    spawn_points: Vec<SpawnPoint>,
    spec: VehicleSpec,
    /// Watches the world if it was created with `record`.
    recorder: Option<Recorder>,
    /// Drives the world if it is a replay.
    player: Option<Player>,
    /// The AI vehicles, once enabled. They are lane agents; only those near a
    /// managed vehicle (an actor of the physics world) get a body there, as a prop.
    traffic: Option<Traffic>,
    /// Every fixed box of the world, in the order of collision indices.
    boxes: Vec<ObstacleView>,
    /// The road surface of `map`, the same that physics collides with.
    surface: Option<Arc<SurfaceMesh>>,
    timestep: Timestep,
    /// Every living actor, with the ticks of its inputs not yet applied.
    actors: BTreeMap<EntityId, BTreeSet<u64>>,
    /// The most recent events, oldest first.
    history: VecDeque<Event>,
    /// Events dropped from the front of `history`.
    dropped: u64,
}

fn views(kind: ObstacleKind, shapes: Vec<BoxObstacle>, from: usize) -> Vec<ObstacleView> {
    shapes
        .into_iter()
        .zip(from as u32..)
        .map(|(shape, index)| ObstacleView { index, kind, shape })
        .collect()
}

pub(crate) fn recording_limits(limits: &Limits) -> RecordingLimits {
    RecordingLimits {
        max_bytes: limits.max_recording_bytes,
        max_ticks: limits.max_recording_ticks,
        max_commands: limits.max_recording_commands,
        max_actors: limits.max_actors_per_session,
        max_obstacles: limits.max_obstacles,
        max_actor_ticks: limits.max_recording_actor_ticks,
    }
}

pub(crate) struct Advance {
    pub completed: u32,
    pub stopped: Option<Stop>,
}

/// Why an advance ended before its last step.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    Cancelled,
    Deadline,
}

/// When the running request must give up, asked before every step.
pub(crate) struct Watch<'a> {
    cancel: &'a dyn Fn() -> bool,
    started: Instant,
    allowed: Duration,
}

impl<'a> Watch<'a> {
    pub fn start(cancel: &'a dyn Fn() -> bool, limits: &Limits) -> Self {
        Self {
            cancel,
            started: Instant::now(),
            allowed: Duration::from_millis(limits.max_request_millis),
        }
    }

    fn stop(&self) -> Option<Stop> {
        if (self.cancel)() {
            Some(Stop::Cancelled)
        } else if self.started.elapsed() >= self.allowed {
            Some(Stop::Deadline)
        } else {
            None
        }
    }
}

/// The events of one or more steps, listing at most a fixed number of them.
#[derive(Default)]
pub(crate) struct EventLog {
    /// Events passed over before listing starts.
    pub skip: usize,
    pub events: Vec<Event>,
    pub total: usize,
}

/// A part of the history of a session, addressed by the position of each event
/// since the session began.
pub(crate) struct EventPage {
    pub events: Vec<Event>,
    pub from: u64,
    pub total: u64,
    pub dropped: u64,
}

impl Session {
    pub fn new(
        seed: u64,
        timestep_seconds: Option<f64>,
        map: Option<LoadedMap>,
        spec: VehicleSpec,
        obstacles: Vec<BoxObstacle>,
        limits: &Limits,
    ) -> Result<Self, ApiError> {
        if obstacles.len() > limits.max_obstacles {
            return Err(ApiError::limit("obstacles", limits.max_obstacles));
        }
        let timestep = match timestep_seconds {
            Some(seconds) => Timestep::from_seconds(seconds)?,
            None => Timestep::default(),
        };
        // The request's own come first, so that their indices do not depend on
        // what a map holds.
        let mut boxes = views(ObstacleKind::Request, obstacles, 0);
        let (map, spawn_points) = match map {
            Some(loaded) => {
                boxes.extend(views(ObstacleKind::Barrier, loaded.barriers, boxes.len()));
                boxes.extend(views(ObstacleKind::Obstacle, loaded.obstacles, boxes.len()));
                (Some(loaded.graph), loaded.spawn_points)
            }
            None => (None, Vec::new()),
        };
        let config = WorldConfig { seed, timestep };
        let surface = map
            .as_ref()
            .map(|graph| map::surface(graph, limits))
            .transpose()?
            .map(|surface| Arc::new(surface.mesh));
        let scene = Scene {
            obstacles: boxes.iter().map(|b| b.shape).collect(),
            surface: surface.clone(),
        };
        Ok(Self {
            simulation: Simulation::new(config, spec, &scene)?,
            map,
            spawn_points,
            spec,
            recorder: None,
            player: None,
            traffic: None,
            boxes,
            surface,
            timestep,
            actors: BTreeMap::new(),
            history: VecDeque::new(),
            dropped: 0,
        })
    }

    /// Records the world from now on, which must be its first tick.
    pub fn record(&mut self, setup: Setup, limits: &Limits) {
        self.recorder = Some(Recorder::new(setup, recording_limits(limits)));
    }

    pub fn recording(&self) -> Result<Recording, ApiError> {
        let recorder = self.recorder.as_ref().ok_or_else(|| {
            ApiError::new(ErrorCode::InvalidArgument, "the world is not recorded")
                .with_hint("create_world with record set to true")
        })?;
        Ok(recorder.finish(&self.snapshot())?)
    }

    /// Puts `vehicles` AI vehicles on the lanes of the map, replacing any
    /// traffic the world had.
    pub fn enable_traffic(
        &mut self,
        seed: u64,
        vehicles: u32,
        radii: (Option<f64>, Option<f64>, Option<f64>),
        demand: DemandConfig,
        limits: &Limits,
    ) -> Result<(), ApiError> {
        self.refuse_replay()?;
        if self.recorder.is_some() {
            return Err(ApiError::new(
                ErrorCode::InvalidArgument,
                "traffic is not part of a recording, and the world is recorded",
            )
            .with_hint("create the world without record to use traffic"));
        }
        let graph = self.map.as_ref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::UnknownLane,
                "the world has no map to put traffic on",
            )
            .with_hint("create the world with a map")
        })?;
        let wanted = vehicles as usize;
        if wanted == 0 {
            return Err(ApiError::new(
                ErrorCode::InvalidArgument,
                "vehicles must be at least 1",
            ));
        }
        if wanted > limits.max_traffic_vehicles {
            return Err(ApiError::limit(
                "traffic vehicles",
                limits.max_traffic_vehicles,
            ));
        }
        let config = TrafficConfig {
            seed,
            vehicles: wanted,
            timestep_seconds: self.timestep.seconds(),
        };
        let defaults = LodConfig::default();
        let lod = LodConfig {
            near: radii.0.unwrap_or(defaults.near),
            far: radii.1.unwrap_or(defaults.far),
            wreck_seconds: radii.2.unwrap_or(defaults.wreck_seconds),
            max_bodies: limits.max_traffic_bodies,
            max_history: limits.max_traffic_collisions,
            ..defaults
        };
        let mut traffic = Traffic::with_demand(graph, config, demand)?;
        traffic.enable_lod(lod)?;
        self.traffic = Some(traffic);
        // The bodies of earlier traffic are removed by the next step.
        Ok(())
    }

    /// Puts signals on the junctions of the traffic, or takes them away with
    /// `config` `None`. They live in the traffic, so that comes first.
    pub fn enable_signals(&mut self, config: Option<&SignalConfig>) -> Result<(), ApiError> {
        self.refuse_replay()?;
        if self.recorder.is_some() {
            return Err(ApiError::new(
                ErrorCode::InvalidArgument,
                "signals are not part of a recording, and the world is recorded",
            )
            .with_hint("create the world without record to use signals"));
        }
        let traffic = self.traffic.as_mut().ok_or_else(|| {
            ApiError::new(ErrorCode::InvalidArgument, "the world has no traffic")
                .with_hint("enable_traffic first: signals act on its vehicles")
        })?;
        match config {
            Some(config) => traffic.enable_signals(config)?,
            None => traffic.disable_signals(),
        }
        Ok(())
    }

    pub fn traffic(&self) -> Result<&Traffic, ApiError> {
        self.traffic.as_ref().ok_or_else(|| {
            ApiError::new(ErrorCode::InvalidArgument, "the world has no traffic")
                .with_hint("enable_traffic adds it")
        })
    }

    /// The actors of the physics world, as the traffic sees them: managed
    /// vehicles, whoever drives them.
    fn managed_actors(&self) -> Vec<ExternalActor> {
        let [half_length, half_width, _] = self.spec.chassis_half_extents;
        self.simulation
            .snapshot()
            .entities
            .iter()
            .map(|entity| ExternalActor {
                x: entity.pose.x,
                y: entity.pose.y,
                yaw: entity.pose.yaw,
                speed: entity.velocity.linear[0].hypot(entity.velocity.linear[1]),
                length: 2.0 * half_length,
                width: 2.0 * half_width,
            })
            .collect()
    }

    /// Before a physics step: gives the traffic near managed vehicles its
    /// bodies, each moving to where its agent will be at the end of the step.
    fn place_traffic_bodies(&mut self) {
        if self.traffic.as_ref().is_none_or(|t| t.lod().is_none()) {
            return;
        }
        let managed = self.managed_actors();
        let Some(traffic) = &mut self.traffic else {
            return;
        };
        let props: Vec<Prop> = traffic.body_targets(&managed).iter().map(prop_of).collect();
        // The counts, sizes and poses are valid by construction: the cap of the
        // limits is held to the physics maximum when traffic is enabled.
        let placed = self.simulation.set_props(&props);
        debug_assert!(placed.is_ok(), "{placed:?}");
    }

    /// After a physics step: hands the traffic the contacts of managed vehicles
    /// with its bodies and where the free ones now are.
    fn take_traffic_contacts(&mut self) {
        let Some(traffic) = &mut self.traffic else {
            return;
        };
        if traffic.lod().is_none() {
            return;
        }
        let contacts: Vec<BodyContact> = self
            .simulation
            .prop_contacts()
            .iter()
            .map(|c| BodyContact {
                body_id: c.prop_id,
                actor_id: c.actor_id.0,
                impulse: c.impulse,
            })
            .collect();
        let states: Vec<BodyState> = self
            .simulation
            .prop_states()
            .iter()
            .map(|s| BodyState {
                id: s.id,
                x: s.position[0],
                y: s.position[1],
                z: s.position[2],
                yaw: s.yaw,
                vx: s.velocity[0],
                vy: s.velocity[1],
            })
            .collect();
        traffic.apply_bodies(&contacts, &states);
    }

    /// Moves the AI vehicles one step, seeing the actors as they now are.
    fn step_traffic(&mut self) {
        if self.traffic.is_none() {
            return;
        }
        let actors = self.managed_actors();
        if let Some(traffic) = &mut self.traffic {
            traffic.step(&actors);
        }
    }

    /// Hands a new world over to a recording.
    pub fn play(&mut self, recording: Recording, limits: &Limits) {
        let max_actors = limits.max_actors_per_session;
        self.player = Some(Player::start(recording, &mut self.simulation, max_actors));
        self.sync_actors();
    }

    pub fn replay_state(&self) -> Option<ReplayState> {
        let player = self.player.as_ref()?;
        Some(ReplayState {
            ticks: player.recording().ticks,
            finished: player.finished(&self.simulation),
            checkpoints_checked: player.checkpoints_checked(),
            divergence: player.divergence().cloned(),
        })
    }

    pub fn player(&mut self) -> Option<(&mut Player, &Simulation)> {
        self.player
            .as_mut()
            .map(|player| (player, &self.simulation))
    }

    fn sync_actors(&mut self) {
        self.actors = self
            .simulation
            .snapshot()
            .entities
            .iter()
            .map(|entity| (entity.id, BTreeSet::new()))
            .collect();
    }

    /// A replay takes its commands from the recording only.
    fn refuse_replay(&self) -> Result<(), ApiError> {
        match self.player {
            Some(_) => Err(ApiError::new(
                ErrorCode::InvalidArgument,
                "the session is a replay: only advance_simulation drives it",
            )),
            None => Ok(()),
        }
    }

    pub fn map(&self) -> Option<&LaneGraph> {
        self.map.as_ref()
    }

    pub fn surface(&self) -> Option<&SurfaceMesh> {
        self.surface.as_deref()
    }

    pub fn boxes(&self) -> &[ObstacleView] {
        &self.boxes
    }

    pub fn ground_height(&self) -> f64 {
        self.simulation.ground_height()
    }

    pub fn timestep_seconds(&self) -> f64 {
        self.timestep.seconds()
    }

    pub fn tick(&self) -> u64 {
        self.simulation.tick()
    }

    pub fn snapshot(&self) -> WorldSnapshot {
        self.simulation.snapshot()
    }

    pub fn spawn(&mut self, at: &SpawnAt, limits: &Limits) -> Result<(EntityId, Pose), ApiError> {
        self.refuse_replay()?;
        if self.actors.len() >= limits.max_actors_per_session {
            return Err(ApiError::limit("actors", limits.max_actors_per_session));
        }
        let pose = match at {
            SpawnAt::Pose(p) => match p.z {
                Some(z) => Pose {
                    x: p.x,
                    y: p.y,
                    z,
                    yaw: p.yaw,
                },
                None => self.simulation.resting_pose(p.x, p.y, p.yaw, None),
            },
            SpawnAt::Lane(point) => self.on_lane(point)?,
            SpawnAt::SpawnPoint(name) => {
                let point = self
                    .spawn_points
                    .iter()
                    .find(|point| point.name == *name)
                    .ok_or_else(|| {
                        ApiError::new(
                            ErrorCode::InvalidArgument,
                            format!("the world's map has no spawn point `{name}`"),
                        )
                        .with_hint("only map packages have spawn points; see get_map_package")
                    })?;
                self.on_lane(&LanePoint {
                    road: point.road.clone(),
                    section: point.section,
                    lane: point.lane,
                    s: Some(point.s),
                })?
            }
        };
        match self.simulation.apply(Command::Spawn { pose })? {
            CommandOutcome::Spawned { actor_id } => {
                self.actors.insert(actor_id, BTreeSet::new());
                if let Some(recorder) = &mut self.recorder {
                    recorder.spawned(actor_id, pose);
                }
                Ok((actor_id, pose))
            }
            other => Err(ApiError::new(
                ErrorCode::Internal,
                format!("unexpected outcome of a spawn: {other:?}"),
            )),
        }
    }

    /// Standing on the road of a lane.
    fn on_lane(&self, point: &LanePoint) -> Result<Pose, ApiError> {
        let on = map::lane_pose(self.map.as_ref(), point, &self.spec)?;
        Ok(self.simulation.resting_pose(on.x, on.y, on.yaw, Some(on.z)))
    }

    pub fn destroy(&mut self, actor_id: EntityId) -> Result<(), ApiError> {
        self.refuse_replay()?;
        self.simulation.apply(Command::Destroy { actor_id })?;
        self.actors.remove(&actor_id);
        if let Some(recorder) = &mut self.recorder {
            recorder.destroyed(actor_id);
        }
        Ok(())
    }

    pub fn control(&mut self, input: InputCommand, limits: &Limits) -> Result<(), ApiError> {
        self.refuse_replay()?;
        let limit = limits.max_queued_inputs_per_actor;
        let full = self
            .actors
            .get(&input.actor_id)
            .is_some_and(|queued| queued.len() >= limit && !queued.contains(&input.tick));
        if full {
            return Err(ApiError::limit("queued inputs per actor", limit));
        }
        self.simulation.apply(Command::Input(input))?;
        if let Some(queued) = self.actors.get_mut(&input.actor_id) {
            queued.insert(input.tick);
        }
        Ok(())
    }

    pub fn actor(&self, actor_id: EntityId) -> Result<(EntitySnapshot, usize), ApiError> {
        let unknown = || ApiError::from(sim_core::SimError::UnknownEntity(actor_id));
        let queued = self.actors.get(&actor_id).ok_or_else(unknown)?.len();
        let entity = self
            .snapshot()
            .entities
            .into_iter()
            .find(|e| e.id == actor_id);
        Ok((entity.ok_or_else(unknown)?, queued))
    }

    /// Up to `limit` events starting at position `from`, or at the oldest one
    /// still held.
    pub fn events(&self, from: u64, limit: usize) -> EventPage {
        let total = self.dropped + self.history.len() as u64;
        let from = from.clamp(self.dropped, total);
        let skip = (from - self.dropped) as usize;
        EventPage {
            events: self
                .history
                .iter()
                .skip(skip)
                .take(limit)
                .copied()
                .collect(),
            from,
            total,
            dropped: self.dropped,
        }
    }

    /// Steps up to `ticks` times, asking `watch` before each step.
    pub fn advance(
        &mut self,
        ticks: u32,
        watch: &Watch,
        log: &mut EventLog,
        limits: &Limits,
    ) -> Advance {
        let mut completed = 0;
        let mut stopped = None;
        while completed < ticks {
            if let Some(player) = &mut self.player
                && player.finished(&self.simulation)
            {
                player.conclude(&self.simulation);
                break;
            }
            stopped = watch.stop();
            if stopped.is_some() {
                break;
            }
            let events = match &mut self.player {
                Some(player) => player.step(&mut self.simulation),
                None => {
                    self.place_traffic_bodies();
                    let events = self.simulation.step();
                    self.take_traffic_contacts();
                    events
                }
            };
            if let Some(recorder) = &mut self.recorder {
                recorder.stepped(&self.simulation.snapshot());
            }
            self.step_traffic();
            let skipped = log.skip.saturating_sub(log.total).min(events.len());
            log.total += events.len();
            let room = limits.max_events_per_response - log.events.len();
            log.events
                .extend(events.iter().skip(skipped).take(room).copied());
            self.history.extend(events);
            let excess = self
                .history
                .len()
                .saturating_sub(limits.max_retained_events);
            self.history.drain(..excess);
            self.dropped += excess as u64;
            completed += 1;
        }
        if self.player.is_some() {
            self.sync_actors();
        }
        let now = self.simulation.tick();
        for queued in self.actors.values_mut() {
            *queued = queued.split_off(&now);
        }
        Advance { completed, stopped }
    }
}

/// The prop that stands for the body of a traffic vehicle: a box on the road.
fn prop_of(body: &TrafficBody) -> Prop {
    let drive = match body.drive {
        BodyDrive::Follow { x, y, z, yaw } => PropDrive::Kinematic {
            position: [x, y, z],
            yaw,
        },
        BodyDrive::Wreck => PropDrive::Free,
    };
    Prop {
        id: body.id,
        half_extents: body.half_extents,
        mass_kg: BODY_MASS_KG,
        drive,
    }
}
