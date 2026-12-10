use std::collections::BTreeMap;

use sim_core::{Control, EntityId, Pose, WorldSnapshot};

use crate::format::Hasher;
use crate::{
    APP_VERSION, CHECKPOINT_INTERVAL, Checkpoint, Digest, FORMAT, RecordedCommand, Recording,
    RecordingLimits, ReplayError, Setup, VERSION, platform,
};

/// Watches a world from its first tick. Its owner reports every accepted spawn
/// and destroy, and every step.
#[derive(Debug)]
pub struct Recorder {
    setup: Setup,
    limits: RecordingLimits,
    ticks: u64,
    /// Vehicles alive summed over the steps so far.
    actor_ticks: u64,
    commands: Vec<RecordedCommand>,
    checkpoints: Vec<Checkpoint>,
    events: Hasher,
    /// The controls last recorded for each living vehicle.
    controls: BTreeMap<EntityId, Control>,
    /// Set once a limit is reached: nothing more is recorded.
    sealed: Option<Digest>,
    truncated: bool,
    /// More commands between two steps than a recording holds.
    overflow: bool,
}

impl Recorder {
    pub fn new(setup: Setup, limits: RecordingLimits) -> Self {
        Self {
            setup,
            limits,
            ticks: 0,
            actor_ticks: 0,
            commands: Vec::new(),
            checkpoints: Vec::new(),
            events: Hasher::default(),
            controls: BTreeMap::new(),
            sealed: None,
            truncated: false,
            overflow: false,
        }
    }

    pub fn spawned(&mut self, actor_id: EntityId, pose: Pose) {
        let tick = self.ticks;
        if self.push(RecordedCommand::Spawn { tick, pose }) {
            self.controls.insert(actor_id, Control::default());
        }
    }

    pub fn destroyed(&mut self, actor_id: EntityId) {
        let tick = self.ticks;
        if self.push(RecordedCommand::Destroy { tick, actor_id }) {
            self.controls.remove(&actor_id);
        }
    }

    /// `snapshot` is of the world right after a step.
    pub fn stepped(&mut self, snapshot: &WorldSnapshot) {
        if self.sealed.is_some() {
            self.truncated = true;
            return;
        }
        // The controls in force during the step that has just run. This also
        // covers inputs that were queued for a later tick.
        let tick = self.ticks;
        for entity in &snapshot.entities {
            let control = entity.control;
            if self.controls.get(&entity.id) == Some(&control) {
                continue;
            }
            self.controls.insert(entity.id, control);
            self.push(RecordedCommand::Input {
                tick,
                actor_id: entity.id,
                throttle: control.throttle,
                brake: control.brake,
                steer: control.steer,
                gear: control.gear,
            });
        }
        self.ticks += 1;
        self.actor_ticks += snapshot.entities.len() as u64;
        self.events.step(snapshot);
        if self.ticks.is_multiple_of(u64::from(CHECKPOINT_INTERVAL)) {
            let Digest { state, events } = self.events.digest(snapshot);
            self.checkpoints.push(Checkpoint {
                tick: self.ticks,
                state,
                events,
            });
        }
        // Room is kept so that a step never has to be recorded by halves.
        let full = self.commands.len() + 2 * self.limits.max_actors >= self.limits.max_commands;
        // A replay of one more step may not take more than is allowed.
        let spent = self.actor_ticks + self.limits.max_actors as u64 > self.limits.max_actor_ticks;
        if self.ticks >= u64::from(self.limits.max_ticks) || full || spent {
            self.sealed = Some(self.events.digest(snapshot));
        }
    }

    /// The recording up to now. `snapshot` is the current one of the world.
    pub fn finish(&self, snapshot: &WorldSnapshot) -> Result<Recording, ReplayError> {
        if self.overflow {
            return Err(ReplayError::Limit {
                what: "commands",
                limit: self.limits.max_commands,
            });
        }
        let end = self
            .sealed
            .clone()
            .unwrap_or_else(|| self.events.digest(snapshot));
        let setup = self.setup.clone();
        Ok(Recording {
            format: FORMAT.to_string(),
            version: VERSION,
            app_version: APP_VERSION.to_string(),
            platform: platform(),
            seed: setup.seed,
            timestep_seconds: setup.timestep_seconds,
            vehicle: setup.vehicle,
            map: setup.map,
            obstacles: setup.obstacles,
            ticks: self.ticks,
            truncated: self.truncated,
            checkpoint_interval: CHECKPOINT_INTERVAL,
            commands: self.commands.clone(),
            checkpoints: self.checkpoints.clone(),
            end,
        })
    }

    fn push(&mut self, command: RecordedCommand) -> bool {
        if self.sealed.is_some() {
            self.truncated = true;
            return false;
        }
        if self.commands.len() >= self.limits.max_commands {
            self.overflow = true;
            return false;
        }
        self.commands.push(command);
        true
    }
}
