use serde::Serialize;
use sim_core::{Command, CommandOutcome, Event, InputCommand};
use sim_physics::Simulation;

use crate::format::Hasher;
use crate::{Digest, RecordedCommand, Recording};

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DivergenceKind {
    /// The state of the world differs.
    State,
    /// The state agrees but the events of the steps do not.
    Events,
    /// A recorded command was refused.
    Command,
}

/// The first place where a replay stopped agreeing with its recording.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Divergence {
    pub kind: DivergenceKind,
    /// Where it was noticed.
    pub tick: u64,
    /// The last checkpoint that agreed: the runs parted after it.
    pub last_matching_tick: u64,
    pub detail: String,
}

/// Feeds a recording to a world made as the recording says.
#[derive(Debug)]
pub struct Player {
    recording: Recording,
    /// Index of the next command.
    next: usize,
    /// Most vehicles that may be alive at once.
    max_actors: usize,
    /// Vehicles alive now, as the commands that were accepted left them.
    alive: usize,
    events: Hasher,
    checked: u32,
    last_match: u64,
    divergence: Option<Divergence>,
    /// Set once the end has been compared.
    end: Option<Digest>,
}

impl Player {
    /// `recording` must have passed [`Recording::check`], and `simulation` be
    /// new. The commands of the first tick are applied. No more than
    /// `max_actors` vehicles are ever alive, whatever the commands say.
    pub fn start(recording: Recording, simulation: &mut Simulation, max_actors: usize) -> Self {
        let mut player = Self {
            recording,
            next: 0,
            max_actors,
            alive: 0,
            events: Hasher::default(),
            checked: 0,
            last_match: 0,
            divergence: None,
            end: None,
        };
        player.apply_due(simulation);
        player
    }

    pub fn recording(&self) -> &Recording {
        &self.recording
    }

    pub fn finished(&self, simulation: &Simulation) -> bool {
        simulation.tick() >= self.recording.ticks
    }

    /// Checkpoints compared so far.
    pub fn checkpoints_checked(&self) -> u32 {
        self.checked
    }

    pub fn divergence(&self) -> Option<&Divergence> {
        self.divergence.as_ref()
    }

    /// The hashes of this run, to compare with `end` of the recording. Complete
    /// once finished.
    pub fn digest(&self, simulation: &Simulation) -> Digest {
        self.events.digest(&simulation.snapshot())
    }

    /// Runs one recorded step and returns its events; nothing once finished.
    /// It goes on after a divergence, which stays the first one found.
    pub fn step(&mut self, simulation: &mut Simulation) -> Vec<Event> {
        if self.finished(simulation) {
            self.conclude(simulation);
            return Vec::new();
        }
        let events = simulation.step();
        let snapshot = simulation.snapshot();
        self.events.step(&snapshot);
        let tick = simulation.tick();
        let interval = u64::from(self.recording.checkpoint_interval);
        if tick.is_multiple_of(interval) {
            let index = (tick / interval - 1) as usize;
            if let Some(checkpoint) = self.recording.checkpoints.get(index) {
                let expected = Digest {
                    state: checkpoint.state.clone(),
                    events: checkpoint.events.clone(),
                };
                let found = self.events.digest(&snapshot);
                self.compare(tick, &expected, &found);
                self.checked += 1;
            }
        }
        // After the comparison, as the recorder hashed before they came.
        self.apply_due(simulation);
        if self.finished(simulation) {
            self.conclude(simulation);
        }
        events
    }

    /// Compares the end of the run, once.
    pub fn conclude(&mut self, simulation: &Simulation) {
        if self.end.is_some() || !self.finished(simulation) {
            return;
        }
        let found = self.digest(simulation);
        let expected = self.recording.end.clone();
        self.compare(simulation.tick(), &expected, &found);
        self.end = Some(found);
    }

    fn compare(&mut self, tick: u64, expected: &Digest, found: &Digest) {
        if self.divergence.is_some() {
            return;
        }
        let kind = if expected.state != found.state {
            DivergenceKind::State
        } else if expected.events != found.events {
            DivergenceKind::Events
        } else {
            self.last_match = tick;
            return;
        };
        let (what, expected, found) = match kind {
            DivergenceKind::Events => ("events", &expected.events, &found.events),
            _ => ("state", &expected.state, &found.state),
        };
        self.divergence = Some(Divergence {
            kind,
            tick,
            last_matching_tick: self.last_match,
            detail: format!("{what} hash {found} instead of {expected}"),
        });
    }

