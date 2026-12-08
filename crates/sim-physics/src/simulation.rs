use sim_core::{Command, CommandOutcome, Event, SimError, World, WorldConfig, WorldSnapshot};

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
            engine: Engine::new(spec, scene),
        })
    }

    /// A spawn is also refused where the vehicle would not fit in the scene.
    pub fn apply(&mut self, command: Command) -> Result<CommandOutcome, SimError> {
        if let Command::Spawn { pose } = command {
            self.world.check_spawn(pose)?;
            self.engine.check_spawn(pose, &self.world.entities())?;
        }
        self.world.apply(command)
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
