use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use sim_core::{MAX_COORDINATE, Pose};

use crate::check;
use crate::geometry::{active, evaluate};
use crate::parse::{self, ParsedMap};
use crate::topology;
use crate::{
    DrivingDirection, Header, ImportLimits, Junction, Lane, LaneId, LaneSample, MapError, Road,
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
        Ok(Self { map, nodes })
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
