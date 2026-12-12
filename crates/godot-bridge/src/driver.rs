//! Drives one world through `sim-api` on behalf of a render loop. Engine-free,
//! so that all of it is tested without Godot.
//!
//! It holds no simulation rules: it sends requests, keeps the last two snapshots
//! and decides how many fixed ticks the elapsed render time pays for.

use serde_json::{Value, json};
use sim_api::{
    AdvanceSimulation, Api, ControlVehicle, DEFAULT_VEHICLE, EnableSignals, EnableTraffic,
    EntityId, Event, FileAccess, GetRoadSurface, Limits, MapSource, MapStore, NoArguments,
    ObstacleKind, ObstacleView, PackageFile, RecordingSource, RecordingStore, ReplayRequest,
    ReplayState, Request, Response, SaveRecording, SessionRef, SignalColor, SignalMode,
    SurfacePatch, VehicleSpec, WorldSnapshot, vehicle,
};

use crate::frame::sim_to_godot;
use crate::interpolate::blend;

/// Most ticks one render frame may request. Time beyond it is dropped, so that a
/// stall slows the game down instead of making every following frame slower.
pub const MAX_TICKS_PER_FRAME: u32 = 8;

/// The driver's controls, with the meaning of `control_vehicle`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Controls {
    pub throttle: f64,
    pub brake: f64,
    pub steer: f64,
    pub gear: i8,
}

/// A fixed box to draw, in the Godot frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnBox {
    pub position: [f64; 3],
    /// Full edge lengths along Godot's local axes.
    pub size: [f64; 3],
    /// Quaternion `[x, y, z, w]`.
    pub rotation: [f64; 4],
    /// A guard rail rather than another obstacle.
    pub barrier: bool,
}

/// The road triangles of one surface kind, in the Godot frame.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnSurface {
    /// The name of the kind in the application contract.
    pub kind: String,
    /// Three per triangle, wound as Godot draws a front face.
    pub vertices: Vec<[f64; 3]>,
    /// One per vertex.
    pub normals: Vec<[f64; 3]>,
}

/// A map the menu can offer.
#[derive(Debug, Clone, PartialEq)]
pub struct MapChoice {
    pub id: String,
    pub included: bool,
    pub spawn_points: Vec<String>,
    /// Why it cannot be used.
    pub error: Option<String>,
}

/// What the player can choose from.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    pub maps: Vec<MapChoice>,
    /// The drivable vehicles of `list_vehicles`, in the core's order: the
    /// hand-picked ones (the default first), then the catalogue rows.
    pub vehicles: Vec<VehicleChoice>,
}

/// One vehicle the player can pick.
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleChoice {
    pub id: String,
    /// The generic name of a catalogue row; empty for a hand-picked vehicle,
    /// which the presentation names itself.
    pub name: String,
    /// The catalogue class (`car`, `suv`, ...); empty for a hand-picked vehicle.
    pub class: String,
    /// Length, width and height of the chassis box, in metres.
    pub size: [f64; 3],
    pub mass_kg: f64,
}

/// The vehicles of `list_vehicles` (drivable ones only; the catalogue id of a
/// row is never shown, only its generic name and class). The hand-picked
/// vehicles stay first, in the core's order; the catalogue rows follow grouped
/// by class (the order of the class enum), keeping the core's order inside one.
fn vehicle_choices(listed: &[sim_api::VehicleInfo]) -> Vec<VehicleChoice> {
    let mut rows: Vec<_> = listed
        .iter()
        .map(|vehicle| {
            let row = vehicle.catalogue.as_ref();
            let class = row.map(|row| row.class);
            let choice = VehicleChoice {
                id: vehicle.id.clone(),
                name: row.map(|row| row.name.clone()).unwrap_or_default(),
                class: class
                    .and_then(|class| serde_json::to_value(class).ok())
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default(),
                size: vehicle.spec.chassis_half_extents.map(|half| 2.0 * half),
                mass_kg: vehicle.spec.mass_kg,
            };
            (class, choice)
        })
        .collect();
    rows.sort_by_key(|(class, _)| *class);
    rows.into_iter().map(|(_, choice)| choice).collect()
}

/// What does not change while a world runs, in the Godot frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    /// The road surface that physics collides with; empty without a map.
    pub road: Vec<DrawnSurface>,
    /// Height of the flat ground of the simulation.
    pub ground_height: f64,
    pub obstacles: Vec<DrawnBox>,
    pub chassis_size: [f64; 3],
    /// Resting wheel centres relative to the chassis: two front, then two rear.
    pub wheel_positions: [[f64; 3]; 4],
    pub wheel_radius: f64,
}

/// One actor to draw, in the Godot frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnActor {
    pub id: u64,
    pub position: [f64; 3],
    /// Quaternion `[x, y, z, w]` of a model facing +X.
    pub rotation: [f64; 4],
    /// Horizontal speed in m/s.
    pub speed: f64,
    /// Front wheel angle about +Y in radians.
    pub steer_angle: f64,
}

/// Everything one render frame needs, in one batch.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub tick: u64,
    pub player_id: u64,
    /// Collisions of the player since the world started.
    pub collisions: u64,
    pub actors: Vec<DrawnActor>,
    /// Only while a recording is being watched.
    pub replay: Option<ReplayProgress>,
}

/// How the replay on screen stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayProgress {
    /// Length of the recording.
    pub ticks: u64,
    pub finished: bool,
    /// Tick of the first difference from the recording.
    pub divergence: Option<u64>,
}

/// A recording written to the data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRecording {
    pub name: String,
    pub path: String,
    pub ticks: u64,
    /// The drive went on after the recording reached its limit.
    pub truncated: bool,
}

/// The signals of a world as they stand, in the Godot frame. They do not move,
/// so they are sent once, when traffic is enabled.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnSignals {
    pub junctions: Vec<String>,
    /// Where each stop line is: the road height at the end of the lane.
    pub positions: Vec<[f64; 3]>,
    /// Rotation about +Y that turns a model facing +X to the traffic heading.
    pub yaws: Vec<f64>,
}

/// What `enable_traffic` set up.
#[derive(Debug, Clone, PartialEq)]
pub struct TrafficSetup {
    pub vehicles: u32,
    /// The most vehicles the core accepts.
    pub max_vehicles: u32,
    pub signals: DrawnSignals,
    /// Where the signal plans come from, as the core reports it.
    pub plan_source: String,
}

