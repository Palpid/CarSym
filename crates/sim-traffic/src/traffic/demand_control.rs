//! Keeps the number of vehicles on the road at what the time of day asks for.
//!
//! Each step the wanted count `round(cap * factor(hour))` is computed from the
//! step count. The count the traffic is allowed to hold moves one vehicle
//! towards it every [`ADJUST_SECONDS`]: vehicles are then added at the start of
//! a free lane (as for any replacement) or, when there are too many, one is
//! removed in the same rhythm. A vehicle that leaves at a dead end is replaced
//! at once, as in plain traffic. Vehicles are only added or removed where no
//! managed vehicle is within [`MANAGED_CLEAR`] metres, and only vehicles that
//! are not wrecks, not inside a junction and not holding one are removed, so
//! nothing appears or disappears next to a player and no junction is left with
//! a stale reservation.

use super::*;
use crate::demand::{DemandConfig, DemandStatus};

/// One vehicle is added or removed this often, in simulated seconds.
pub(super) const ADJUST_SECONDS: f64 = 0.25;
/// Nothing is added or removed within this distance of a managed vehicle, in
/// metres (ground distance to its centre).
pub const MANAGED_CLEAR: f64 = 80.0;

#[derive(Debug)]
pub(super) struct DemandControl {
    pub config: DemandConfig,
    /// Vehicles at factor 1.
    pub cap: usize,
    /// Running sum of the weights of `Traffic::spawnable`, lane by lane.
    pub cumulative: Vec<f64>,
    /// Vehicles the traffic may hold now: it moves one at a time to `wanted`.
    pub allowed: usize,
    /// Steps between adjustments.
    pub interval: u64,
    pub removed: u64,
}

impl Traffic {
    /// Traffic whose vehicle count follows a demand profile: `config.vehicles`
    /// is the cap (the count at factor 1) and the map must have room for all of
    /// them, but only `round(cap * factor)` at the start hour are placed.
    pub fn with_demand(
        graph: &LaneGraph,
        config: TrafficConfig,
        demand: DemandConfig,
    ) -> Result<Self, TrafficError> {
        demand.validate()?;
        let mut traffic = Self::new(graph, config)?;
        traffic.enable_demand(demand)?;
        // Placed at rest on distinct lane slots by `populate`, in order: the
        // last ones are simply not there.
        let want = traffic.wanted();
        traffic.agents.truncate(want);
        traffic.target = want;
        if let Some(d) = &mut traffic.demand {
            d.allowed = want;
        }
        Ok(traffic)
    }

    fn enable_demand(&mut self, config: DemandConfig) -> Result<(), TrafficError> {
        config.validate()?;
        let mut total = 0.0;
        let cumulative: Vec<f64> = self
            .spawnable
            .iter()
            .map(|&lane| {
                let road = &self.net.lanes[lane].id.road;
                total += config
                    .profile
                    .segment_weights()
                    .get(road)
                    .copied()
                    .unwrap_or(1.0);
                total
            })
            .collect();
        if cumulative.last().is_none_or(|&t| t <= 0.0) {
            return Err(TrafficError::InvalidDemand(
                "the segment weights leave no lane to add vehicles on".to_owned(),
            ));
        }
        let interval = (ADJUST_SECONDS / self.dt).round().max(1.0) as u64;
        self.demand = Some(DemandControl {
            cap: self.target,
            config,
            cumulative,
            allowed: self.target,
            interval,
            removed: 0,
        });
        Ok(())
    }

    /// Vehicles wanted at the current step.
    fn wanted(&self) -> usize {
        self.demand.as_ref().map_or(self.target, |d| {
            let hour = d.config.hour_at(self.tick, self.dt);
            (d.cap as f64 * d.config.profile.factor_at(hour)).round() as usize
        })
    }

    /// What the demand asks for now, or `None` for traffic without a profile.
    pub fn demand_status(&self) -> Option<DemandStatus> {
        let d = self.demand.as_ref()?;
        let hour = d.config.hour_at(self.tick, self.dt);
        let profile = &d.config.profile;
        Some(DemandStatus {
            hour,
            factor: profile.factor_at(hour),
            target_vehicles: self.wanted(),
            cap: d.cap,
            time_scale: d.config.time_scale,
            profile_source: profile.source().to_owned(),
            profile_attribution: profile.attribution().map(str::to_owned),
            segment_weights_source: profile.segment_weights_source().to_owned(),
            removed: d.removed,
        })
    }

    /// Start of a step: on the adjustment beat, moves the allowed count one
    /// vehicle towards the wanted one and removes a vehicle if there are too
    /// many.
    pub(super) fn steer_demand(&mut self, actors: &[ExternalActor]) {
        let Some(interval) = self.demand.as_ref().map(|d| d.interval) else {
            return;
        };
        if !self.tick.is_multiple_of(interval) {
            return;
        }
        let wanted = self.wanted();
        if let Some(d) = &mut self.demand {
            match d.allowed.cmp(&wanted) {
                std::cmp::Ordering::Less => d.allowed += 1,
                std::cmp::Ordering::Greater => d.allowed -= 1,
                std::cmp::Ordering::Equal => {}
            }
            self.target = d.allowed;
        }
        if self.agents.len() + self.bodies.wrecks.len() > self.target {
            self.remove_one(actors);
        }
    }

    /// The lane of the next vehicle to add: by weight with a profile, uniformly
    /// without.
    pub(super) fn pick_spawn_lane(&mut self) -> usize {
        if let Some(d) = &self.demand {
            let total = d.cumulative.last().copied().unwrap_or(0.0);
            let r = unit(&mut self.rng) * total;
            let slot = d
                .cumulative
                .partition_point(|&c| c <= r)
                .min(d.cumulative.len() - 1);
            return self.spawnable[slot];
        }
        self.spawnable[(self.rng.next_u64() % self.spawnable.len() as u64) as usize]
    }

    /// Whether `lane`, `u` metres in, is far enough from every managed vehicle
    /// to add a vehicle there. Always true without a demand profile.
    pub(super) fn clear_of_managed(&self, lane: usize, u: f64, actors: &[ExternalActor]) -> bool {
        self.demand.is_none() || far_from(&self.net.pose(lane, u), actors)
    }

    fn remove_one(&mut self, actors: &[ExternalActor]) {
        let candidates: Vec<usize> = (0..self.agents.len())
            .filter(|&i| {
                let a = &self.agents[i];
                a.held.is_none()
                    && self.net.lanes[a.lane].junction.is_none()
                    && !self.bodies.with_body.contains(&a.id)
                    && far_from(&self.net.pose(a.lane, a.u), actors)
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        let pick = candidates[(self.rng.next_u64() % candidates.len() as u64) as usize];
        self.agents.remove(pick);
        if let Some(d) = &mut self.demand {
            d.removed += 1;
        }
    }
}

fn far_from(pose: &Pose, actors: &[ExternalActor]) -> bool {
    actors
        .iter()
        .all(|a| (a.x - pose.x).hypot(a.y - pose.y) >= MANAGED_CLEAR)
}
