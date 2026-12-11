use sim_core::{Command, CommandOutcome, Event, Pose, SimError, World, WorldConfig, WorldSnapshot};

use crate::engine::Engine;
use crate::{PhysicsError, Prop, PropContact, PropState, Scene, VehicleSpec};

/// A world whose actors are vehicles of one [`VehicleSpec`], moved by Rapier.
pub struct Simulation {
    world: World,
    /// Paired with `world` for its whole life, as `World::step_with` requires.
    engine: Engine,
    dt: f64,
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
            dt: seconds,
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

    /// Declares the props of the next steps: boxes that the caller moves, such
    /// as the traffic near a vehicle. `props` is the complete set, with at most
    /// [`crate::MAX_PROPS`]; one that is not listed is removed. A kinematic
    /// prop travels to its target during the next step by a velocity, so the
    /// target stays in force (the prop stops there) if the next call does not
    /// move it. Props are not actors: they appear in no snapshot and no event,
    /// and a world with props is not something a recording can describe.
    pub fn set_props(&mut self, props: &[Prop]) -> Result<(), PhysicsError> {
        self.engine.set_props(props, self.dt)
    }

    /// The props as the last step left them, ordered by id.
    pub fn prop_states(&self) -> Vec<PropState> {
        self.engine.prop_states()
    }

    /// What vehicles and props did to each other in the last step, ordered by
    /// prop and then by actor. A pair appears for as long as they are in
    /// contact.
    pub fn prop_contacts(&self) -> &[PropContact] {
        self.engine.prop_contacts()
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