/// The traffic of one tick, as parallel arrays ordered by vehicle id.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrafficFrame {
    pub tick: u64,
    pub ids: Vec<u64>,
    /// Centre of the vehicle on the road, in the Godot frame.
    pub positions: Vec<[f64; 3]>,
    /// Rotation about +Y of a model facing +X (the heading).
    pub yaws: Vec<f64>,
    pub speeds: Vec<f64>,
    pub lengths: Vec<f64>,
    pub widths: Vec<f64>,
    /// 0 green, 1 amber, 2 red, in the order of [`DrawnSignals`].
    pub signal_states: Vec<u8>,
    /// Vehicles that reached a dead end and were replaced.
    pub despawned: u64,
    /// Hour of the simulated day, in `[0, 24)`.
    pub hour: f64,
    /// Fraction of the peak demand wanted at `hour`.
    pub demand_factor: f64,
    /// Vehicles the demand asks for now.
    pub target_vehicles: u32,
    /// Where the demand curve comes from, as the core reports it: `estimate`
    /// for the built-in generic curve.
    pub profile_source: String,
}

type Scenery = (Vec<DrawnSurface>, f64, Vec<ObstacleView>);

pub struct Driver {
    api: Api,
    maps: MapStore,
    recordings: RecordingStore,
    world: Option<World>,
}

/// The running world as the render loop sees it.
struct World {
    session_id: String,
    player: EntityId,
    /// Of the chosen vehicle.
    spec: VehicleSpec,
    /// Render time not yet turned into ticks, in seconds.
    pending: f64,
    /// The snapshots one tick apart that frames are drawn between.
    previous: WorldSnapshot,
    current: WorldSnapshot,
    collisions: u64,
    /// Set when a recording drives the world instead of the player.
    replay: Option<ReplayProgress>,
    /// Set once traffic is enabled: how many signals it has and the last read.
    traffic: Option<TrafficRead>,
}

struct TrafficRead {
    signals: usize,
    /// The world tick of `frame`.
    tick: u64,
    frame: Option<TrafficFrame>,
    /// `collisions_total` of the traffic already added to the player's count.
    hits_seen: u64,
}

impl Driver {
    pub fn new(files: FileAccess) -> Self {
        let maps = MapStore::from_environment();
        Self {
            api: Api::new(Limits::default(), files).with_map_store(maps.clone()),
            maps,
            recordings: RecordingStore::from_environment(),
            world: None,
        }
    }

    /// Replaces where map packages are installed.
    #[must_use]
    pub fn with_map_store(mut self, maps: MapStore) -> Self {
        self.api = self.api.with_map_store(maps.clone());
        self.maps = maps;
        self
    }

    /// Replaces where recordings are kept.
    #[must_use]
    pub fn with_recording_store(mut self, recordings: RecordingStore) -> Self {
        self.recordings = recordings;
        self
    }

    /// Writes the drive so far as a new recording.
    pub fn save_recording(&mut self) -> Result<SavedRecording, String> {
        let session_id = self
            .world
            .as_ref()
            .ok_or_else(not_started)?
            .session_id
            .clone();
        let request = Request::SaveRecording(SaveRecording {
            session_id,
            path: None,
        });
        let Response::SaveRecording(saved) = self.execute(request)? else {
            return Err(unexpected());
        };
        let recording = saved.recording.ok_or_else(unexpected)?;
        let path = self
            .recordings
            .save(&recording, &Limits::default())
            .map_err(|error| error.to_string())?;
        Ok(SavedRecording {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
            ticks: saved.ticks,
            truncated: saved.truncated,
        })
    }

    /// The saved recordings, newest first.
    pub fn recordings(&self) -> Result<Vec<String>, String> {
        self.recordings.list().map_err(|error| error.to_string())
    }

    /// Replaces the running world with a saved recording to watch.
    pub fn replay(&mut self, name: &str) -> Result<Stage, String> {
        let recording = self
            .recordings
            .load(name, &Limits::default())
            .map_err(|error| error.to_string())?;
        self.stop()?;
        let request = Request::OpenReplay(ReplayRequest {
            recording: RecordingSource::Inline(Box::new(recording)),
        });
        let Response::OpenReplay(opened) = self.execute(request)? else {
            return Err(unexpected());
        };
        let spec = vehicle(&opened.vehicle).map_err(|error| error.to_string())?;
        let progress = ReplayProgress {
            ticks: opened.ticks,
            finished: false,
            divergence: None,
        };
        self.enter(opened.session_id, spec, Some(progress), |driver, id| {
            let snapshot = driver.read(id)?;
            // The camera follows the oldest vehicle.
            let player = snapshot.entities.first().map_or(EntityId(1), |e| e.id);
            Ok((player, snapshot))
        })
    }

    pub fn catalog(&mut self) -> Result<Catalog, String> {
        let Response::ListMaps(list) = self.execute(Request::ListMaps(NoArguments {}))? else {
            return Err(unexpected());
        };
        let Response::ListVehicles(vehicles) =
            self.execute(Request::ListVehicles(NoArguments {}))?
        else {
            return Err(unexpected());
        };
        Ok(Catalog {
            maps: list
                .maps
                .into_iter()
                .map(|map| MapChoice {
                    id: map.id,
                    included: map.included,
                    spawn_points: map.spawn_points,
                    error: map.error,
                })
                .collect(),
            vehicles: vehicle_choices(&vehicles.vehicles),
        })
    }

    /// Installs a package file that the player picked, and returns its id. The
    /// choice is the user's own, so this one request may name any file; other
    /// requests keep the file access of the driver.
    pub fn install_map(&mut self, path: &str) -> Result<String, String> {
        let mut api =
            Api::new(Limits::default(), FileAccess::Unrestricted).with_map_store(self.maps.clone());
        let request = Request::InstallMapPackage(PackageFile {
            path: path.to_string(),
        });
        match api.execute(request).map_err(|error| error.to_string())? {
            Response::InstallMapPackage(installed) => Ok(installed.id),
            _ => Err(unexpected()),
        }
    }

    /// Ends the running world, if any.
    pub fn stop(&mut self) -> Result<(), String> {
        match self.world.take() {
            Some(world) => self.destroy(world.session_id),
            None => Ok(()),
        }
    }

