use std::collections::VecDeque;

mod bodies;
mod demand_control;

pub use bodies::{
    BODY_HALF_HEIGHT, BODY_MASS_KG, BodyContact, BodyDrive, BodyState, LodConfig, MAX_BODIES,
    MAX_COLLISION_HISTORY, TrafficBody, TrafficCollision,
};
pub use demand_control::MANAGED_CLEAR;

use sim_core::{Pose, SimRng};
use sim_map::{LaneGraph, LaneId, MapError};

use crate::idm::{self, IdmParams, unit};
use crate::network::Network;
use crate::signals::{SignalConfig, SignalHead, SignalSettings, SignalState, Signals};

/// Most vehicles one [`Traffic`] holds.
pub const MAX_VEHICLES: usize = 4_096;

/// How far ahead a vehicle looks for a leader, in metres.
const LOOKAHEAD: f64 = 120.0;
/// Lanes a vehicle has chosen ahead of the one it is on.
const ROUTE_LENGTH: usize = 3;
/// Shortest lane that traffic is placed on, in metres.
const MIN_SPAWN_LANE: f64 = 12.0;
/// Free road a new vehicle needs behind it, in metres.
const CLEAR_BEHIND: f64 = 35.0;
const RESPAWN_ATTEMPTS: usize = 8;
const RESPAWNS_PER_TICK: usize = 2;
/// Distance kept from the end of a lane when placing a vehicle, in metres.
const END_MARGIN: f64 = 1.0;
/// Room, in metres, that a vehicle stopping at a line may stop short of where it aims.
const STOP_SLACK: f64 = 0.5;
/// Longest timestep accepted, in seconds.
const MAX_TIMESTEP: f64 = 0.1;
/// Other actors farther than this from a vehicle are not considered, in metres.
const ACTOR_RANGE: f64 = LOOKAHEAD;
/// Sideways distance within which an actor ahead counts as in line, in metres.
const ACTOR_LATERAL: f64 = 1.8;

/// The phases of one step, in order.
#[derive(Debug, Clone, Copy)]
enum Phase {
    Demand,
    Respawn,
    Order,
    Junctions,
    Following,
    Advance,
}

