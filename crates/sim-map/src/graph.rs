use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use sim_core::{MAX_COORDINATE, Pose};

use crate::check;
use crate::geometry::{active, evaluate};
use crate::parse::{self, ParsedMap};
use crate::topology;
use crate::{
    DrivingDirection, Header, ImportLimits, Junction, Lane, LaneId, LaneSample, MapError,
    MapObjects, ObjectLimits, Road,
};

/// Most samples one centerline query may return.
pub const MAX_SAMPLES: usize = 100_000;

/// Slack on `s` for rounding in callers, in metres.
const S_SLACK: f64 = 1e-9;
/// Narrowest negative width treated as a rounded zero, in metres.
pub(crate) const WIDTH_SLACK: f64 = 1e-6;

struct Node {
    lane: Lane,
    predecessors: Vec<LaneId>,
    successors: Vec<LaneId>,
}

/// The drivable lanes of a map and how they connect. A bidirectional lane lists
/// the neighbours of both of its ends.
pub struct LaneGraph {
    map: ParsedMap,
    nodes: BTreeMap<LaneId, Node>,
    objects: Option<MapObjects>,
}

impl std::fmt::Debug for LaneGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaneGraph")
            .field("roads", &self.map.roads.len())
            .field("lanes", &self.nodes.len())
            .finish_non_exhaustive()
    }
}

impl LaneGraph {
    /// Imports an OpenDRIVE document with the default [`ImportLimits`].
    pub fn from_xodr(xml: &str) -> Result<Self, MapError> {
        Self::from_xodr_with_limits(xml, ImportLimits::default())
    }

    pub fn from_xodr_with_limits(xml: &str, limits: ImportLimits) -> Result<Self, MapError> {
        let map = parse::parse(xml, limits)?;
        let edges = topology::edges(&map)?;
        let mut nodes = BTreeMap::new();
        for road in map.roads.values() {
            let ends = road.sections.iter().skip(1).map(|s| s.s);
            let ends = ends.chain([road.road.length]);
            for ((index, section), s_end) in (0u32..).zip(&road.sections).zip(ends) {
                for (&lane, data) in &section.lanes {
                    let Some(lane_type) = data.drivable else {
                        continue;
                    };
                    let id = LaneId::new(road.road.id.clone(), index, lane);
                    let lane = Lane {
                        id: id.clone(),
                        lane_type,
                        direction: topology::direction(road.road.rule, lane),
                        s_start: section.s,
                        s_end,
                    };
                    let node = Node {
                        lane,
                        predecessors: Vec::new(),
                        successors: Vec::new(),
                    };
                    nodes.insert(id, node);
                }
            }
        }
        // Edges are ordered, so both adjacency lists end up sorted.
        for (from, to) in edges {
            if let Some(node) = nodes.get_mut(&from) {
                node.successors.push(to.clone());
            }
            if let Some(node) = nodes.get_mut(&to) {
                node.predecessors.push(from);
            }
        }
        Ok(Self {
            map,
            nodes,
            objects: None,
        })
    }

    /// Attaches the signals and objects of this map after checking them against
    /// its roads. `from_xodr` never reads them; see [`crate::read_objects`].
    pub fn with_objects(
        mut self,
        objects: MapObjects,
        limits: &ObjectLimits,
    ) -> Result<Self, MapError> {
        objects.validate(
            |road| self.map.roads.get(road).map(|r| r.road.length),
            limits,
        )?;
        self.objects = Some(objects);
        Ok(self)
    }

    /// The signals and objects attached with [`LaneGraph::with_objects`].
    pub fn map_objects(&self) -> Option<&MapObjects> {
        self.objects.as_ref()
    }

    pub(crate) fn parsed(&self) -> &ParsedMap {
        &self.map
    }

    pub fn header(&self) -> &Header {
        &self.map.header
    }

    /// Ordered by id.
    pub fn roads(&self) -> impl Iterator<Item = &Road> {
        self.map.roads.values().map(|r| &r.road)
    }

    pub fn road(&self, id: &str) -> Option<&Road> {
        self.map.roads.get(id).map(|r| &r.road)
    }

    /// Ordered by id.
    pub fn junctions(&self) -> impl Iterator<Item = &Junction> {
        self.map.junctions.values()
    }

    /// Drivable lanes, ordered by id.
    pub fn lanes(&self) -> impl Iterator<Item = &Lane> {
        self.nodes.values().map(|n| &n.lane)
    }

    pub fn lane(&self, id: &LaneId) -> Option<&Lane> {
        self.nodes.get(id).map(|n| &n.lane)
    }

    /// Lanes that traffic can enter on leaving this one, ordered by id.
    pub fn successors(&self, id: &LaneId) -> Result<&[LaneId], MapError> {
        self.node(id).map(|n| n.successors.as_slice())
    }

    /// Lanes that traffic can come from, ordered by id.
    pub fn predecessors(&self, id: &LaneId) -> Result<&[LaneId], MapError> {
        self.node(id).map(|n| n.predecessors.as_slice())
    }

