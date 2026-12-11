//! Physical bodies for the traffic near managed vehicles, and what happens to a
//! traffic vehicle that one of them hits.
//!
//! Traffic stays a set of lane agents. This module only decides *which* of them
//! need a rigid body (those near a managed vehicle, with hysteresis), says where
//! each body must be this step, and turns the contacts the physics engine
//! reports into wrecks. It knows nothing about the engine: the caller moves the
//! bodies (see `sim-api`).
//!
//! The rule for a hit, in short: a traffic vehicle that a managed vehicle
//! touches with at least [`LodConfig::impulse_threshold`] leaves its lane at
//! once and becomes a *wreck*: the body is free and physics moves it, the lane
//! agent and its junction reservation are gone, and followers brake for it as
//! for any obstacle. After [`LodConfig::wreck_seconds`] it is removed and
//! another vehicle takes its place elsewhere. `docs/TRAFFIC_MODEL.md` has the why.

use std::collections::{BTreeSet, VecDeque};

use super::{ACTOR_RANGE, Traffic, TrafficError, release};
use crate::idm::IdmParams;
use sim_map::LaneId;

/// Half the height of the box of a traffic body, in metres. The box stands on
/// the road, so its centre is this far above it.
pub const BODY_HALF_HEIGHT: f64 = 0.7;
/// Mass of a traffic body, in kilograms.
pub const BODY_MASS_KG: f64 = 1_200.0;
/// Most bodies, wrecks included, that a configuration may allow.
pub const MAX_BODIES: usize = 256;
/// Most collisions a configuration may keep.
pub const MAX_COLLISION_HISTORY: usize = 10_000;

/// When traffic has bodies and what a hit does. Radii are measured on the
/// ground, from the centre of a traffic vehicle to the centre of a managed one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodConfig {
    /// A traffic vehicle gets a body when it is this near a managed vehicle,
    /// in metres: 5 to 200.
    pub near: f64,
    /// It loses the body when it is farther than this from every one, in
    /// metres: more than `near` by at least 1, up to 400. The difference is the
    /// hysteresis that keeps bodies from flapping at the edge.
    pub far: f64,
    /// How long a wreck stays, in seconds: 1 to 120.
    pub wreck_seconds: f64,
    /// Smallest impulse, in newton seconds, that counts as a hit: 1 to 1e6.
    /// A 1 200 kg car at 1 m/s against an immovable one gives about 1 200.
    pub impulse_threshold: f64,
    /// Most bodies at once, wrecks included: 1 to [`MAX_BODIES`]. Nearer
    /// vehicles get them first.
    pub max_bodies: usize,
    /// Collisions kept for [`Traffic::collisions`]: 1 to [`MAX_COLLISION_HISTORY`].
    pub max_history: usize,
}

impl Default for LodConfig {
    fn default() -> Self {
        Self {
            near: 40.0,
            far: 60.0,
            wreck_seconds: 10.0,
            impulse_threshold: 300.0,
            max_bodies: 64,
            max_history: 256,
        }
    }
}

impl LodConfig {
    pub fn validate(&self) -> Result<(), TrafficError> {
        let bad = |what| Err(TrafficError::InvalidParameter(what));
        if !(self.near.is_finite() && (5.0..=200.0).contains(&self.near)) {
            return bad("near radius");
        }
        if !(self.far.is_finite() && self.far >= self.near + 1.0 && self.far <= 400.0) {
            return bad("far radius");
        }
        if !(self.wreck_seconds.is_finite() && (1.0..=120.0).contains(&self.wreck_seconds)) {
            return bad("wreck seconds");
        }
        if !(self.impulse_threshold.is_finite() && (1.0..=1.0e6).contains(&self.impulse_threshold))
        {
            return bad("impulse threshold");
        }
        if !(1..=MAX_BODIES).contains(&self.max_bodies) {
            return bad("max bodies");
        }
        if !(1..=MAX_COLLISION_HISTORY).contains(&self.max_history) {
            return bad("collision history");
        }
        Ok(())
    }
}