    fn apply_due(&mut self, simulation: &mut Simulation) {
        let tick = simulation.tick();
        while let Some(&command) = self.recording.commands.get(self.next) {
            if command.tick() != tick {
                break;
            }
            self.next += 1;
            if matches!(command, RecordedCommand::Spawn { .. }) && self.alive >= self.max_actors {
                self.diverge(
                    tick,
                    "the recording holds more vehicles than allowed".to_string(),
                );
                continue;
            }
            let command = match command {
                RecordedCommand::Spawn { pose, .. } => Command::Spawn { pose },
                RecordedCommand::Destroy { actor_id, .. } => Command::Destroy { actor_id },
                RecordedCommand::Input {
                    actor_id,
                    throttle,
                    brake,
                    steer,
                    gear,
                    ..
                } => Command::Input(InputCommand {
                    tick,
                    actor_id,
                    throttle,
                    brake,
                    steer,
                    gear,
                }),
            };
            match simulation.apply(command) {
                Ok(CommandOutcome::Spawned { .. }) => self.alive += 1,
                // Only a command that was accepted changes the count.
                Ok(CommandOutcome::Destroyed { .. }) => {
                    self.alive = self.alive.saturating_sub(1);
                }
                Ok(CommandOutcome::InputQueued) => {}
                Err(error) => self.diverge(tick, error.to_string()),
            }
        }
    }

    fn diverge(&mut self, tick: u64, detail: String) {
        if self.divergence.is_none() {
            self.divergence = Some(Divergence {
                kind: DivergenceKind::Command,
                tick,
                last_matching_tick: self.last_match,
                detail,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use sim_core::WorldConfig;
    use sim_physics::{Scene, VehicleSpec};

    use super::*;
    use crate::{FORMAT, VERSION};

    fn recording(commands: serde_json::Value) -> Recording {
        let hash = "0".repeat(64);
        serde_json::from_value(serde_json::json!({
            "format": FORMAT, "version": VERSION, "app_version": crate::APP_VERSION,
            "platform": crate::platform(), "seed": 1, "timestep_seconds": 1.0 / 60.0,
            "vehicle": "sedan", "ticks": 2, "truncated": false, "checkpoint_interval": 60,
            "commands": commands, "checkpoints": [],
            "end": {"state": hash, "events": hash},
        }))
        .unwrap()
    }

    fn spawn(x: f64) -> serde_json::Value {
        serde_json::json!({"type": "spawn", "tick": 0, "pose": {"x": x, "y": 0.0, "z": 0.9, "yaw": 0.0}})
    }

    #[test]
    fn the_actor_limit_holds_even_for_a_recording_that_was_not_checked() {
        let mut simulation = Simulation::new(
            WorldConfig::new(1),
            VehicleSpec::default(),
            &Scene::default(),
        )
        .unwrap();
        let commands = serde_json::json!([spawn(0.0), spawn(20.0), spawn(40.0)]);
        let player = Player::start(recording(commands), &mut simulation, 2);
        assert_eq!(player.alive, 2);
        assert_eq!(player.divergence().unwrap().kind, DivergenceKind::Command);
    }

    #[test]
    fn a_refused_removal_does_not_free_a_place() {
        let mut simulation = Simulation::new(
            WorldConfig::new(1),
            VehicleSpec::default(),
            &Scene::default(),
        )
        .unwrap();
        let bogus = serde_json::json!({"type": "destroy", "tick": 0, "actor_id": 77});
        let commands = serde_json::json!([spawn(0.0), bogus, spawn(20.0)]);
        let player = Player::start(recording(commands), &mut simulation, 2);
        assert_eq!(player.alive, 2);
        let commands = serde_json::json!([
            spawn(0.0),
            spawn(20.0),
            {"type": "destroy", "tick": 0, "actor_id": 77},
            spawn(40.0)
        ]);
        let mut simulation = Simulation::new(
            WorldConfig::new(1),
            VehicleSpec::default(),
            &Scene::default(),
        )
        .unwrap();
        let player = Player::start(recording(commands), &mut simulation, 2);
        assert_eq!(player.alive, 2);
    }
}