/// Wall-clock time per phase, summed over the steps taken with
/// [`Traffic::step_timed`]. A benchmark aid; it never affects the simulation.
#[derive(Debug, Clone, Copy, Default)]
pub struct StepProfile {
    pub steps: u64,
    /// Demand control, including removing a vehicle.
    pub demand: std::time::Duration,
    /// Replacing vehicles that left the map.
    pub respawn: std::time::Duration,
    /// Ordering the vehicles of each lane.
    pub order: std::time::Duration,
    /// Junction reservations and the signal checks they make.
    pub junctions: std::time::Duration,
    /// Neighbour lookup, junction stop lines, signals, wrecks, other actors
    /// and the IDM acceleration of every vehicle.
    pub following: std::time::Duration,
    /// Integration, lane changes at lane ends and removal of vehicles that left.
    pub advance: std::time::Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum TrafficError {
    #[error(transparent)]
    Map(#[from] MapError),
    #[error("the timestep must be a finite number of seconds in (0, {MAX_TIMESTEP}]")]
    InvalidTimestep,
    #[error("{requested} vehicles exceed the limit of {max}")]
    TooMany { requested: usize, max: usize },
    #[error("the map has no lane to put traffic on")]
    NoRoads,
    #[error("the map has room for {placed} of the {requested} vehicles")]
    NoRoom { requested: usize, placed: usize },
    #[error("invalid vehicle parameter `{0}`")]
    InvalidParameter(&'static str),
    #[error("the map has no drivable lane {0}")]
    UnknownLane(LaneId),
    #[error("the position or speed is outside the lane or not finite")]
    InvalidPosition,
    #[error("the vehicle would overlap another one")]
    Overlap,
    #[error("the map has no junction `{0}` with incoming lanes")]
    UnknownJunction(String),
    #[error("the map has no junction to put signals on")]
    NoJunctions,
    #[error("invalid demand profile: {0}")]
    InvalidDemand(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrafficConfig {
    pub seed: u64,
    /// Vehicles kept alive: one that leaves the map is replaced.
    pub vehicles: usize,
    /// Length of one step; the core's is 1/60 s.
    pub timestep_seconds: f64,
}

impl TrafficConfig {
    pub fn new(seed: u64, vehicles: usize) -> Self {
        Self {
            seed,
            vehicles,
            timestep_seconds: 1.0 / 60.0,
        }
    }
}

/// Another actor of the world, such as the player's car. Traffic brakes for it
/// when it is ahead of a vehicle, in line with it and heading the same way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExternalActor {
    pub x: f64,
    pub y: f64,
    pub yaw: f64,
    /// Ground speed in m/s.
    pub speed: f64,
    pub length: f64,
    pub width: f64,
}

/// What a vehicle looks like from outside.
#[derive(Debug, Clone, PartialEq)]
pub struct TrafficVehicle {
    /// Never reused within one [`Traffic`].
    pub id: u64,
    pub lane: LaneId,
    /// The junction whose connecting lane the vehicle is on.
    pub junction: Option<String>,
    /// Distance travelled along the lane, to the vehicle's centre, in metres.
    pub distance: f64,
    /// Centre of the vehicle on the lane centreline; `z` is the road height.
    pub pose: Pose,
    pub speed: f64,
    pub acceleration: f64,
    pub length: f64,
    pub width: f64,
    pub desired_speed: f64,
    pub status: VehicleStatus,
    /// Whether it has a physical body now (see [`LodConfig`]).
    pub body: bool,
}

/// What a vehicle is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleStatus {
    /// An agent on its lane.
    Driving,
    /// Hit by a managed vehicle: off its lane, moved by physics, an obstacle
    /// for a while.
    Wrecked,
}

#[derive(Debug, Clone)]
struct Agent {
    id: u64,
    params: IdmParams,
    lane: usize,
    /// Distance of the centre from the start of `lane`.
    u: f64,
    speed: f64,
    accel: f64,
    /// Lanes chosen ahead.
    route: VecDeque<usize>,
    /// Roads still to take, from the caller; random choices follow once empty.
    plan: VecDeque<String>,
    /// The junction this vehicle has the right of way in.
    held: Option<usize>,
    /// The connecting lane it holds it for.
    via: usize,
    /// Whether it has entered the junction it holds.
    entered: bool,
    /// Tick at which it started asking for the junction ahead, and has not got it.
    asking_since: Option<u64>,
}

#[derive(Debug, Clone, Default)]
struct JunctionState {
    /// The connecting lanes that holders are on or bound for, with how many
    /// vehicles hold each. Lanes that do not conflict (see
    /// [`Network::conflicts`]) are in use at the same time.
    active: Vec<(usize, u32)>,
}

impl JunctionState {
    /// Whether a vehicle may use `connector` now, given what is in use.
    fn admits(&self, net: &Network, connector: usize) -> bool {
        self.active
            .iter()
            .all(|&(c, _)| c == connector || !net.conflict(c, connector))
    }

    fn take(&mut self, connector: usize) {
        match self.active.iter_mut().find(|(c, _)| *c == connector) {
            Some((_, n)) => *n += 1,
            None => {
                self.active.push((connector, 1));
                self.active.sort_unstable();
            }
        }
    }

    fn give_back(&mut self, connector: usize) {
        if let Some(at) = self.active.iter().position(|(c, _)| *c == connector) {
            self.active[at].1 -= 1;
            if self.active[at].1 == 0 {
                self.active.remove(at);
            }
        }
    }
}

/// The traffic of one map.
pub struct Traffic {
    net: Network,
    agents: Vec<Agent>,
    junctions: Vec<JunctionState>,
    signals: Option<Signals>,
    bodies: bodies::Bodies,
    demand: Option<demand_control::DemandControl>,
    spawnable: Vec<usize>,
    rng: SimRng,
    seed: u64,
    dt: f64,
    tick: u64,
    next_id: u64,
    target: usize,
    despawned: u64,
    /// Scratch: the agents of each lane by distance, and each agent's rank in it.
    by_lane: Vec<Vec<usize>>,
    rank: Vec<usize>,
}

impl std::fmt::Debug for Traffic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Traffic")
            .field("tick", &self.tick)
            .field("vehicles", &self.agents.len())
            .finish_non_exhaustive()
    }
}

impl Traffic {
    /// Traffic of `config.vehicles` vehicles at rest on the lanes of `graph`,
    /// spread over the lanes that are not part of a junction.
    pub fn new(graph: &LaneGraph, config: TrafficConfig) -> Result<Self, TrafficError> {
        if config.vehicles > MAX_VEHICLES {
            return Err(TrafficError::TooMany {
                requested: config.vehicles,
                max: MAX_VEHICLES,
            });
        }
        let mut traffic = Self::empty(graph, config.seed, config.timestep_seconds)?;
        traffic.target = config.vehicles;
        traffic.populate(config.vehicles)?;
        Ok(traffic)
    }