    /// Answers one JSON request exactly as `simctl session` does.
    pub fn request(&mut self, line: &str) -> String {
        let reply = self.api.handle_line(line);
        serde_json::to_string(&reply).expect("a reply always serializes")
    }

    /// Replaces the running world. `world` holds the arguments of
    /// `create_world` plus a `spawn` member with the `at` of the player.
    pub fn start(&mut self, world: &str) -> Result<Stage, String> {
        let mut arguments: Value =
            serde_json::from_str(world).map_err(|error| format!("not valid JSON: {error}"))?;
        let spawn = arguments
            .as_object_mut()
            .and_then(|object| object.remove("spawn"))
            .ok_or("a world needs a `spawn` member")?;
        // Traffic is not part of a recording, so a world that will have traffic
        // is created with `"recording": false`.
        let recording = arguments
            .as_object_mut()
            .and_then(|object| object.remove("recording"))
            .map_or(Ok(true), |value| {
                value.as_bool().ok_or("`recording` must be true or false")
            })?;
        let Request::CreateWorld(mut create) = parse("create_world", arguments)? else {
            return Err(unexpected());
        };
        let spec = vehicle(create.vehicle.as_deref().unwrap_or(DEFAULT_VEHICLE))
            .map_err(|error| error.to_string())?;

        // Every drive is recorded, so that it can be saved at any moment.
        create.record = recording && matches!(create.map, None | Some(MapSource::Package(_)));

        self.stop()?;
        let Response::CreateWorld(created) = self.execute(Request::CreateWorld(create))? else {
            return Err(unexpected());
        };
        self.enter(created.session_id, spec, None, |driver, id| {
            driver.populate(id, spawn)
        })
    }

    /// Makes a new session the running world, or destroys it if that fails.
    fn enter(
        &mut self,
        session_id: String,
        spec: VehicleSpec,
        replay: Option<ReplayProgress>,
        populate: impl FnOnce(&mut Self, &str) -> Result<(EntityId, WorldSnapshot), String>,
    ) -> Result<Stage, String> {
        let prepared = self.scenery(&session_id).and_then(|scenery| {
            let populated = populate(self, &session_id)?;
            Ok((scenery, populated))
        });
        match prepared {
            Ok(((road, ground_height, obstacles), (player, snapshot))) => {
                self.world = Some(World {
                    session_id,
                    player,
                    spec,
                    pending: 0.0,
                    previous: snapshot.clone(),
                    current: snapshot,
                    collisions: 0,
                    replay,
                    traffic: None,
                });
                Ok(stage(&spec, &obstacles, road, ground_height))
            }
            Err(error) => {
                self.destroy(session_id)?;
                Err(error)
            }
        }
    }

    /// Holds `controls`, steps as many ticks as `delta` seconds of render time
    /// pay for, and returns what to draw.
    pub fn frame(&mut self, delta: f64, controls: Controls) -> Result<Frame, String> {
        let mut world = self.world.take().ok_or_else(not_started)?;
        let outcome = self.run(&mut world, delta, controls);
        let drawn = draw(&world);
        self.world = Some(world);
        outcome.map(|()| drawn)
    }

    /// Fills the lanes of the map with `vehicles` AI vehicles, and puts the
    /// synthetic signals on its junctions when `signals` is set. Everything is
    /// decided by the core, which refuses recorded and replayed worlds.
    pub fn enable_traffic(
        &mut self,
        seed: u64,
        vehicles: u32,
        signals: bool,
    ) -> Result<TrafficSetup, String> {
        let session_id = self
            .world
            .as_ref()
            .ok_or_else(not_started)?
            .session_id
            .clone();
        let request = Request::EnableTraffic(EnableTraffic {
            session_id: session_id.clone(),
            seed,
            vehicles,
            near_radius: None,
            far_radius: None,
            wreck_seconds: None,
            start_hour: None,
            time_scale: None,
            profile: None,
            profile_path: None,
        });
        let Response::EnableTraffic(enabled) = self.execute(request)? else {
            return Err(unexpected());
        };
        let mut setup = TrafficSetup {
            vehicles: enabled.vehicles,
            max_vehicles: u32::try_from(Limits::default().max_traffic_vehicles).unwrap_or(u32::MAX),
            signals: DrawnSignals {
                junctions: Vec::new(),
                positions: Vec::new(),
                yaws: Vec::new(),
            },
            plan_source: "none".into(),
        };
        if signals {
            let request = Request::EnableSignals(EnableSignals {
                session_id: session_id.clone(),
                mode: SignalMode::Synthetic,
                seed,
                green_seconds: None,
                amber_seconds: None,
                all_red_seconds: None,
                junctions: None,
            });
            let Response::EnableSignals(_) = self.execute(request)? else {
                return Err(unexpected());
            };
            let heads = self.read_traffic(&session_id)?.signals;
            setup.plan_source = "synthetic".into();
            for head in &heads {
                let line = &head.stop_line;
                setup.signals.junctions.push(head.junction.clone());
                setup
                    .signals
                    .positions
                    .push(sim_to_godot([line.x, line.y, line.z]));
                setup.signals.yaws.push(line.yaw);
            }
        }
        let world = self.world.as_mut().ok_or_else(not_started)?;
        world.traffic = Some(TrafficRead {
            signals: setup.signals.positions.len(),
            tick: 0,
            frame: None,
            hits_seen: 0,
        });
        Ok(setup)
    }