/// Where a body must be this step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyDrive {
    /// Moved to this pose by the end of the step: the centre of the vehicle,
    /// with `z` at the centre of the box.
    Follow { x: f64, y: f64, z: f64, yaw: f64 },
    /// A wreck: physics moves it, from where it is.
    Wreck,
}

/// A body that must exist this step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrafficBody {
    /// The id of the traffic vehicle.
    pub id: u64,
    pub half_extents: [f64; 3],
    pub drive: BodyDrive,
}

/// A managed vehicle touched a body, as the physics engine reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyContact {
    pub body_id: u64,
    /// Id of the managed actor in its world.
    pub actor_id: u64,
    pub impulse: f64,
}

/// Where a body is after the step; `z` is the centre of the box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyState {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub vx: f64,
    pub vy: f64,
}

/// A hit of a managed vehicle on a traffic vehicle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrafficCollision {
    /// Steps the traffic had taken when the physics step that found it ran.
    pub tick: u64,
    pub traffic_id: u64,
    pub actor_id: u64,
    pub impulse: f64,
}

#[derive(Debug, Clone)]
pub(super) struct Wreck {
    pub id: u64,
    pub lane: usize,
    pub distance: f64,
    pub params: IdmParams,
    /// Centre, with `z` the height of the road under it.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub vx: f64,
    pub vy: f64,
    pub ticks_left: u64,
}

impl Wreck {
    pub fn speed(&self) -> f64 {
        self.vx.hypot(self.vy)
    }
}

/// Everything about bodies that a [`Traffic`] keeps.
#[derive(Debug, Default)]
pub(super) struct Bodies {
    pub config: Option<LodConfig>,
    /// Ids of the lane agents that have a body.
    pub with_body: BTreeSet<u64>,
    /// Ordered by id.
    pub wrecks: Vec<Wreck>,
    /// Pairs (traffic id, actor id) that were at or over the threshold in the
    /// last step, so that a long contact is one collision.
    pub hits: BTreeSet<(u64, u64)>,
    pub collisions: VecDeque<TrafficCollision>,
    pub collisions_total: u64,
}

impl Traffic {
    /// Turns on bodies for the traffic near managed vehicles. Replaces an
    /// earlier configuration; bodies already there are kept.
    pub fn enable_lod(&mut self, config: LodConfig) -> Result<(), TrafficError> {
        config.validate()?;
        self.bodies.config = Some(config);
        Ok(())
    }

    pub fn lod(&self) -> Option<&LodConfig> {
        self.bodies.config.as_ref()
    }

    /// Lane vehicles that have a body now.
    pub fn body_count(&self) -> usize {
        self.bodies.with_body.len()
    }

    pub fn wreck_count(&self) -> usize {
        self.bodies.wrecks.len()
    }

    /// Whether the vehicle `id` has a body.
    pub fn has_body(&self, id: u64) -> bool {
        self.bodies.with_body.contains(&id) || self.bodies.wrecks.iter().any(|w| w.id == id)
    }

    /// The most recent collisions, oldest first.
    pub fn collisions(&self) -> &VecDeque<TrafficCollision> {
        &self.bodies.collisions
    }

    /// Collisions since the traffic began, those dropped from the history included.
    pub fn collisions_total(&self) -> u64 {
        self.bodies.collisions_total
    }

