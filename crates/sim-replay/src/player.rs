use serde::Serialize;
use sim_core::{Command, Event, InputCommand};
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
    events: Hasher,
    checked: u32,
    last_match: u64,
    divergence: Option<Divergence>,
    /// Set once the end has been compared.
    end: Option<Digest>,
}

impl Player {
    /// `recording` must have passed [`Recording::check`], and `simulation` be
    /// new. The commands of the first tick are applied.
    pub fn start(recording: Recording, simulation: &mut Simulation) -> Self {
        let mut player = Self {
            recording,
            next: 0,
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
            if let Err(error) = simulation.apply(command)
                && self.divergence.is_none()
            {
                self.divergence = Some(Divergence {
                    kind: DivergenceKind::Command,
                    tick,
                    last_matching_tick: self.last_match,
                    detail: error.to_string(),
                });
            }
        }
    }
}