    /// The AI vehicles and the signal colours now, read once per tick.
    pub fn traffic(&mut self) -> Result<TrafficFrame, String> {
        let world = self.world.as_ref().ok_or_else(not_started)?;
        let tick = world.current.tick;
        let session_id = world.session_id.clone();
        let Some(read) = &world.traffic else {
            return Err("the world has no traffic; call enable_traffic first".into());
        };
        if let Some(frame) = read.frame.as_ref().filter(|_| read.tick == tick) {
            return Ok(frame.clone());
        }
        let signals = read.signals;
        let state = self.read_traffic(&session_id)?;
        if state.signals.len() != signals {
            return Err(format!(
                "the core now reports {} signals, not {signals}",
                state.signals.len()
            ));
        }
        // Hits on traffic are not core events: count the player's here.
        if let Some(world) = self.world.as_mut() {
            let player = world.player.0;
            if let Some(read) = world.traffic.as_mut() {
                let new = state.collisions_total.saturating_sub(read.hits_seen);
                read.hits_seen = state.collisions_total;
                let skip = state
                    .collisions
                    .len()
                    .saturating_sub(usize::try_from(new).unwrap_or(usize::MAX));
                let mine = state
                    .collisions
                    .iter()
                    .skip(skip)
                    .filter(|hit| hit.actor_id.0 == player)
                    .count() as u64;
                world.collisions += mine;
            }
        }
        let mut frame = TrafficFrame {
            tick,
            despawned: state.despawned,
            ..TrafficFrame::default()
        };
        if let Some(demand) = &state.demand {
            frame.hour = demand.hour;
            frame.demand_factor = demand.demand_factor;
            frame.target_vehicles = demand.target_vehicles;
            frame.profile_source = demand.profile_source.clone();
        }
        for vehicle in &state.vehicles {
            frame.ids.push(vehicle.id);
            frame.positions.push(sim_to_godot([
                vehicle.pose.x,
                vehicle.pose.y,
                vehicle.pose.z,
            ]));
            frame.yaws.push(vehicle.pose.yaw);
            frame.speeds.push(vehicle.speed);
            frame.lengths.push(vehicle.length);
            frame.widths.push(vehicle.width);
        }
        frame.signal_states = state
            .signals
            .iter()
            .map(|head| match head.state {
                SignalColor::Green => 0,
                SignalColor::Amber => 1,
                SignalColor::Red => 2,
            })
            .collect();
        if let Some(read) = self.world.as_mut().and_then(|w| w.traffic.as_mut()) {
            read.tick = tick;
            read.frame = Some(frame.clone());
        }
        Ok(frame)
    }

    fn read_traffic(&mut self, session_id: &str) -> Result<sim_api::TrafficState, String> {
        let request = Request::GetTraffic(SessionRef {
            session_id: session_id.to_string(),
        });
        match self.execute(request)? {
            Response::GetTraffic(state) => Ok(*state),
            _ => Err(unexpected()),
        }
    }

    /// Id of the running session, for requests of the application contract.
    pub fn session_id(&self) -> Option<&str> {
        self.world.as_ref().map(|world| world.session_id.as_str())
    }

    /// The latest authoritative snapshot.
    pub fn snapshot(&self) -> Result<&WorldSnapshot, String> {
        let world = self.world.as_ref().ok_or_else(not_started)?;
        Ok(&world.current)
    }

    /// What does not move in a world: road, ground height and fixed boxes.
    fn scenery(&mut self, session_id: &str) -> Result<Scenery, String> {
        let (road, ground_height) = self.road(session_id)?;
        let request = Request::GetObstacles(SessionRef {
            session_id: session_id.to_string(),
        });
        match self.execute(request)? {
            Response::GetObstacles(list) => Ok((road, ground_height, list.obstacles)),
            _ => Err(unexpected()),
        }
    }

    /// The whole road surface of a world, by kind, and the ground height.
    fn road(&mut self, session_id: &str) -> Result<(Vec<DrawnSurface>, f64), String> {
        let mut surfaces: Vec<DrawnSurface> = Vec::new();
        let mut from_patch = 0;
        loop {
            let request = Request::GetRoadSurface(GetRoadSurface {
                session_id: session_id.to_string(),
                from_patch,
            });
            let Response::GetRoadSurface(page) = self.execute(request)? else {
                return Err(unexpected());
            };
            for patch in &page.patches {
                draw_patch(patch, &mut surfaces);
            }
            match page.next_patch {
                Some(next) => from_patch = next,
                None => return Ok((surfaces, page.ground_z)),
            }
        }
    }

    fn run(&mut self, world: &mut World, delta: f64, controls: Controls) -> Result<(), String> {
        let timestep = world.current.timestep.seconds();
        if delta.is_finite() && delta > 0.0 {
            world.pending += delta;
        }
        // The tolerance keeps rounding from postponing a tick by one frame.
        let due = (world.pending / timestep + 1e-9).floor();
        let ticks = due.min(f64::from(MAX_TICKS_PER_FRAME)) as u32;
        world.pending = (world.pending - due * timestep).max(0.0);
        if ticks == 0 {
            return Ok(());
        }
        if world.replay.is_none() {
            self.execute(Request::ControlVehicle(ControlVehicle {
                session_id: world.session_id.clone(),
                actor_id: world.player,
                throttle: controls.throttle,
                brake: controls.brake,
                steer: controls.steer,
                gear: controls.gear,
                tick: None,
            }))?;
        }
        if ticks > 1 {
            self.advance(world, ticks - 1)?;
            world.current = self.read(&world.session_id)?;
        }
        self.advance(world, 1)?;
        let next = self.read(&world.session_id)?;
        world.previous = std::mem::replace(&mut world.current, next);
        Ok(())
    }

    fn advance(&mut self, world: &mut World, ticks: u32) -> Result<(), String> {
        let request = Request::AdvanceSimulation(AdvanceSimulation {
            session_id: world.session_id.clone(),
            ticks,
        });
        let Response::AdvanceSimulation(advanced) = self.execute(request)? else {
            return Err(unexpected());
        };
        let player = world.player;
        world.collisions += advanced
            .events
            .iter()
            .filter(|e| matches!(e, Event::Collision { actor_id, .. } if *actor_id == player))
            .count() as u64;
        world.replay = advanced.replay.map(|state: ReplayState| ReplayProgress {
            ticks: state.ticks,
            finished: state.finished,
            divergence: state.divergence.map(|divergence| divergence.tick),
        });
        Ok(())
    }

    fn populate(
        &mut self,
        session_id: &str,
        spawn: Value,
    ) -> Result<(EntityId, WorldSnapshot), String> {
        let request = parse(
            "spawn_actor",
            json!({"session_id": session_id, "at": spawn}),
        )?;
        let Response::SpawnActor(spawned) = self.execute(request)? else {
            return Err(unexpected());
        };
        Ok((spawned.actor_id, self.read(session_id)?))
    }

    fn read(&mut self, session_id: &str) -> Result<WorldSnapshot, String> {
        let request = Request::GetWorldSnapshot(SessionRef {
            session_id: session_id.to_string(),
        });
        match self.execute(request)? {
            Response::GetWorldSnapshot(state) => Ok(state.snapshot),
            _ => Err(unexpected()),
        }
    }

