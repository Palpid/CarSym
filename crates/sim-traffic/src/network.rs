//! The lanes of a map as polylines in driving order, with their connections.

use std::collections::BTreeMap;

use sim_core::Pose;
use sim_map::{DrivingDirection, Facing, LaneGraph, LaneId, LaneType};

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
    /// For a lane that ends at a junction: the `sequence` of the lowest map
    /// controller whose signals govern it. `None` where the map says nothing.
    pub map_sequence: Option<u32>,
    points: Vec<Point>,
    /// Distance along the lane of each point.
    along: Vec<f64>,
}

#[derive(Debug)]
pub(crate) struct Network {
    pub lanes: Vec<Lane>,
    /// Ids of the junctions, ordered.
    pub junctions: Vec<String>,
    /// For each lane, the other connecting lanes of its junction whose paths
    /// it must not share with: they cross, merge into the same lane or run
    /// closer than a vehicle is wide. Empty for lanes that are not connecting.
    conflicts: Vec<Vec<usize>>,
}

/// Connecting lanes whose centrelines come closer than this, in metres, cannot
/// be used at the same time. A vehicle is about 1.8 m wide.
const CONFLICT_DISTANCE: f64 = 2.4;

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
                map_sequence: None,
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
        let conflicts = conflicts(&lanes, junctions.len());
        for (lane, sequence) in map_sequences(graph, &lanes).into_iter().enumerate() {
            lanes[lane].map_sequence = sequence;
        }
        Ok(Self {
            lanes,
            junctions,
            conflicts,
        })
    }

    /// Whether connecting lanes `a` and `b` of one junction share road space.
    pub fn conflict(&self, a: usize, b: usize) -> bool {
        self.conflicts[a].binary_search(&b).is_ok()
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

/// The approach lanes that the signals of the map govern, with the `sequence`
/// of their controller. A signal governs the road it stands on and every road
/// that has a reference to it. On a connecting road that means the lanes that
/// lead into it; on any other road, the lanes that run the way the signal faces
/// and end at a junction. Nothing is guessed: lanes that no controller names
/// stay `None`.
fn map_sequences(graph: &LaneGraph, lanes: &[Lane]) -> Vec<Option<u32>> {
    let mut found = vec![None; lanes.len()];
    let Some(objects) = graph.map_objects() else {
        return found;
    };
    let mut of_road: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, lane) in lanes.iter().enumerate() {
        of_road.entry(lane.id.road.as_str()).or_default().push(i);
    }
    let signals: BTreeMap<&str, _> = objects.signals.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut mark = |lane: usize, sequence: u32| {
        let slot: &mut Option<u32> = &mut found[lane];
        *slot = Some(slot.map_or(sequence, |old| old.min(sequence)));
    };
    for controller in &objects.controllers {
        let mut governed: Vec<(&str, Facing)> = Vec::new();
        for id in &controller.signals {
            if let Some(signal) = signals.get(id.as_str()) {
                governed.push((signal.road.as_str(), signal.facing));
            }
            for reference in objects.signal_references.iter().filter(|r| &r.signal == id) {
                governed.push((reference.road.as_str(), reference.facing));
            }
        }
        for (road, facing) in governed {
            let Some(members) = of_road.get(road) else {
                continue;
            };
            let connecting = graph.road(road).is_some_and(|r| r.junction.is_some());
            for &lane in members {
                if connecting {
                    for &before in &lanes[lane].prev {
                        if lanes[before].junction.is_none() {
                            mark(before, controller.sequence);
                        }
                    }
                } else {
                    let direction = graph.lane(&lanes[lane].id).map(|l| l.direction);
                    let faces = match facing {
                        Facing::Both => true,
                        Facing::Forward => direction == Some(DrivingDirection::Forward),
                        Facing::Backward => direction == Some(DrivingDirection::Backward),
                    };
                    let enters = lanes[lane]
                        .next
                        .iter()
                        .any(|&n| lanes[n].junction.is_some());
                    if faces && enters {
                        mark(lane, controller.sequence);
                    }
                }
            }
        }
    }
    found
}

/// Pairs of connecting lanes of the same junction that cannot be used at once.
/// Lanes that leave the same lane never conflict (one vehicle at a time leaves
/// it, and they part), lanes that arrive at the same lane always do, and the
/// rest do when their centrelines come within [`CONFLICT_DISTANCE`].
fn conflicts(lanes: &[Lane], junctions: usize) -> Vec<Vec<usize>> {
    let mut of_junction: Vec<Vec<usize>> = vec![Vec::new(); junctions];
    for (i, lane) in lanes.iter().enumerate() {
        if let Some(j) = lane.junction {
            of_junction[j].push(i);
        }
    }
    let mut out = vec![Vec::new(); lanes.len()];
    for members in &of_junction {
        for (k, &a) in members.iter().enumerate() {
            for &b in &members[k + 1..] {
                if lanes[a].prev.iter().any(|p| lanes[b].prev.contains(p)) {
                    continue;
                }
                let merge = lanes[a].next.iter().any(|n| lanes[b].next.contains(n));
                if merge || lanes[a].comes_near(&lanes[b], CONFLICT_DISTANCE) {
                    out[a].push(b);
                    out[b].push(a);
                }
            }
        }
    }
    for list in &mut out {
        list.sort_unstable();
    }
    out
}

impl Lane {
    /// Whether any point of this lane is within `distance` of a point of `other`.
    fn comes_near(&self, other: &Lane, distance: f64) -> bool {
        let limit = distance * distance;
        self.points.iter().any(|p| {
            other
                .points
                .iter()
                .any(|q| (p.x - q.x).powi(2) + (p.y - q.y).powi(2) <= limit)
        })
    }
}
