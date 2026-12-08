use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    Command, CommandOutcome, Control, EntitySnapshot, Event, InputCommand, Pose, SimError, SimRng,
    Timestep, WorldSnapshot,
};

/// Most inputs a world holds for ticks it has not reached yet, over all actors.
pub const MAX_QUEUED_INPUTS: usize = 65_536;

/// Identifies an entity for the lifetime of a world; never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntityId(pub u64);

impl std::fmt::Display for EntityId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorldConfig {
    pub seed: u64,
    #[serde(default)]
    pub timestep: Timestep,
}

impl WorldConfig {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            timestep: Timestep::default(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Entity {
    pose: Pose,
    control: Control,
}

/// The authoritative state. Commands change it between steps; [`World::step`]
/// advances time by exactly one timestep.
///
/// Ordered collections keep iteration, and therefore results, deterministic.
#[derive(Debug, Clone)]
pub struct World {
    config: WorldConfig,
    tick: u64,
    rng: SimRng,
    next_id: u64,
    entities: BTreeMap<EntityId, Entity>,
    /// Inputs waiting for their tick; never holds a tick in the past.
    queued_inputs: BTreeMap<(u64, EntityId), Control>,
    pending_events: Vec<Event>,
    step_events: Vec<Event>,
}

impl World {
    pub fn new(config: WorldConfig) -> Self {
        Self {
            config,
            tick: 0,
            rng: SimRng::new(config.seed),
            next_id: 1,
            entities: BTreeMap::new(),
            queued_inputs: BTreeMap::new(),
            pending_events: Vec::new(),
            step_events: Vec::new(),
        }
    }

    /// Number of completed steps.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Simulated time, derived from the tick count so it never drifts.
    pub fn time_seconds(&self) -> f64 {
        self.tick as f64 * self.config.timestep.seconds()
    }

    /// The world's only source of randomness.
    pub fn rng_mut(&mut self) -> &mut SimRng {
        &mut self.rng
    }

    pub fn apply(&mut self, command: Command) -> Result<CommandOutcome, SimError> {
        match command {
            Command::Spawn { pose } => self.spawn(pose),
            Command::Destroy { actor_id } => self.destroy(actor_id),
            Command::Input(input) => self.queue_input(input),
        }
    }

    /// Applies the inputs due at the current tick, advances one tick and returns
    /// the events recorded since the previous step.
    pub fn step(&mut self) -> Vec<Event> {
        while let Some(due) = self.queued_inputs.first_entry() {
            let (tick, actor_id) = *due.key();
            if tick != self.tick {
                break;
            }
            let control = due.remove();
            if let Some(entity) = self.entities.get_mut(&actor_id) {
                entity.control = control;
            }
        }
        self.tick += 1;
        self.step_events = std::mem::take(&mut self.pending_events);
        self.step_events.clone()
    }

    pub fn snapshot(&self) -> WorldSnapshot {
        WorldSnapshot {
            tick: self.tick,
            timestep: self.config.timestep,
            seed: self.config.seed,
            rng_state: self.rng.state(),
            entities: self
                .entities
                .iter()
                .map(|(&id, entity)| EntitySnapshot {
                    id,
                    pose: entity.pose,
                    control: entity.control,
                })
                .collect(),
            events: self.step_events.clone(),
        }
    }

    fn spawn(&mut self, pose: Pose) -> Result<CommandOutcome, SimError> {
        if ![pose.x, pose.y, pose.z, pose.yaw]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(SimError::InvalidPose);
        }
        let actor_id = EntityId(self.next_id);
        self.next_id += 1;
        let control = Control::default();
        self.entities.insert(actor_id, Entity { pose, control });
        self.pending_events.push(Event::Spawned {
            tick: self.tick,
            actor_id,
        });
        Ok(CommandOutcome::Spawned { actor_id })
    }

    fn destroy(&mut self, actor_id: EntityId) -> Result<CommandOutcome, SimError> {
        self.entities
            .remove(&actor_id)
            .ok_or(SimError::UnknownEntity(actor_id))?;
        self.queued_inputs.retain(|&(_, id), _| id != actor_id);
        self.pending_events.push(Event::Destroyed {
            tick: self.tick,
            actor_id,
        });
        Ok(CommandOutcome::Destroyed { actor_id })
    }

    /// A second input for the same actor and tick replaces the first.
    fn queue_input(&mut self, input: InputCommand) -> Result<CommandOutcome, SimError> {
        validate(&input)?;
        if !self.entities.contains_key(&input.actor_id) {
            return Err(SimError::UnknownEntity(input.actor_id));
        }
        if input.tick < self.tick {
            return Err(SimError::StaleInput {
                command_tick: input.tick,
                current_tick: self.tick,
            });
        }
        let control = Control {
            throttle: input.throttle,
            brake: input.brake,
            steer: input.steer,
            gear: input.gear,
        };
        let key = (input.tick, input.actor_id);
        if self.queued_inputs.len() >= MAX_QUEUED_INPUTS && !self.queued_inputs.contains_key(&key) {
            return Err(SimError::InputQueueFull {
                limit: MAX_QUEUED_INPUTS,
            });
        }
        self.queued_inputs.insert(key, control);
        Ok(CommandOutcome::InputQueued)
    }
}

fn validate(input: &InputCommand) -> Result<(), SimError> {
    let ranges = [
        ("throttle", input.throttle, 0.0..=1.0),
        ("brake", input.brake, 0.0..=1.0),
        ("steer", input.steer, -1.0..=1.0),
        ("gear", f64::from(input.gear), -1.0..=f64::from(i8::MAX)),
    ];
    match ranges
        .into_iter()
        .find(|(_, value, range)| !range.contains(value))
    {
        Some((field, value, _)) => Err(SimError::InvalidInput { field, value }),
        None => Ok(()),
    }
}