    fn destroy(&mut self, session_id: String) -> Result<(), String> {
        self.execute(Request::DestroyWorld(SessionRef { session_id }))?;
        Ok(())
    }

    fn execute(&mut self, request: Request) -> Result<Response, String> {
        self.api.execute(request).map_err(|error| error.to_string())
    }
}

fn parse(operation: &str, arguments: Value) -> Result<Request, String> {
    Request::parse(operation, arguments).map_err(|error| error.to_string())
}

fn not_started() -> String {
    "no world is running; call start first".into()
}

fn unexpected() -> String {
    "the application layer answered with another operation".into()
}

/// Appends the triangles of `patch` to the surface of their kind.
fn draw_patch(patch: &SurfacePatch, surfaces: &mut Vec<DrawnSurface>) {
    for (triangle, kind) in patch.triangles.iter().zip(&patch.kinds) {
        let kind = serde_json::to_value(kind)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "other".to_string());
        let index = surfaces.iter().position(|s| s.kind == kind);
        let index = index.unwrap_or_else(|| {
            surfaces.push(DrawnSurface {
                kind,
                vertices: Vec::new(),
                normals: Vec::new(),
            });
            surfaces.len() - 1
        });
        let [a, b, c] = triangle.map(|i| sim_to_godot(patch.vertices[i as usize]));
        let edge = |to: [f64; 3]| [to[0] - a[0], to[1] - a[1], to[2] - a[2]];
        let (u, v) = (edge(b), edge(c));
        let normal = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let length = normal.iter().map(|n| n * n).sum::<f64>().sqrt();
        let surface = &mut surfaces[index];
        // The core winds counter-clockwise seen from above; Godot's front face
        // is clockwise.
        surface.vertices.extend([a, c, b]);
        surface.normals.extend([normal.map(|n| n / length); 3]);
    }
}

fn stage(
    spec: &VehicleSpec,
    obstacles: &[ObstacleView],
    road: Vec<DrawnSurface>,
    ground_height: f64,
) -> Stage {
    // Edge lengths are magnitudes: the rotation only reorders the axes.
    let size = |half: [f64; 3]| sim_to_godot(half).map(|v| 2.0 * v.abs());
    let (front, left) = (spec.wheelbase / 2.0, spec.track / 2.0);
    let height = spec.wheel_radius - spec.rest_height();
    Stage {
        road,
        ground_height,
        obstacles: obstacles
            .iter()
            .map(|o| {
                let q = o.shape.orientation();
                let [x, y, z] = sim_to_godot([q.x, q.y, q.z]);
                DrawnBox {
                    position: sim_to_godot(o.shape.center),
                    size: size(o.shape.half_extents),
                    rotation: [x, y, z, q.w],
                    barrier: o.kind == ObstacleKind::Barrier,
                }
            })
            .collect(),
        chassis_size: size(spec.chassis_half_extents),
        wheel_positions: [
            (front, left),
            (front, -left),
            (-front, left),
            (-front, -left),
        ]
        .map(|(x, y)| sim_to_godot([x, y, height])),
        wheel_radius: spec.wheel_radius,
    }
}

fn draw(world: &World) -> Frame {
    let timestep = world.current.timestep.seconds();
    let alpha = (world.pending / timestep).clamp(0.0, 1.0);
    let max_steer = world.spec.max_steer_angle;
    let actors = world
        .current
        .entities
        .iter()
        .map(|now| {
            let before = world.previous.entities.iter().find(|e| e.id == now.id);
            let pose = blend(before.unwrap_or(now), now, alpha);
            let q = pose.orientation;
            let [x, y, z] = sim_to_godot([q.x, q.y, q.z]);
            let [vx, vy, _] = now.velocity.linear;
            DrawnActor {
                id: now.id.0,
                position: sim_to_godot(pose.position),
                rotation: [x, y, z, q.w],
                speed: vx.hypot(vy),
                steer_angle: now.control.steer * max_steer,
            }
        })
        .collect();
    Frame {
        tick: world.current.tick,
        player_id: world.player.0,
        collisions: world.collisions,
        actors,
        replay: world.replay,
    }
}

#[cfg(test)]
mod tests {
    use sim_api::{MapStore, RecordingStore};

    use super::*;

    const DT: f64 = 1.0 / 60.0;

    fn world() -> String {
        json!({"seed": 1,
               "obstacles": [{"center": [40.0, 2.0, 1.0], "half_extents": [0.5, 3.0, 1.0]}],
               "spawn": {"pose": {"x": 0.0, "y": 2.0, "yaw": 0.0}}})
        .to_string()
    }

    fn pedal(throttle: f64) -> Controls {
        Controls {
            throttle,
            brake: 0.0,
            steer: 0.0,
            gear: 1,
        }
    }

    fn started() -> Driver {
        let mut driver = Driver::new(FileAccess::Disabled);
        driver.start(&world()).unwrap();
        driver
    }