    /// Traffic without vehicles, for placing them one by one with
    /// [`Traffic::spawn_at`]. It keeps no target count, so nothing is replaced.
    pub fn empty(
        graph: &LaneGraph,
        seed: u64,
        timestep_seconds: f64,
    ) -> Result<Self, TrafficError> {
        if !(timestep_seconds.is_finite()
            && timestep_seconds > 0.0
            && timestep_seconds <= MAX_TIMESTEP)
        {
            return Err(TrafficError::InvalidTimestep);
        }
        let net = Network::build(graph)?;
        let spawnable = (0..net.lanes.len())
            .filter(|&l| net.lanes[l].junction.is_none() && net.lanes[l].length >= MIN_SPAWN_LANE)
            .collect();
        Ok(Self {
            junctions: vec![JunctionState::default(); net.junctions.len()],
            signals: None,
            bodies: bodies::Bodies::default(),
            demand: None,
            by_lane: vec![Vec::new(); net.lanes.len()],
            net,
            agents: Vec::new(),
            spawnable,
            rng: SimRng::new(seed),
            seed,
            dt: timestep_seconds,
            tick: 0,
            next_id: 1,
            target: 0,
            despawned: 0,
            rank: Vec::new(),
        })
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Steps taken so far.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn vehicle_count(&self) -> usize {
        self.agents.len()
    }

    /// Vehicles that reached the end of a road with no continuation.
    pub fn despawned(&self) -> u64 {
        self.despawned
    }

    /// Puts fixed-time signals on the junctions of the map, replacing any it had.
    /// They run from the step count, so enabling them at a later step is the
    /// same as having had them from the start.
    pub fn enable_signals(&mut self, config: &SignalConfig) -> Result<(), TrafficError> {
        self.signals = Some(Signals::build(&self.net, self.dt, config)?);
        Ok(())
    }

    /// Takes the signals away.
    pub fn disable_signals(&mut self) {
        self.signals = None;
    }

    /// The timings of the signals in force, if there are any.
    pub fn signal_settings(&self) -> Option<SignalSettings> {
        self.signals.as_ref().map(Signals::settings)
    }

    /// Every signal with its state now, ordered by lane.
    pub fn signal_heads(&self) -> Vec<SignalHead> {
        self.signals
            .as_ref()
            .map_or_else(Vec::new, |s| s.heads(&self.net, self.tick))
    }

    /// What the signal at the end of `lane` shows now, if it has one.
    pub fn signal_state(&self, lane: &LaneId) -> Option<SignalState> {
        let index = self.net.lanes.binary_search_by(|l| l.id.cmp(lane)).ok()?;
        self.signals.as_ref()?.state(index, self.tick)
    }

    fn populate(&mut self, count: usize) -> Result<(), TrafficError> {
        if count == 0 {
            return Ok(());
        }
        if self.spawnable.is_empty() {
            return Err(TrafficError::NoRoads);
        }
        // Fisher-Yates, so that the first lanes to fill are not always the same.
        let mut order = self.spawnable.clone();
        for i in (1..order.len()).rev() {
            order.swap(i, (self.rng.next_u64() % (i as u64 + 1)) as usize);
        }
        let mut free_from = vec![0.0; order.len()];
        for placed in 0..count {
            let params = IdmParams::sample(&mut self.rng);
            let jitter = unit(&mut self.rng) * 3.0;
            let slot = (0..order.len())
                .map(|k| (placed + k) % order.len())
                .find(|&slot| {
                    let u = free_from[slot] + params.length / 2.0 + jitter;
                    u + params.length / 2.0 <= self.net.lanes[order[slot]].length - END_MARGIN
                });
            let Some(slot) = slot else {
                return Err(TrafficError::NoRoom {
                    requested: count,
                    placed,
                });
            };
            let u = free_from[slot] + params.length / 2.0 + jitter;
            free_from[slot] = u + params.length / 2.0 + params.min_gap;
            self.insert(order[slot], u, 0.0, params, VecDeque::new());
        }
        Ok(())
    }

    /// Puts a vehicle `distance` metres from the start of `lane`, which must be
    /// free. `road_plan` lists the roads to take next; once it cannot be
    /// followed, or is used up, the vehicle chooses at random.
    pub fn spawn_at(
        &mut self,
        lane: &LaneId,
        distance: f64,
        speed: f64,
        params: IdmParams,
        road_plan: &[String],
    ) -> Result<u64, TrafficError> {
        params.validate()?;
        let index = self
            .net
            .lanes
            .binary_search_by(|l| l.id.cmp(lane))
            .map_err(|_| TrafficError::UnknownLane(lane.clone()))?;
        let length = self.net.lanes[index].length;
        if !(distance.is_finite() && (0.0..=length).contains(&distance))
            || !(speed.is_finite() && speed >= 0.0)
        {
            return Err(TrafficError::InvalidPosition);
        }
        let overlaps = self.agents.iter().any(|a| {
            a.lane == index && (a.u - distance).abs() < (a.params.length + params.length) / 2.0
        });
        if overlaps {
            return Err(TrafficError::Overlap);
        }
        let mut plan: VecDeque<String> = road_plan.iter().cloned().collect();
        if plan.front() == Some(&lane.road) {
            plan.pop_front();
        }
        Ok(self.insert(index, distance, speed, params, plan))
    }

    fn insert(
        &mut self,
        lane: usize,
        u: f64,
        speed: f64,
        params: IdmParams,
        plan: VecDeque<String>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut agent = Agent {
            id,
            params,
            lane,
            u,
            speed,
            accel: 0.0,
            route: VecDeque::new(),
            plan,
            held: None,
            via: lane,
            entered: false,
            asking_since: None,
        };
        if let Some(j) = self.net.lanes[lane].junction {
            agent.held = Some(j);
            agent.entered = true;
            self.junctions[j].take(lane);
        }
        extend_route(&self.net, &mut self.rng, &mut agent);
        self.agents.push(agent);
        id
    }

    /// Advances every vehicle by one timestep. `actors` are the other things on
    /// the road, such as the player's car, as they are at the start of the step.
    pub fn step(&mut self, actors: &[ExternalActor]) {
        self.run_step(actors, &mut |_| {});
    }

    /// Like [`Traffic::step`], and adds to `profile` the wall-clock time each
    /// phase took. Only for measuring: the state it leaves is the same as
    /// `step`'s, and nothing of the clock reaches it.
    pub fn step_timed(&mut self, actors: &[ExternalActor], profile: &mut StepProfile) {
        let mut last = std::time::Instant::now();
        self.run_step(actors, &mut |phase| {
            let now = std::time::Instant::now();
            let slot = match phase {
                Phase::Demand => &mut profile.demand,
                Phase::Respawn => &mut profile.respawn,
                Phase::Order => &mut profile.order,
                Phase::Junctions => &mut profile.junctions,
                Phase::Following => &mut profile.following,
                Phase::Advance => &mut profile.advance,
            };
            *slot += now - last;
            last = now;
        });
        profile.steps += 1;
    }

    fn run_step(&mut self, actors: &[ExternalActor], lap: &mut impl FnMut(Phase)) {
        self.steer_demand(actors);
        lap(Phase::Demand);
        self.respawn(actors);
        lap(Phase::Respawn);
        self.occupy();
        lap(Phase::Order);
        self.revoke_unsafe();
        self.reserve();
        lap(Phase::Junctions);
        let accelerations = self.accelerations(actors);
        lap(Phase::Following);
        self.advance(&accelerations);
        lap(Phase::Advance);
        self.tick += 1;
    }

    /// Replaces vehicles that left the map, a few per step, at the start of a
    /// random lane where there is room.
    fn respawn(&mut self, actors: &[ExternalActor]) {
        if self.agents.len() + self.bodies.wrecks.len() >= self.target || self.spawnable.is_empty()
        {
            return;
        }
        // The free room of a lane is judged from the vehicles on it and on the
        // lanes leading to it, so index them once instead of scanning every
        // vehicle for each attempt. `occupy` rebuilds the index, sorted, after.
        for list in &mut self.by_lane {
            list.clear();
        }
        for (i, agent) in self.agents.iter().enumerate() {
            self.by_lane[agent.lane].push(i);
        }
        let mut budget = RESPAWNS_PER_TICK;
        while self.agents.len() + self.bodies.wrecks.len() < self.target && budget > 0 {
            budget -= 1;
            for _ in 0..RESPAWN_ATTEMPTS {
                let params = IdmParams::sample(&mut self.rng);
                let lane = self.pick_spawn_lane();
                let u = params.length / 2.0 + 0.5 + unit(&mut self.rng) * 3.0;
                let fits = u + params.length / 2.0 <= self.net.lanes[lane].length - END_MARGIN;
                if fits && self.is_clear(lane, u, &params) && self.clear_of_managed(lane, u, actors)
                {
                    self.insert(lane, u, 0.0, params, VecDeque::new());
                    self.by_lane[lane].push(self.agents.len() - 1);
                    break;
                }
            }
        }
    }

    /// Whether a vehicle could be put `u` metres into `lane`. Reads `by_lane`
    /// as indexed by [`Traffic::respawn`].
    fn is_clear(&self, lane: usize, u: f64, params: &IdmParams) -> bool {
        let same_lane = self.by_lane[lane]
            .iter()
            .map(|&i| &self.agents[i])
            .all(|a| {
                if a.u >= u {
                    a.u - u - (a.params.length + params.length) / 2.0 >= params.min_gap + 2.0
                } else {
                    u - a.u >= CLEAR_BEHIND
                }
            });
        same_lane && self.clear_behind(lane, u, CLEAR_BEHIND, 0)
    }

    /// Whether no vehicle on the lanes leading to `lane` is within `need`
    /// metres of the point `from` metres into it.
    fn clear_behind(&self, lane: usize, from: f64, need: f64, depth: usize) -> bool {
        if from >= need || depth >= 3 {
            return true;
        }
        let remaining = need - from;
        self.net.lanes[lane].prev.iter().all(|&p| {
            let length = self.net.lanes[p].length;
            self.by_lane[p]
                .iter()
                .map(|&i| &self.agents[i])
                .all(|a| length - a.u >= remaining)
                && self.clear_behind(p, length, remaining, depth + 1)
        })
    }

    fn occupy(&mut self) {
        for list in &mut self.by_lane {
            list.clear();
        }
        for (i, agent) in self.agents.iter().enumerate() {
            self.by_lane[agent.lane].push(i);
        }
        let agents = &self.agents;
        self.rank.resize(agents.len(), 0);
        for list in &mut self.by_lane {
            list.sort_by(|&a, &b| {
                agents[a]
                    .u
                    .total_cmp(&agents[b].u)
                    .then(agents[a].id.cmp(&agents[b].id))
            });
            for (rank, &i) in list.iter().enumerate() {
                self.rank[i] = rank;
            }
        }
    }

    /// The junction and connecting lane that vehicle `i` must have the right of
    /// way in before it may leave its lane.
    fn pending_junction(&self, i: usize) -> Option<(usize, usize)> {
        let agent = &self.agents[i];
        let next = *agent.route.front()?;
        let junction = self.net.lanes[next].junction?;
        (agent.held != Some(junction)).then_some((junction, next))
    }

    /// Distance from the front bumper to the end of the lane.
    fn to_line(&self, agent: &Agent) -> f64 {
        self.net.lanes[agent.lane].length - agent.u - agent.params.length / 2.0
    }

    /// Distance within which a vehicle that has no right of way must start to
    /// stop: its braking distance at the comfortable deceleration, and some room.
    fn window(agent: &Agent) -> f64 {
        let p = &agent.params;
        agent.speed * agent.speed / (2.0 * p.comfortable_decel) + 2.0 * p.min_gap + 3.0
    }

    /// First come, first served: the first vehicle of each lane, if close enough
    /// to its stop line, asks for the junction in order of distance to it, and
    /// gets it unless another
    /// connecting lane of it is in use or the exit has no room for them.
    fn reserve(&mut self) {
        let mut asking: Vec<(u64, f64, u64, usize)> = Vec::new();
        for i in 0..self.agents.len() {
            let agent = &self.agents[i];
            let gap = self.to_line(agent);
            let waiting = agent.held.is_none()
                // Only the head of a lane: a vehicle queued behind one that is
                // bound for another connecting lane would hold the junction
                // against the head, which could then never get it.
                && self.rank[i] + 1 == self.by_lane[agent.lane].len()
                && self.pending_junction(i).is_some()
                && gap <= Self::window(agent);
            let stopped = waiting && self.signal_stops(i, self.tick);
            let agent = &mut self.agents[i];
            if waiting {
                // The time spent waiting counts through a red light too. If it
                // started over at every green, vehicles that arrive at the same
                // tick would be ordered by how close to the line they stopped,
                // and a junction that serves only a few per green would pick
                // the same ones every cycle and starve the rest for good.
                let since = *agent.asking_since.get_or_insert(self.tick);
                if !stopped {
                    asking.push((since, gap, agent.id, i));
                }
            } else {
                agent.asking_since = None;
            }
        }
        // Whoever has waited longest goes first, so that a vehicle that stops
        // closer to the line cannot keep overtaking one that was there before.
        asking.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        // Connecting lanes that someone is waiting for because of a conflict
        // with one in use. Nobody whose path crosses theirs goes ahead of them,
        // or a steady stream could keep the junction from the one that waits.
        let mut waiting: Vec<(usize, usize)> = Vec::new();
        for (_, _, _, i) in asking {
            let Some((junction, connector)) = self.pending_junction(i) else {
                continue;
            };
            let blocked_by_earlier = waiting.iter().any(|&(j, c)| {
                j == junction && (c == connector || self.net.conflict(c, connector))
            });
            if blocked_by_earlier || !self.junctions[junction].admits(&self.net, connector) {
                waiting.push((junction, connector));
                continue;
            }
            if self.exit_has_room(i) {
                self.junctions[junction].take(connector);
                let agent = &mut self.agents[i];
                agent.held = Some(junction);
                agent.via = connector;
                agent.entered = false;
                agent.asking_since = None;
            }
        }
    }

    /// Whether vehicle `i` has to stop at the signal at the end of its lane at
    /// `tick`: always on red; on amber unless it cannot stop at its comfortable
    /// deceleration and still reaches the line before the red. A vehicle that
    /// already holds the junction is not asked to brake harder than that, only
    /// to arrive in time.
    fn signal_stops(&self, i: usize, tick: u64) -> bool {
        let Some(signals) = &self.signals else {
            return false;
        };
        let agent = &self.agents[i];
        let facing = agent
            .route
            .front()
            .is_some_and(|&next| self.net.lanes[next].junction.is_some());
        if !facing {
            return false;
        }
        match signals.state(agent.lane, tick) {
            None | Some(SignalState::Green) => false,
            Some(SignalState::Red) => true,
            Some(SignalState::Amber) => {
                let left = signals.seconds_to_change(agent.lane, tick).unwrap_or(0.0);
                let centre = self.net.lanes[agent.lane].length - agent.u;
                let reaches = agent.speed * left >= centre;
                let can_stop = self.to_line(agent)
                    >= agent.speed * agent.speed / (2.0 * agent.params.comfortable_decel);
                let holds = agent.held.is_some();
                !(reaches && (holds || !can_stop))
            }
        }
    }

    /// A reservation made before the signal turned against the vehicle is given
    /// back, so that a car waiting at a red does not keep the junction from the
    /// ones that have green.
    fn revoke_unsafe(&mut self) {
        if self.signals.is_none() {
            return;
        }
        for i in 0..self.agents.len() {
            let agent = &self.agents[i];
            if agent.held.is_some() && !agent.entered && self.signal_stops(i, self.tick) {
                release(&mut self.junctions, &mut self.agents[i]);
            }
        }
    }

    /// A vehicle does not enter a junction it cannot leave: the lane after the
    /// connecting lane must have room for its body.
    fn exit_has_room(&self, i: usize) -> bool {
        let agent = &self.agents[i];
        let Some(&exit) = agent.route.get(1) else {
            return true;
        };
        self.by_lane[exit].first().is_none_or(|&j| {
            let other = &self.agents[j];
            other.u - other.params.length / 2.0 >= agent.params.length + agent.params.min_gap + 1.0
        })
    }

    fn accelerations(&self, actors: &[ExternalActor]) -> Vec<f64> {
        (0..self.agents.len())
            .map(|i| {
                let agent = &self.agents[i];
                let leader = self.leader(i, actors);
                idm::acceleration(&agent.params, agent.speed, leader)
            })
            .collect()
    }

    /// `(bumper gap, speed)` of whatever vehicle `i` must keep behind: the
    /// nearest of the next vehicle on its path, an actor ahead and in line, and
    /// the stop line of a junction it has no right of way in.
    fn leader(&self, i: usize, actors: &[ExternalActor]) -> Option<(f64, f64)> {
        let agent = &self.agents[i];
        let half = agent.params.length / 2.0;
        let mut nearest: Option<(f64, f64)> = None;
        let mut consider = |gap: f64, speed: f64| {
            if nearest.is_none_or(|(best, _)| gap < best) {
                nearest = Some((gap, speed));
            }
        };

        if let Some(&j) = self.by_lane[agent.lane].get(self.rank[i] + 1) {
            let other = &self.agents[j];
            consider(
                other.u - agent.u - (half + other.params.length / 2.0),
                other.speed,
            );
        } else {
            let mut distance = self.net.lanes[agent.lane].length - agent.u;
            for &lane in &agent.route {
                if distance > LOOKAHEAD + half {
                    break;
                }
                if let Some(&j) = self.by_lane[lane].first() {
                    if j != i {
                        let other = &self.agents[j];
                        consider(
                            distance + other.u - (half + other.params.length / 2.0),
                            other.speed,
                        );
                    }
                    break;
                }
                distance += self.net.lanes[lane].length;
            }
        }

        if self.pending_junction(i).is_some()
            && (self.to_line(agent) <= Self::window(agent)
                || (self.to_line(agent) <= LOOKAHEAD && self.signal_stops(i, self.tick)))
        {
            consider(self.to_line(agent), 0.0);
        }

        if !self.bodies.wrecks.is_empty() {
            let me = self.net.pose(agent.lane, agent.u);
            if let Some((gap, speed)) = self.wreck_leader(&me, &agent.params) {
                consider(gap, speed);
            }
        }

        if !actors.is_empty() {
            let me = self.net.pose(agent.lane, agent.u);
            let (sin, cos) = me.yaw.sin_cos();
            for actor in actors {
                let (dx, dy) = (actor.x - me.x, actor.y - me.y);
                if dx.abs() > ACTOR_RANGE || dy.abs() > ACTOR_RANGE {
                    continue;
                }
                let ahead = dx * cos + dy * sin;
                let aside = -dx * sin + dy * cos;
                let alignment = (actor.yaw - me.yaw).cos();
                if ahead > 0.0 && aside.abs() < ACTOR_LATERAL && alignment > 0.5 {
                    consider(ahead - (half + actor.length / 2.0), actor.speed * alignment);
                }
            }
        }
        nearest
    }

    fn advance(&mut self, accelerations: &[f64]) {
        let dt = self.dt;
        let Self {
            agents,
            net,
            junctions,
            rng,
            signals,
            tick,
            ..
        } = self;
        // The signals as they are when the vehicles arrive, at the end of the step.
        let arrival = *tick + 1;
        let mut gone = Vec::new();
        for (i, agent) in agents.iter_mut().enumerate() {
            let before = agent.speed;
            let a = accelerations[i];
            let (travelled, speed) = if before + a * dt < 0.0 {
                (before * before / (2.0 * -a), 0.0)
            } else {
                (before * dt + 0.5 * a * dt * dt, before + a * dt)
            };
            agent.u += travelled;
            agent.speed = speed;
            agent.accel = (speed - before) / dt;
            while agent.u >= net.lanes[agent.lane].length {
                let Some(&next) = agent.route.front() else {
                    gone.push(i);
                    break;
                };
                if let Some(j) = net.lanes[next].junction {
                    let red = signals
                        .as_ref()
                        .is_some_and(|s| s.state(agent.lane, arrival) == Some(SignalState::Red));
                    if agent.held != Some(j) || red {
                        // Never into a junction without the right of way, nor on red.
                        agent.u = net.lanes[agent.lane].length;
                        agent.speed = 0.0;
                        agent.accel = 0.0;
                        break;
                    }
                    agent.entered = true;
                }
                agent.u -= net.lanes[agent.lane].length;
                agent.lane = next;
                agent.route.pop_front();
                extend_route(net, rng, agent);
            }
            if let Some(j) = agent.held
                && agent.entered
                && net.lanes[agent.lane].junction != Some(j)
                && agent.u >= clear_distance(&agent.params, net.lanes[agent.lane].length)
            {
                release(junctions, agent);
            }
        }
        for &i in gone.iter().rev() {
            let mut agent = self.agents.remove(i);
            if agent.held.is_some() {
                release(&mut self.junctions, &mut agent);
            }
            self.despawned += 1;
        }
    }

    /// The vehicles, ordered by id.
    pub fn vehicles(&self) -> Vec<TrafficVehicle> {
        let mut all: Vec<TrafficVehicle> = self
            .agents
            .iter()
            .map(|agent| {
                let lane = &self.net.lanes[agent.lane];
                TrafficVehicle {
                    id: agent.id,
                    lane: lane.id.clone(),
                    junction: lane.junction.map(|j| self.net.junctions[j].clone()),
                    distance: agent.u,
                    pose: self.net.pose(agent.lane, agent.u),
                    speed: agent.speed,
                    acceleration: agent.accel,
                    length: agent.params.length,
                    width: agent.params.width,
                    desired_speed: agent.params.desired_speed,
                    status: VehicleStatus::Driving,
                    body: self.bodies.with_body.contains(&agent.id),
                }
            })
            .collect();
        all.extend(self.bodies.wrecks.iter().map(|w| {
            let lane = &self.net.lanes[w.lane];
            TrafficVehicle {
                id: w.id,
                lane: self.wreck_lane(w),
                junction: lane.junction.map(|j| self.net.junctions[j].clone()),
                distance: w.distance,
                pose: Pose {
                    x: w.x,
                    y: w.y,
                    z: w.z,
                    yaw: w.yaw,
                },
                speed: w.speed(),
                acceleration: 0.0,
                length: w.params.length,
                width: w.params.width,
                desired_speed: w.params.desired_speed,
                status: VehicleStatus::Wrecked,
                body: true,
            }
        }));
        all.sort_by_key(|v| v.id);
        all
    }

    /// A 64-bit FNV-1a digest of the whole state, for comparing runs. It is not
    /// a cryptographic hash.
    pub fn state_hash(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        let mut feed = |word: u64| {
            for byte in word.to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        feed(self.tick);
        feed(self.rng.state());
        feed(self.despawned);
        feed(self.agents.len() as u64);
        for agent in &self.agents {
            feed(agent.id);
            feed(agent.lane as u64);
            feed(agent.u.to_bits());
            feed(agent.speed.to_bits());
            feed(agent.held.map_or(u64::MAX, |j| j as u64));
            feed(u64::from(agent.entered));
        }
        if let Some(signals) = &self.signals {
            feed(1);
            signals.digest(&mut feed);
        }
        if let Some(config) = &self.bodies.config {
            feed(2);
            for value in [
                config.near,
                config.far,
                config.wreck_seconds,
                config.impulse_threshold,
            ] {
                feed(value.to_bits());
            }
            feed(self.bodies.collisions_total);
            for &id in &self.bodies.with_body {
                feed(id);
            }
            for w in &self.bodies.wrecks {
                feed(w.id);
                feed(w.ticks_left);
                for value in [w.x, w.y, w.z, w.yaw, w.vx, w.vy] {
                    feed(value.to_bits());
                }
            }
        }
        if let Some(d) = &self.demand {
            feed(3);
            feed(d.cap as u64);
            feed(d.allowed as u64);
            feed(d.removed);
            feed(d.config.start_hour.to_bits());
            feed(d.config.time_scale.to_bits());
            for f in d.config.profile.hourly() {
                feed(f.to_bits());
            }
            for (road, w) in d.config.profile.segment_weights() {
                for b in road.bytes() {
                    feed(u64::from(b));
                }
                feed(w.to_bits());
            }
        }
        for junction in &self.junctions {
            feed(junction.active.len() as u64);
            for &(connector, holders) in &junction.active {
                feed(connector as u64);
                feed(u64::from(holders));
            }
        }
        hash
    }
}

/// Distance into the exit lane at which a vehicle has cleared the junction it
/// came from: its rear is past the start of the lane, which is
/// `length / 2`. On a lane too short to hold it, where its stop line is
/// closer than that, it cannot get its rear out while it waits at the line;
/// it then clears the junction as soon as its centre is on the lane,
/// as far in as it can still get. Without this, such a vehicle keeps the
/// junction behind it while it waits for the one ahead, and a ring of short
/// lanes locks for good.
fn clear_distance(params: &IdmParams, lane_length: f64) -> f64 {
    let reachable = lane_length - params.length / 2.0 - params.min_gap - STOP_SLACK;
    (params.length / 2.0).min(reachable.max(0.0))
}

fn release(junctions: &mut [JunctionState], agent: &mut Agent) {
    if let Some(j) = agent.held.take() {
        junctions[j].give_back(agent.via);
    }
    agent.entered = false;
}

/// Chooses lanes until the vehicle knows [`ROUTE_LENGTH`] of them, or reaches a
/// dead end.
fn extend_route(net: &Network, rng: &mut SimRng, agent: &mut Agent) {
    while agent.route.len() < ROUTE_LENGTH {
        let from = agent.route.back().copied().unwrap_or(agent.lane);
        let options = &net.lanes[from].next;
        if options.is_empty() {
            return;
        }
        let planned = agent.plan.front().and_then(|road| {
            options
                .iter()
                .copied()
                .find(|&c| &target_road(net, c) == road)
        });
        let chosen = match planned {
            Some(lane) => {
                if net.lanes[lane].junction.is_none() {
                    agent.plan.pop_front();
                }
                lane
            }
            None => {
                // A plan that cannot be followed is dropped.
                agent.plan.clear();
                options[(rng.next_u64() % options.len() as u64) as usize]
            }
        };
        agent.route.push_back(chosen);
    }
}

/// The road a vehicle ends up on by taking `lane`: a connecting lane stands for
/// the road it leads to.
fn target_road(net: &Network, lane: usize) -> String {
    let l = &net.lanes[lane];
    match (l.junction, l.next.first()) {
        (Some(_), Some(&exit)) => net.lanes[exit].id.road.clone(),
        _ => l.id.road.clone(),
    }
}
