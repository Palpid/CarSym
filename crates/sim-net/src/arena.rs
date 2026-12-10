//! The local physics of a node: its own vehicle and a replica of the remote one.
//!
//! The core has no kinematic body that an outside source can place, so the
//! replica is an ordinary vehicle of the same kind. It is steered with the
//! controls its owner reports, which keeps it close while both run the same
//! deterministic physics, and it is respawned at the owner's reported pose when
//! it strays. A respawn restarts it at rest: the core offers no way to give a
//! vehicle a speed. That is the reason a replica is only approximate after a
//! contact, and it is stated in the report.

use sim_api::vehicle_spec;
use sim_core::{
    Command, CommandOutcome, Control, EntityId, EntitySnapshot, Event, InputCommand, Pose,
    SimError, WorldConfig,
};
use sim_physics::{Scene, Simulation};

use crate::protocol::VehicleState;

pub struct Arena {
    sim: Simulation,
    pub own: EntityId,
    pub replica: Option<EntityId>,
    last_own_control: Option<Control>,
    last_replica_control: Option<Control>,
}

impl Arena {
    /// A flat world with the node's own vehicle standing at `(x, y)` facing `yaw`.
    pub fn new(seed: u64, x: f64, y: f64, yaw: f64) -> Result<Self, SimError> {
        let mut sim = Simulation::new(WorldConfig::new(seed), vehicle_spec(), &Scene::default())
            .map_err(|_| SimError::InvalidPose)?;
        let own = spawn(&mut sim, x, y, yaw)?;
        Ok(Self {
            sim,
            own,
            replica: None,
            last_own_control: None,
            last_replica_control: None,
        })
    }

    pub fn tick(&self) -> u64 {
        self.sim.tick()
    }

    pub fn entity(&self, id: EntityId) -> Option<EntitySnapshot> {
        self.sim
            .snapshot()
            .entities
            .into_iter()
            .find(|e| e.id == id)
    }

    /// Puts the replica at `(x, y)` facing `yaw`, replacing the previous one.
    /// Returns false when it does not fit there (it overlaps the own vehicle).
    pub fn place_replica(&mut self, x: f64, y: f64, yaw: f64) -> bool {
        if let Some(old) = self.replica.take() {
            let _ = self.sim.apply(Command::Destroy { actor_id: old });
        }
        self.last_replica_control = None;
        match spawn(&mut self.sim, x, y, yaw) {
            Ok(id) => {
                self.replica = Some(id);
                true
            }
            Err(_) => false,
        }
    }

    pub fn remove_replica(&mut self) {
        if let Some(old) = self.replica.take() {
            let _ = self.sim.apply(Command::Destroy { actor_id: old });
        }
    }

    pub fn drive_own(&mut self, control: Control) {
        if self.last_own_control != Some(control) {
            self.last_own_control = Some(control);
            self.input(self.own, control);
        }
    }

    pub fn drive_replica(&mut self, state: &VehicleState) {
        let Some(id) = self.replica else { return };
        let control = Control {
            throttle: f64::from(state.throttle),
            brake: f64::from(state.brake),
            steer: f64::from(state.steer),
            gear: state.gear,
        };
        if self.last_replica_control != Some(control) {
            self.last_replica_control = Some(control);
            self.input(id, control);
        }
    }

    fn input(&mut self, actor_id: EntityId, c: Control) {
        let command = Command::Input(InputCommand {
            tick: self.sim.tick(),
            actor_id,
            throttle: c.throttle.clamp(0.0, 1.0),
            brake: c.brake.clamp(0.0, 1.0),
            steer: c.steer.clamp(-1.0, 1.0),
            gear: c.gear,
        });
        // A refused input leaves the previous one in force; there is nothing better to do.
        let _ = self.sim.apply(command);
    }

    /// One step. Returns whether the own vehicle began touching the replica.
    pub fn step(&mut self) -> bool {
        let events = self.sim.step();
        let Some(replica) = self.replica else {
            return false;
        };
        events.iter().any(|event| {
            matches!(event, Event::Collision { actor_id, other, .. }
                if involves(*actor_id, other, self.own, replica))
        })
    }
}

fn involves(
    actor: EntityId,
    other: &sim_core::CollisionTarget,
    own: EntityId,
    replica: EntityId,
) -> bool {
    let sim_core::CollisionTarget::Actor { actor_id } = other else {
        return false;
    };
    (actor == own && *actor_id == replica) || (actor == replica && *actor_id == own)
}

fn spawn(sim: &mut Simulation, x: f64, y: f64, yaw: f64) -> Result<EntityId, SimError> {
    let pose: Pose = sim.resting_pose(x, y, yaw, None);
    match sim.apply(Command::Spawn { pose })? {
        CommandOutcome::Spawned { actor_id } => Ok(actor_id),
        _ => Err(SimError::InvalidPose),
    }
}