    /// Decides which vehicles have a body and where each must be at the end of
    /// this step, given the managed vehicles as they are now. Bodies are
    /// listed by id. Call it before the physics step, and [`Traffic::apply_bodies`]
    /// after it, both before [`Traffic::step`].
    pub fn body_targets(&mut self, managed: &[crate::ExternalActor]) -> Vec<TrafficBody> {
        let Some(config) = self.bodies.config else {
            return Vec::new();
        };
        let alive: BTreeSet<u64> = self.agents.iter().map(|a| a.id).collect();
        self.bodies.with_body.retain(|id| alive.contains(id));
        let room = config.max_bodies.saturating_sub(self.bodies.wrecks.len());

        // Distance to the nearest managed vehicle, for those that may matter.
        let mut near: Vec<(f64, u64)> = Vec::new();
        let mut keep = BTreeSet::new();
        if !managed.is_empty() {
            for agent in &self.agents {
                let at = self.net.pose(agent.lane, agent.u);
                let distance = managed
                    .iter()
                    .map(|m| (m.x - at.x).hypot(m.y - at.y))
                    .fold(f64::INFINITY, f64::min);
                if self.bodies.with_body.contains(&agent.id) {
                    if distance <= config.far {
                        near.push((distance, agent.id));
                        keep.insert(agent.id);
                    }
                } else if distance <= config.near {
                    near.push((distance, agent.id));
                }
            }
        }
        // Nearer first; ties by id. Those that already have a body come first
        // among the kept so that they are not displaced by new ones.
        near.sort_by(|a, b| {
            keep.contains(&b.1)
                .cmp(&keep.contains(&a.1))
                .then(a.0.total_cmp(&b.0))
                .then(a.1.cmp(&b.1))
        });
        near.truncate(room);
        self.bodies.with_body = near.into_iter().map(|(_, id)| id).collect();

        let dt = self.dt;
        let mut bodies: Vec<TrafficBody> = self
            .agents
            .iter()
            .filter(|a| self.bodies.with_body.contains(&a.id))
            .map(|agent| {
                // Where the agent will be at the end of this step, if it keeps
                // its speed: the body is moved there, so that it has the
                // agent's velocity when it is hit.
                let ahead = (agent.u + agent.speed * dt).min(self.net.lanes[agent.lane].length);
                let at = self.net.pose(agent.lane, ahead);
                TrafficBody {
                    id: agent.id,
                    half_extents: [
                        agent.params.length / 2.0,
                        agent.params.width / 2.0,
                        BODY_HALF_HEIGHT,
                    ],
                    drive: BodyDrive::Follow {
                        x: at.x,
                        y: at.y,
                        z: at.z + BODY_HALF_HEIGHT,
                        yaw: at.yaw,
                    },
                }
            })
            .collect();
        bodies.extend(self.bodies.wrecks.iter().map(|w| TrafficBody {
            id: w.id,
            half_extents: [
                w.params.length / 2.0,
                w.params.width / 2.0,
                BODY_HALF_HEIGHT,
            ],
            drive: BodyDrive::Wreck,
        }));
        bodies.sort_by_key(|b| b.id);
        bodies
    }

    /// Takes in what the physics step did: moves the wrecks to where their
    /// bodies are, makes a wreck of every vehicle that a managed vehicle hit,
    /// and removes the wrecks whose time is up. `contacts` and `states` come
    /// from the step that followed [`Traffic::body_targets`].
    pub fn apply_bodies(&mut self, contacts: &[BodyContact], states: &[BodyState]) {
        let Some(config) = self.bodies.config else {
            return;
        };
        for wreck in &mut self.bodies.wrecks {
            if let Some(s) = states.iter().find(|s| s.id == wreck.id) {
                wreck.x = s.x;
                wreck.y = s.y;
                wreck.z = s.z - BODY_HALF_HEIGHT;
                wreck.yaw = s.yaw;
                wreck.vx = s.vx;
                wreck.vy = s.vy;
            }
            wreck.ticks_left = wreck.ticks_left.saturating_sub(1);
        }
        let mut hits = BTreeSet::new();
        for contact in contacts {
            if contact.impulse < config.impulse_threshold {
                continue;
            }
            let pair = (contact.body_id, contact.actor_id);
            hits.insert(pair);
            let fresh = !self.bodies.hits.contains(&pair);
            let is_wreck = self.bodies.wrecks.iter().any(|w| w.id == contact.body_id);
            if is_wreck {
                if fresh {
                    self.log(contact);
                }
            } else if self.bodies.with_body.contains(&contact.body_id) {
                let state = states.iter().find(|s| s.id == contact.body_id);
                self.wreck(contact.body_id, config, state);
                self.log(contact);
            }
        }
        self.bodies.hits = hits;
        self.bodies.wrecks.retain(|w| w.ticks_left > 0);
    }