    /// Checks that the map is usable: it has a road, and every drivable lane can
    /// be sampled along its whole length, which importing does not.
    pub fn validate(&self) -> Result<(), MapError> {
        check::lanes(&self.map)
    }

    /// The centerline at road coordinate `s`, which must lie within the lane's
    /// section.
    pub fn sample(&self, id: &LaneId, s: f64) -> Result<LaneSample, MapError> {
        let lane = &self.node(id)?.lane;
        if !(s >= lane.s_start - S_SLACK && s <= lane.s_end + S_SLACK) {
            return Err(MapError::OutOfRange {
                lane: id.clone(),
                s,
            });
        }
        let s = s.clamp(lane.s_start, lane.s_end);
        // At the section end, use the records that were in force up to it.
        let from_below = s >= lane.s_end;
        let invalid = |reason: &str| MapError::Invalid {
            context: format!("lane {id} at s = {s}"),
            reason: reason.to_string(),
        };

        let road = &self.map.roads[&id.road];
        let section = &road.sections[id.section as usize];
        let piece = active(&road.geometry, |g| g.s, s, from_below)
            .or(road.geometry.first())
            .ok_or_else(|| invalid("no reference line"))?;
        let reference = piece.at(s - piece.s);

        // Lateral position `t` (positive left) of the lane centre, and dt/ds.
        let side = id.lane.signum();
        let (mut t, mut slope) = evaluate(&road.lane_offset, s, from_below);
        let mut width = 0.0;
        for n in 1..=id.lane.unsigned_abs() as i32 {
            let records = &section.lanes[&(side * n)].width;
            let (value, derivative) = evaluate(records, s - section.s, from_below);
            if value < -WIDTH_SLACK {
                return Err(invalid("negative lane width"));
            }
            let value = value.max(0.0);
            let share = if side * n == id.lane { 0.5 } else { 1.0 };
            t += f64::from(side) * share * value;
            slope += f64::from(side) * share * derivative;
            width = value;
        }

        // The offset curve advances `1 - t * curvature` per metre of `s`.
        let along = 1.0 - t * reference.curvature;
        if along <= 0.0 {
            return Err(invalid("lane lies beyond the centre of curvature"));
        }
        let mut yaw = reference.heading + slope.atan2(along);
        if lane.direction == DrivingDirection::Backward {
            yaw += PI;
        }
        let (sin, cos) = reference.heading.sin_cos();
        let pose = Pose {
            x: reference.x - t * sin,
            y: reference.y + t * cos,
            z: evaluate(&road.elevation, s, from_below).0,
            yaw: normalize(yaw),
        };
        if ![pose.x, pose.y, pose.z, pose.yaw, width]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(invalid("position is not finite"));
        }
        Ok(LaneSample { s, pose, width })
    }

    /// The point `t` metres left of the reference line of `road` at `s`, on the
    /// road's height, heading along the reference line.
    pub fn road_point(&self, road: &str, s: f64, t: f64) -> Result<Pose, MapError> {
        let invalid = |reason: &str| MapError::Invalid {
            context: format!("road {road} at s = {s}"),
            reason: reason.to_string(),
        };
        let data = self
            .map
            .roads
            .get(road)
            .ok_or_else(|| invalid("there is no such road"))?;
        let length = data.road.length;
        if !(s >= -S_SLACK && s <= length + S_SLACK && t.is_finite()) {
            return Err(invalid("outside the road"));
        }
        let s = s.clamp(0.0, length);
        let from_below = s >= length;
        let piece = active(&data.geometry, |g| g.s, s, from_below)
            .or(data.geometry.first())
            .ok_or_else(|| invalid("no reference line"))?;
        let reference = piece.at(s - piece.s);
        let (sin, cos) = reference.heading.sin_cos();
        let pose = Pose {
            x: reference.x - t * sin,
            y: reference.y + t * cos,
            z: evaluate(&data.elevation, s, from_below).0,
            yaw: normalize(reference.heading),
        };
        if ![pose.x, pose.y, pose.z, pose.yaw]
            .iter()
            .all(|v| v.abs() <= MAX_COORDINATE)
        {
            return Err(invalid("position is out of range"));
        }
        Ok(pose)
    }

    /// Samples the lane in driving order, every `spacing` metres of road `s`
    /// from the section start, always including both ends.
    pub fn centerline(&self, id: &LaneId, spacing: f64) -> Result<Vec<LaneSample>, MapError> {
        let lane = &self.node(id)?.lane;
        if !(spacing.is_finite() && spacing > 0.0) {
            return Err(MapError::InvalidSpacing(spacing));
        }
        let intervals = ((lane.s_end - lane.s_start) / spacing - S_SLACK)
            .ceil()
            .max(1.0);
        if intervals >= MAX_SAMPLES as f64 {
            return Err(MapError::TooLarge {
                what: "sample",
                limit: MAX_SAMPLES,
            });
        }
        let mut samples = (0..intervals as u32)
            .map(|i| lane.s_start + f64::from(i) * spacing)
            .chain([lane.s_end])
            .map(|s| self.sample(id, s))
            .collect::<Result<Vec<_>, _>>()?;
        if lane.direction == DrivingDirection::Backward {
            samples.reverse();
        }
        Ok(samples)
    }

    fn node(&self, id: &LaneId) -> Result<&Node, MapError> {
        self.nodes
            .get(id)
            .ok_or_else(|| MapError::UnknownLane(id.clone()))
    }
}

