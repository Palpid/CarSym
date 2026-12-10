use sim_core::{Command, CommandOutcome, Event, Pose, SimError, World, WorldConfig, WorldSnapshot};

use crate::engine::Engine;
use crate::{PhysicsError, Scene, VehicleSpec};

/// A world whose actors are vehicles of one [`VehicleSpec`], moved by Rapier.
pub struct Simulation {
    world: World,
    /// Paired with `world` for its whole life, as `World::step_with` requires.
    engine: Engine,
}

impl Simulation {
    pub fn new(
        config: WorldConfig,
        spec: VehicleSpec,
        scene: &Scene,
    ) -> Result<Self, PhysicsError> {
        spec.validate()?;
        scene.validate()?;
        let (seconds, max_seconds) = (config.timestep.seconds(), spec.max_timestep());
        if seconds > max_seconds {
            return Err(PhysicsError::UnstableTimestep {
                seconds,
                max_seconds,
            });
        }
        Ok(Self {
            world: World::new(config),
            engine: Engine::new(spec, scene)?,
        })
    }

    /// A spawn is also refused where the vehicle would not fit in the scene. An
    /// accepted one is tilted like the road under it.
    pub fn apply(&mut self, command: Command) -> Result<CommandOutcome, SimError> {
        if let Command::Spawn { pose } = command {
            self.world.check_spawn(pose)?;
            let orientation = self.engine.check_spawn(pose, &self.world.entities())?;
            return self.world.spawn_oriented(pose, orientation);
        }
        self.world.apply(command)
    }

    /// The pose at which a vehicle stands at `(x, y)` heading `yaw` on the road
    /// or the ground; obstacles are not looked at. `near_z` picks the road
    /// level at that height, and without it the highest one is used.
    pub fn resting_pose(&self, x: f64, y: f64, yaw: f64, near_z: Option<f64>) -> Pose {
        self.engine.resting_pose(x, y, yaw, near_z)
    }

    /// Height of the infinite flat ground: zero, or just under the road
    /// surface of the scene.
    pub fn ground_height(&self) -> f64 {
        self.engine.ground_height()
    }

    /// Advances exactly one timestep of the world configuration.
    pub fn step(&mut self) -> Vec<Event> {
        self.world.step_with(&mut self.engine)
    }

    pub fn tick(&self) -> u64 {
        self.world.tick()
    }

    pub fn snapshot(&self) -> WorldSnapshot {
        self.world.snapshot()
    }
}
