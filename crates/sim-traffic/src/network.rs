//! The lanes of a map as polylines in driving order, with their connections.

use std::collections::BTreeMap;

use sim_core::Pose;
use sim_map::{LaneGraph, LaneId, LaneType};

use crate::TrafficError;

/// Distance between the samples of a lane, in metres.
const SPACING: f64 = 1.0;
/// Lanes shorter than this carry no traffic of their own, in metres.
const MIN_LANE_LENGTH: f64 = 1e-3;

#[derive(Debug, Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
    z: f64,
    yaw: f64,
}

#[derive(Debug)]
pub(crate) struct Lane {
    pub id: LaneId,
    pub length: f64,
    pub next: Vec<usize>,
    pub prev: Vec<usize>,
    /// Index into [`Network::junctions`] if this is a connecting lane.
    pub junction: Option<usize>,
    points: Vec<Point>,
    /// Distance along the lane of each point.
    along: Vec<f64>,
}

#[derive(Debug)]
pub(crate) struct Network {
    pub lanes: Vec<Lane>,
    /// Ids of the junctions, ordered.
    pub junctions: Vec<String>,
}

impl Network {
    pub fn build(graph: &LaneGraph) -> Result<Self, TrafficError> {
        let mut junctions: Vec<String> = graph.junctions().map(|j| j.id.clone()).collect();
        junctions.sort();
        let mut index = BTreeMap::new();
        let mut lanes = Vec::new();
        for lane in graph.lanes() {
            // Open to both directions, so which neighbours it leads to depends on
            // the way it is driven: not modelled.
            if lane.lane_type == LaneType::Bidirectional {
                continue;
            }
            let samples = graph.centerline(&lane.id, SPACING)?;
            let points: Vec<Point> = samples
                .iter()
                .map(|s| Point {
                    x: s.pose.x,
                    y: s.pose.y,
                    z: s.pose.z,
                    yaw: s.pose.yaw,
                })
                .collect();
            let mut along = vec![0.0];
            for pair in points.windows(2) {
                let step = (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y);
                along.push(along[along.len() - 1] + step);
            }
            let length = along[along.len() - 1];
            if length < MIN_LANE_LENGTH {
                continue;
            }
            let junction = graph
                .road(&lane.id.road)
                .and_then(|road| road.junction.as_ref())
                .and_then(|id| junctions.binary_search(id).ok());
            index.insert(lane.id.clone(), lanes.len());
            lanes.push(Lane {
                id: lane.id.clone(),
                length,
                next: Vec::new(),
                prev: Vec::new(),
                junction,
                points,
                along,
            });
        }
        for from in 0..lanes.len() {
            for to in graph.successors(&lanes[from].id)? {
                if let Some(&to) = index.get(to) {
                    lanes[from].next.push(to);
                    lanes[to].prev.push(from);
                }
            }
        }
        Ok(Self { lanes, junctions })
    }

    /// The centreline pose at distance `u` from the start of `lane`.
    pub fn pose(&self, lane: usize, u: f64) -> Pose {
        let lane = &self.lanes[lane];
        let u = u.clamp(0.0, lane.length);
        let upper = lane
            .along
            .partition_point(|&a| a <= u)
            .clamp(1, lane.points.len() - 1);
        let (a, b) = (lane.points[upper - 1], lane.points[upper]);
        let span = lane.along[upper] - lane.along[upper - 1];
        let t = if span > 0.0 {
            ((u - lane.along[upper - 1]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let turn = (b.yaw - a.yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        Pose {
            x: a.x + t * (b.x - a.x),
            y: a.y + t * (b.y - a.y),
            z: a.z + t * (b.z - a.z),
            yaw: a.yaw + t * turn,
        }
    }
}