/// Wraps an angle to `(-pi, pi]`.
fn normalize(angle: f64) -> f64 {
    let wrapped = angle.rem_euclid(TAU);
    if wrapped > PI { wrapped - TAU } else { wrapped }
}

/// How far traffic can get on a map: the lanes seen as a directed graph.
///
/// A vehicle follows lanes without changing lane, so a lane only counts as
/// connected through the successors the map gives it. The largest strongly
/// connected component is the part of the network where a vehicle can keep
/// driving for ever, and where any lane can be reached from any other.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Connectivity {
    pub lanes: usize,
    /// Total length of those lanes, in metres.
    pub length: f64,
    /// Strongly connected components, counting every lane that is in none as one.
    pub components: usize,
    /// Lanes of the largest component, and their length in metres.
    pub largest_lanes: usize,
    pub largest_length: f64,
    /// Lanes from which the largest component can be reached (it included).
    pub reaching_lanes: usize,
    /// Lanes that can be reached from the largest component (it included).
    pub reachable_lanes: usize,
    /// Lanes with no successor: a vehicle that reaches the end is gone.
    pub dead_ends: usize,
}

impl LaneGraph {
    /// See [`Connectivity`]. Ties between components of equal size go to the
    /// one that holds the lane with the smallest id, so the result is stable.
    pub fn connectivity(&self) -> Connectivity {
        let ids: Vec<&LaneId> = self.nodes.keys().collect();
        let n = ids.len();
        let index: BTreeMap<&LaneId, usize> =
            ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let mut forward = vec![Vec::new(); n];
        let mut backward = vec![Vec::new(); n];
        for (i, id) in ids.iter().enumerate() {
            for next in &self.nodes[*id].successors {
                if let Some(&j) = index.get(next) {
                    forward[i].push(j);
                    backward[j].push(i);
                }
            }
        }
        let length_of = |i: usize| {
            let lane = &self.nodes[ids[i]].lane;
            lane.s_end - lane.s_start
        };
        // Kosaraju, without recursion: a map may chain thousands of lanes.
        let mut seen = vec![false; n];
        let mut finished = Vec::with_capacity(n);
        for root in 0..n {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            let mut stack = vec![(root, 0usize)];
            while let Some(&(node, next)) = stack.last() {
                if let Some(&to) = forward[node].get(next) {
                    stack.last_mut().expect("just peeked").1 += 1;
                    if !seen[to] {
                        seen[to] = true;
                        stack.push((to, 0));
                    }
                } else {
                    finished.push(node);
                    stack.pop();
                }
            }
        }
        let mut component = vec![usize::MAX; n];
        let mut sizes: Vec<usize> = Vec::new();
        for &root in finished.iter().rev() {
            if component[root] != usize::MAX {
                continue;
            }
            let id = sizes.len();
            component[root] = id;
            let mut size = 0;
            let mut stack = vec![root];
            while let Some(node) = stack.pop() {
                size += 1;
                for &from in &backward[node] {
                    if component[from] == usize::MAX {
                        component[from] = id;
                        stack.push(from);
                    }
                }
            }
            sizes.push(size);
        }
        // `max_by_key` keeps the last of equal sizes: look for the first instead.
        let largest = (0..sizes.len()).fold(None, |best: Option<usize>, c| match best {
            Some(b) if sizes[b] >= sizes[c] => Some(b),
            _ => Some(c),
        });
        let spread = |edges: &Vec<Vec<usize>>, from: &[usize]| {
            let mut reached = vec![false; n];
            let mut stack = from.to_vec();
            for &i in from {
                reached[i] = true;
            }
            while let Some(node) = stack.pop() {
                for &to in &edges[node] {
                    if !reached[to] {
                        reached[to] = true;
                        stack.push(to);
                    }
                }
            }
            reached.into_iter().filter(|&r| r).count()
        };
        let core: Vec<usize> = (0..n).filter(|&i| Some(component[i]) == largest).collect();
        Connectivity {
            lanes: n,
            length: (0..n).map(length_of).sum(),
            components: sizes.len(),
            largest_lanes: core.len(),
            largest_length: core.iter().map(|&i| length_of(i)).sum(),
            reaching_lanes: spread(&backward, &core),
            reachable_lanes: spread(&forward, &core),
            dead_ends: forward.iter().filter(|next| next.is_empty()).count(),
        }
    }
}
