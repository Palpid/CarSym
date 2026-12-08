//! Drives one world through `sim-api` on behalf of a render loop. Engine-free,
//! so that all of it is tested without Godot.
//!
//! It holds no simulation rules: it sends requests, keeps the last two snapshots
//! and decides how many fixed ticks the elapsed render time pays for.

use serde_json::{Value, json};
use sim_api::{
    AdvanceSimulation, Api, BoxObstacle, ControlVehicle, EntityId, Event, FileAccess, Limits,
    Request, Response, SessionRef, WorldSnapshot, vehicle_spec,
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

/// An obstacle to draw, in the Godot frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnBox {
    pub position: [f64; 3],
    /// Full edge lengths along Godot's local axes.
    pub size: [f64; 3],
    /// Rotation about +Y in radians.
    pub yaw: f64,
}

/// What does not change while a world runs, in the Godot frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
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
}

pub struct Driver {
    api: Api,
    world: Option<World>,
}

/// The running world as the render loop sees it.
struct World {
    session_id: String,
    player: EntityId,
    /// Render time not yet turned into ticks, in seconds.
    pending: f64,
    /// The snapshots one tick apart that frames are drawn between.
    previous: WorldSnapshot,
    current: WorldSnapshot,
    collisions: u64,
}

impl Driver {
    pub fn new(files: FileAccess) -> Self {
        Self {
            api: Api::new(Limits::default(), files),
            world: None,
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
        let Request::CreateWorld(create) = parse("create_world", arguments)? else {
            return Err(unexpected());
        };
        let stage = stage(&create.obstacles);

        if let Some(old) = self.world.take() {
            self.destroy(old.session_id)?;
        }
        let Response::CreateWorld(created) = self.execute(Request::CreateWorld(create))? else {
            return Err(unexpected());
        };
        let session_id = created.session_id.clone();
        match self.populate(&session_id, spawn) {
            Ok((player, snapshot)) => {
                self.world = Some(World {
                    session_id,
                    player,
                    pending: 0.0,
                    previous: snapshot.clone(),
                    current: snapshot,
                    collisions: 0,
                });
                Ok(stage)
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

    /// The latest authoritative snapshot.
    pub fn snapshot(&self) -> Result<&WorldSnapshot, String> {
        let world = self.world.as_ref().ok_or_else(not_started)?;
        Ok(&world.current)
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
        self.execute(Request::ControlVehicle(ControlVehicle {
            session_id: world.session_id.clone(),
            actor_id: world.player,
            throttle: controls.throttle,
            brake: controls.brake,
            steer: controls.steer,
            gear: controls.gear,
            tick: None,
        }))?;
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

fn stage(obstacles: &[BoxObstacle]) -> Stage {
    let spec = vehicle_spec();
    // Edge lengths are magnitudes: the rotation only reorders the axes.
    let size = |half: [f64; 3]| sim_to_godot(half).map(|v| 2.0 * v.abs());
    let (front, left) = (spec.wheelbase / 2.0, spec.track / 2.0);
    let height = spec.wheel_radius - spec.rest_height();
    Stage {
        obstacles: obstacles
            .iter()
            .map(|o| DrawnBox {
                position: sim_to_godot(o.center),
                size: size(o.half_extents),
                yaw: o.yaw,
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
    let max_steer = vehicle_spec().max_steer_angle;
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
    }
}

#[cfg(test)]
mod tests {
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
                yaw: 0.0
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
}