    fn log(&mut self, contact: &BodyContact) {
        let Some(config) = self.bodies.config else {
            return;
        };
        self.bodies.collisions_total += 1;
        self.bodies.collisions.push_back(TrafficCollision {
            tick: self.tick,
            traffic_id: contact.body_id,
            actor_id: contact.actor_id,
            impulse: contact.impulse,
        });
        while self.bodies.collisions.len() > config.max_history {
            self.bodies.collisions.pop_front();
        }
    }

    /// Takes the lane agent `id` off its lane, gives back its junction
    /// reservation and leaves a wreck where its body is.
    fn wreck(&mut self, id: u64, config: LodConfig, state: Option<&BodyState>) {
        let Some(index) = self.agents.iter().position(|a| a.id == id) else {
            return;
        };
        let mut agent = self.agents.remove(index);
        if agent.held.is_some() {
            release(&mut self.junctions, &mut agent);
        }
        self.bodies.with_body.remove(&id);
        let at = self.net.pose(agent.lane, agent.u);
        let (x, y, z, yaw, vx, vy) = match state {
            Some(s) => (s.x, s.y, s.z - BODY_HALF_HEIGHT, s.yaw, s.vx, s.vy),
            None => {
                let (sin, cos) = at.yaw.sin_cos();
                (
                    at.x,
                    at.y,
                    at.z,
                    at.yaw,
                    agent.speed * cos,
                    agent.speed * sin,
                )
            }
        };
        let ticks = (config.wreck_seconds / self.dt).round().max(1.0) as u64;
        let wreck = Wreck {
            id,
            lane: agent.lane,
            distance: agent.u,
            params: agent.params,
            x,
            y,
            z,
            yaw,
            vx,
            vy,
            ticks_left: ticks,
        };
        let at = self.bodies.wrecks.partition_point(|w| w.id < id);
        self.bodies.wrecks.insert(at, wreck);
    }

    /// `(bumper gap, speed along the heading)` of the nearest wreck that vehicle
    /// `i` would drive into: ahead of it and overlapping its lane sideways,
    /// whatever way the wreck is turned.
    pub(super) fn wreck_leader(
        &self,
        me: &sim_core::Pose,
        params: &IdmParams,
    ) -> Option<(f64, f64)> {
        let (sin, cos) = me.yaw.sin_cos();
        let half = params.length / 2.0;
        let mut nearest: Option<(f64, f64)> = None;
        for wreck in &self.bodies.wrecks {
            let (dx, dy) = (wreck.x - me.x, wreck.y - me.y);
            if dx.abs() > ACTOR_RANGE || dy.abs() > ACTOR_RANGE {
                continue;
            }
            let ahead = dx * cos + dy * sin;
            let aside = -dx * sin + dy * cos;
            let turn = wreck.yaw - me.yaw;
            let (s, c) = (turn.sin().abs(), turn.cos().abs());
            let (wl, ww) = (wreck.params.length / 2.0, wreck.params.width / 2.0);
            let along = c * wl + s * ww;
            let across = s * wl + c * ww;
            if ahead > 0.0 && aside.abs() < params.width / 2.0 + across {
                let gap = ahead - half - along;
                if nearest.is_none_or(|(best, _)| gap < best) {
                    nearest = Some((gap, (wreck.vx * cos + wreck.vy * sin).max(0.0)));
                }
            }
        }
        nearest
    }

    pub(super) fn wreck_lane(&self, wreck: &Wreck) -> LaneId {
        self.net.lanes[wreck.lane].id.clone()
    }
}