    #[test]
    fn the_stage_is_the_simulated_scene_in_the_godot_frame() {
        let stage = Driver::new(FileAccess::Disabled).start(&world()).unwrap();
        assert_eq!(
            stage.obstacles,
            [DrawnBox {
                position: [40.0, 1.0, -2.0],
                size: [1.0, 2.0, 6.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                barrier: false
            }]
        );
        let spec = sim_api::vehicle_spec();
        let [x, y, z] = spec.chassis_half_extents;
        assert_eq!(stage.chassis_size, [2.0 * x, 2.0 * z, 2.0 * y]);
        // Front left: ahead (+X), left (-Z), resting on the ground.
        let [wx, wy, wz] = stage.wheel_positions[0];
        assert_eq!((wx, wz), (spec.wheelbase / 2.0, -spec.track / 2.0));
        assert!((spec.rest_height() + wy - spec.wheel_radius).abs() < 1e-12);
    }

    #[test]
    fn a_car_heading_left_of_the_x_axis_is_drawn_facing_minus_z() {
        let mut driver = Driver::new(FileAccess::Disabled);
        let yaw = std::f64::consts::FRAC_PI_2;
        driver
            .start(
                &json!({"seed": 1, "spawn": {"pose": {"x": 0.0, "y": 0.0, "yaw": yaw}}})
                    .to_string(),
            )
            .unwrap();
        let [x, y, z, w] = driver.frame(0.0, pedal(0.0)).unwrap().actors[0].rotation;
        // The model's forward axis, +X, rotated by the quaternion.
        let forward = [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
        ];
        for (actual, expected) in forward.into_iter().zip([0.0, 0.0, -1.0]) {
            assert!((actual - expected).abs() < 1e-12, "{forward:?}");
        }
    }

    #[test]
    fn throttle_moves_the_car_forward() {
        let mut driver = started();
        let first = driver.frame(0.0, pedal(0.0)).unwrap();
        let mut last = first.clone();
        for _ in 0..180 {
            last = driver.frame(DT, pedal(1.0)).unwrap();
        }
        assert_eq!(last.tick, 180);
        assert!(last.actors[0].position[0] > first.actors[0].position[0] + 5.0);
        assert!(last.actors[0].speed > 5.0, "{last:?}");
    }

    #[test]
    fn render_frames_give_the_snapshot_of_the_same_api_requests() {
        let mut driver = started();
        // Uneven render rate: 120 ticks in total.
        for _ in 0..30 {
            driver.frame(2.0 * DT, pedal(1.0)).unwrap();
        }
        for _ in 0..120 {
            driver.frame(0.5 * DT, pedal(1.0)).unwrap();
        }

        let mut api = Api::new(Limits::default(), FileAccess::Disabled);
        let mut run = |op: &str, arguments: Value| {
            let response = api.execute(Request::parse(op, arguments).unwrap()).unwrap();
            serde_json::to_value(response).unwrap()
        };
        let mut world: Value = serde_json::from_str(&world()).unwrap();
        let spawn = world.as_object_mut().unwrap().remove("spawn").unwrap();
        run("create_world", world);
        run("spawn_actor", json!({"session_id": "s-1", "at": spawn}));
        run(
            "control_vehicle",
            json!({"session_id": "s-1", "actor_id": 1, "throttle": 1.0}),
        );
        run(
            "advance_simulation",
            json!({"session_id": "s-1", "ticks": 120}),
        );
        let expected = run("get_world_snapshot", json!({"session_id": "s-1"}));

        let actual = serde_json::to_value(driver.snapshot().unwrap()).unwrap();
        assert_eq!(actual.to_string(), expected["snapshot"].to_string());
    }

    #[test]
    fn drawing_between_ticks_does_not_touch_the_authoritative_state() {
        let mut driver = started();
        for _ in 0..60 {
            driver.frame(DT, pedal(1.0)).unwrap();
        }
        let before = driver.snapshot().unwrap().clone();
        let a = driver.frame(0.25 * DT, pedal(1.0)).unwrap();
        let b = driver.frame(0.25 * DT, pedal(1.0)).unwrap();
        assert_eq!(driver.snapshot().unwrap(), &before);
        assert!(b.actors[0].position[0] > a.actors[0].position[0]);
        assert!(b.actors[0].position[0] <= before.entities[0].pose.x);
    }

    #[test]
    fn a_stall_is_dropped_instead_of_caught_up() {
        let mut driver = started();
        let frame = driver.frame(5.0, pedal(0.0)).unwrap();
        assert_eq!(frame.tick, u64::from(MAX_TICKS_PER_FRAME));
        assert_eq!(driver.frame(0.0, pedal(0.0)).unwrap().tick, frame.tick);
    }

    #[test]
    fn hitting_the_obstacle_is_counted() {
        let mut driver = started();
        let mut collisions = 0;
        for _ in 0..600 {
            collisions = driver.frame(DT, pedal(1.0)).unwrap().collisions;
        }
        assert!(collisions > 0);
    }

    #[test]
    fn starting_again_resets_the_world_without_leaking_sessions() {
        let mut driver = started();
        for _ in 0..100 {
            driver.start(&world()).unwrap();
        }
        assert_eq!(driver.frame(0.0, pedal(0.0)).unwrap().tick, 0);
    }

    #[test]
    fn errors_are_reported_not_panicked() {
        let mut driver = Driver::new(FileAccess::Disabled);
        assert!(driver.frame(DT, pedal(0.0)).is_err());
        assert!(driver.start("not json").is_err());
        assert!(driver.start(r#"{"seed": 1}"#).is_err());
        let reply = driver.request(r#"{"op": "nope"}"#);
        assert!(reply.contains("unknown_operation"), "{reply}");
    }

    fn circuit(vehicle: &str) -> String {
        json!({"seed": 1, "map": {"package": "carsym-circuit"}, "vehicle": vehicle,
               "spawn": {"spawn_point": "salida"}})
        .to_string()
    }

    fn drivable() -> Driver {
        Driver::new(FileAccess::Disabled).with_map_store(MapStore::unavailable())
    }

    #[test]
    fn the_road_to_draw_is_every_triangle_of_the_core_facing_up() {
        let mut driver = drivable();
        let stage = driver.start(&circuit("sedan")).unwrap();
        let triangles: usize = stage.road.iter().map(|r| r.vertices.len() / 3).sum();
        let reply: Value = serde_json::from_str(
            &driver.request(r#"{"op": "get_road_surface", "session_id": "s-1"}"#),
        )
        .unwrap();
        assert_eq!(reply["result"]["triangles_total"], triangles);
        let kinds: Vec<&str> = stage.road.iter().map(|r| r.kind.as_str()).collect();
        for kind in ["driving", "junction", "parking", "shoulder", "sidewalk"] {
            assert!(kinds.contains(&kind), "{kinds:?}");
        }
        for surface in &stage.road {
            assert_eq!(surface.normals.len(), surface.vertices.len());
            let (triangles, _) = surface.vertices.as_chunks::<3>();
            for (corners, normal) in triangles.iter().zip(surface.normals.iter().step_by(3)) {
                // Godot draws the side from which a triangle winds clockwise:
                // seen from above (+Y), looking down on the X-Z plane.
                let [a, b, c] = *corners;
                let up = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
                assert!(up < 0.0 && normal[1] > 0.9, "{corners:?} {normal:?}");
            }
        }
        assert!(
            (stage.ground_height - -0.11).abs() < 0.02,
            "{}",
            stage.ground_height
        );
    }

    #[test]
    fn the_barriers_to_draw_are_those_the_core_lists() {
        let mut driver = drivable();
        let stage = driver.start(&circuit("sedan")).unwrap();
        let reply: Value = serde_json::from_str(
            &driver.request(r#"{"op": "get_obstacles", "session_id": "s-1"}"#),
        )
        .unwrap();
        let listed = reply["result"]["obstacles"].as_array().unwrap();
        assert_eq!(stage.obstacles.len(), listed.len());
        let rails = listed.iter().filter(|o| o["kind"] == "barrier").count();
        assert!(rails > 300, "{rails}");
        assert_eq!(stage.obstacles.iter().filter(|o| o.barrier).count(), rails);
        // The rails of the high straight stand above it.
        assert!(stage.obstacles.iter().any(|o| o.position[1] > 8.0));
    }

    /// A driver that saves recordings in an empty directory of its own.
    fn recording_driver(name: &str) -> Driver {
        let data = std::env::temp_dir().join(format!("carsym-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        drivable().with_recording_store(RecordingStore::new(&data))
    }

    #[test]
    fn a_drive_is_saved_and_replayed_to_the_same_snapshot() {
        let mut driver = recording_driver("replay");
        driver.start(&circuit("compact")).unwrap();
        for frame in 0..200 {
            let controls = Controls {
                steer: if frame < 100 { 0.02 } else { -0.02 },
                ..pedal(0.8)
            };
            // Uneven render frames.
            let delta = if frame % 3 == 0 { 2.5 * DT } else { DT };
            driver.frame(delta, controls).unwrap();
        }
        let driven = serde_json::to_string(driver.snapshot().unwrap()).unwrap();
        let saved = driver.save_recording().unwrap();
        assert_eq!(
            driver.recordings().unwrap(),
            std::slice::from_ref(&saved.name)
        );
        assert!(!saved.truncated);

        let stage = driver.replay(&saved.name).unwrap();
        assert!(stage.obstacles.iter().any(|o| o.barrier));
        let mut frame = driver.frame(0.0, pedal(0.0)).unwrap();
        assert!(!frame.replay.as_ref().unwrap().finished);
        for _ in 0..600 {
            // What the player does is ignored.
            frame = driver.frame(DT, pedal(0.1)).unwrap();
        }
        let replay = frame.replay.unwrap();
        assert!(replay.finished);
        assert_eq!(replay.divergence, None);
        assert_eq!(replay.ticks, saved.ticks);
        let replayed = serde_json::to_string(driver.snapshot().unwrap()).unwrap();
        assert_eq!(replayed, driven);
        assert!(driver.save_recording().is_err(), "a replay is not recorded");
    }

    #[test]
    fn the_stage_has_the_size_of_the_chosen_vehicle() {
        for id in ["sedan", "compact", "van"] {
            let stage = drivable().start(&circuit(id)).unwrap();
            let spec = sim_api::vehicle(id).unwrap();
            assert_eq!(stage.chassis_size[0], 2.0 * spec.chassis_half_extents[0]);
            assert_eq!(stage.wheel_radius, spec.wheel_radius);
        }
    }

    #[test]
    fn the_catalogue_is_what_the_core_lists() {
        let catalog = drivable().catalog().unwrap();
        assert_eq!(catalog.maps[0].id, "carsym-circuit");
        assert_eq!(catalog.maps[0].spawn_points[0], "salida");
        // The hand-picked vehicles first, then the 32 drivable catalogue rows.
        let ids: Vec<&str> = catalog.vehicles.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids[..3], ["sedan", "compact", "van"]);
        assert_eq!(catalog.vehicles.len(), 3 + 32);
        assert!(
            catalog.vehicles[..3]
                .iter()
                .all(|v| v.class.is_empty() && v.name.is_empty())
        );
        assert!(
            catalog.vehicles[3..]
                .iter()
                .all(|v| !v.class.is_empty() && !v.name.is_empty())
        );
        let classes: std::collections::BTreeSet<&str> = catalog.vehicles[3..]
            .iter()
            .map(|v| v.class.as_str())
            .collect();
        assert_eq!(classes, ["car", "pickup", "suv", "truck", "van"].into());
        // Grouped: each class is one run of rows, car, suv, pickup, van, truck.
        let mut runs: Vec<&str> = catalog.vehicles[3..]
            .iter()
            .map(|v| v.class.as_str())
            .collect();
        runs.dedup();
        assert_eq!(runs, ["car", "suv", "pickup", "van", "truck"]);
        let sedan = catalog
            .vehicles
            .iter()
            .find(|v| v.id == "electric-sedan")
            .unwrap();
        assert_eq!(
            (sedan.name.as_str(), sedan.class.as_str()),
            ("electric sedan", "car")
        );
        assert_eq!(sedan.size, [4.79, 2.16, 1.49]);
        assert!(sedan.mass_kg > 1000.0);
        let stage = drivable().start(&circuit("electric-sedan")).unwrap();
        let spec = sim_api::vehicle("electric-sedan").unwrap();
        assert_eq!(stage.chassis_size[0], 2.0 * spec.chassis_half_extents[0]);
        assert_eq!(stage.chassis_size[0], 4.79);
    }

    #[test]
    fn a_local_package_is_installed_and_driven() {
        let scratch = std::env::temp_dir().join(format!("carsym-bridge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();
        let fixtures = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/packages/hill"
        );
        let package = scratch.join("hill.carsymmap");
        let packed = Api::new(Limits::default(), FileAccess::Unrestricted)
            .execute(
                Request::parse(
                    "create_map_package",
                    json!({"source": fixtures, "output": package}),
                )
                .unwrap(),
            )
            .is_ok();
        assert!(packed);

        // Files stay closed to requests; installing is the user's own choice.
        let mut driver =
            Driver::new(FileAccess::Disabled).with_map_store(MapStore::new(&scratch.join("data")));
        let installed = driver.install_map(package.to_str().unwrap()).unwrap();
        assert_eq!(installed, "hill-junction");
        assert_eq!(driver.catalog().unwrap().maps.len(), 2);
        let world = json!({"seed": 1, "map": {"package": installed},
                           "spawn": {"spawn_point": "salida"}});
        driver.start(&world.to_string()).unwrap();
        assert!(driver.install_map("/nowhere.carsymmap").is_err());
        driver.stop().unwrap();
        assert!(driver.snapshot().is_err());
        assert!(driver.frame(DT, pedal(0.0)).is_err());
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    fn untracked(vehicle: &str) -> String {
        let mut world: Value = serde_json::from_str(&circuit(vehicle)).unwrap();
        world["recording"] = json!(false);
        world.to_string()
    }

    fn traffic_driver(vehicles: u32) -> (Driver, TrafficSetup) {
        let mut driver = drivable();
        driver.start(&untracked("sedan")).unwrap();
        let setup = driver.enable_traffic(3, vehicles, true).unwrap();
        (driver, setup)
    }

    fn ask(driver: &mut Driver, operation: &str) -> Value {
        let line = json!({"op": operation, "session_id": "s-1"}).to_string();
        let reply: Value = serde_json::from_str(&driver.request(&line)).unwrap();
        reply["result"].clone()
    }

    #[test]
    fn traffic_arrives_as_the_core_reports_it_in_the_godot_frame() {
        let (mut driver, setup) = traffic_driver(40);
        assert_eq!(setup.vehicles, 40);
        assert_eq!(setup.max_vehicles, 2_048);
        assert_eq!(setup.plan_source, "synthetic");
        for _ in 0..300 {
            driver.frame(DT, pedal(0.0)).unwrap();
        }
        let frame = driver.traffic().unwrap();
        let core = ask(&mut driver, "get_traffic");
        let vehicles = core["vehicles"].as_array().unwrap();
        assert_eq!(frame.tick, 300);
        assert_eq!(frame.ids.len(), 40);
        assert_eq!(core["tick"], 300);
        // The time of day arrives as the core reports it, and says it is an estimate.
        assert_eq!(frame.profile_source, "estimate");
        assert_eq!(frame.hour, core["hour"].as_f64().unwrap());
        assert!((frame.hour - (8.0 + 300.0 / 60.0 / 3600.0)).abs() < 1e-9);
        assert_eq!(frame.demand_factor, core["demand_factor"].as_f64().unwrap());
        assert_eq!(u64::from(frame.target_vehicles), core["target_vehicles"]);
        for (i, vehicle) in vehicles.iter().enumerate() {
            let pose = &vehicle["pose"];
            let (x, y, z) = (
                pose["x"].as_f64().unwrap(),
                pose["y"].as_f64().unwrap(),
                pose["z"].as_f64().unwrap(),
            );
            assert_eq!(frame.ids[i], vehicle["id"].as_u64().unwrap());
            assert_eq!(frame.positions[i], [x, z, -y]);
            assert_eq!(frame.yaws[i], pose["yaw"].as_f64().unwrap());
            assert_eq!(frame.speeds[i], vehicle["speed"].as_f64().unwrap());
            assert_eq!(frame.lengths[i], vehicle["length"].as_f64().unwrap());
        }
        assert!(frame.speeds.iter().any(|&speed| speed > 1.0), "{frame:?}");
    }

    #[test]
    fn a_hit_on_traffic_counts_as_a_collision_of_the_player() {
        let (mut driver, _) = traffic_driver(160);
        let mut hits = 0;
        for _ in 0..12_000 {
            driver.frame(DT, pedal(1.0)).unwrap();
            driver.traffic().unwrap();
            hits = ask(&mut driver, "get_traffic")["collisions_total"]
                .as_u64()
                .unwrap();
            if hits > 0 {
                break;
            }
        }
        assert!(hits > 0, "full throttle on a crowded circuit hits a car");
        let frame = driver.frame(DT, pedal(1.0)).unwrap();
        assert!(frame.collisions >= hits, "{} < {hits}", frame.collisions);
    }

    #[test]
    fn signals_are_placed_at_the_stop_lines_and_show_the_core_colour() {
        let (mut driver, setup) = traffic_driver(20);
        let signals = ask(&mut driver, "get_signals");
        let heads = signals["signals"].as_array().unwrap();
        assert!(!heads.is_empty(), "the circuit has a junction");
        assert_eq!(setup.signals.positions.len(), heads.len());
        let mut seen = std::collections::BTreeSet::new();
        for tick in 0..2_000 {
            driver.frame(DT, pedal(0.0)).unwrap();
            if tick % 100 != 99 {
                continue;
            }
            let frame = driver.traffic().unwrap();
            let heads = ask(&mut driver, "get_signals")["signals"].clone();
            for (head, &state) in heads.as_array().unwrap().iter().zip(&frame.signal_states) {
                let name = ["green", "amber", "red"][usize::from(state)];
                assert_eq!(head["state"], name);
                seen.insert(state);
            }
        }
        assert!(seen.len() >= 2, "colours change over 33 s: {seen:?}");
        for (i, head) in heads.iter().enumerate() {
            let line = &head["stop_line"];
            let (x, y, z) = (
                line["x"].as_f64().unwrap(),
                line["y"].as_f64().unwrap(),
                line["z"].as_f64().unwrap(),
            );
            assert_eq!(setup.signals.positions[i], [x, z, -y]);
            assert_eq!(setup.signals.yaws[i], line["yaw"].as_f64().unwrap());
            assert_eq!(
                setup.signals.junctions[i],
                head["junction"].as_str().unwrap()
            );
        }
    }

    #[test]
    fn a_recorded_world_gets_the_core_error_and_keeps_running() {
        let mut driver = drivable();
        driver.start(&circuit("sedan")).unwrap();
        let error = driver.enable_traffic(1, 10, true).unwrap_err();
        assert!(error.contains("recorded"), "{error}");
        assert!(driver.traffic().is_err());
        assert_eq!(driver.frame(DT, pedal(0.0)).unwrap().tick, 1);
    }

    #[test]
    fn traffic_is_bounded_by_the_core_and_new_worlds_have_none() {
        let (mut driver, _) = traffic_driver(10);
        let error = driver.enable_traffic(1, 2_049, true).unwrap_err();
        assert!(error.contains("2048"), "{error}");
        driver.enable_traffic(1, 12, false).unwrap();
        assert_eq!(driver.traffic().unwrap().ids.len(), 12);
        assert!(driver.traffic().unwrap().signal_states.is_empty());
        driver.start(&untracked("sedan")).unwrap();
        assert!(driver.traffic().is_err(), "a new world has no traffic");
    }

    #[test]
    fn the_same_seed_draws_the_same_traffic() {
        let run = || {
            let (mut driver, _) = traffic_driver(60);
            for _ in 0..600 {
                driver.frame(DT, pedal(0.0)).unwrap();
            }
            driver.traffic().unwrap()
        };
        assert_eq!(run(), run());
    }
}
