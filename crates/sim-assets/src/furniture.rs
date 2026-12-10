//! Barriers and obstacles of a package: declared in road coordinates, turned
//! into the boxes that physics collides with and presentation draws.

use serde::{Deserialize, Serialize};
use sim_core::{BoxObstacle, Pose};
use sim_map::LaneGraph;

use crate::AssetError;

/// Longest piece of a barrier, in metres. Pieces are straight, so on a curve of
/// 30 m radius one strays under 4 cm from it.
const SEGMENT: f64 = 3.0;
/// Added to each end of a piece so that neighbours overlap and leave no slit.
const OVERLAP: f64 = 0.05;
/// How far a barrier reaches below the road.
const SKIRT: f64 = 0.3;
/// Largest height, width or length of anything placed, in metres.
const MAX_SIZE: f64 = 50.0;
/// Farthest from the reference line anything is placed, in metres.
const MAX_OFFSET: f64 = 200.0;

/// A guard rail along a road.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Barrier {
    pub road: String,
    pub s_start: f64,
    pub s_end: f64,
    /// Metres left of the reference line, to the middle of the barrier.
    pub t: f64,
    /// Above the road.
    pub height: f64,
    pub width: f64,
}

/// A box standing on a road or beside it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoadObstacle {
    pub road: String,
    pub s: f64,
    /// Metres left of the reference line.
    pub t: f64,
    /// Along the road.
    pub length: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Default)]
pub(crate) struct Furniture {
    pub barriers: Vec<BoxObstacle>,
    pub obstacles: Vec<BoxObstacle>,
}

pub(crate) fn build(
    barriers: &[Barrier],
    obstacles: &[RoadObstacle],
    graph: &LaneGraph,
    max_boxes: usize,
) -> Result<Furniture, AssetError> {
    let mut furniture = Furniture::default();
    let mut room = max_boxes;
    let mut take = |count: usize| {
        room = room.checked_sub(count).ok_or(AssetError::Limit {
            what: "boxes of barriers and obstacles",
            limit: max_boxes,
        })?;
        Ok::<_, AssetError>(())
    };
    for barrier in barriers {
        let invalid = |reason: &str| {
            AssetError::Manifest(format!("barrier on road `{}` {reason}", barrier.road))
        };
        let length = graph
            .road(&barrier.road)
            .ok_or_else(|| invalid("names no road of the map"))?
            .length;
        let (start, end) = (barrier.s_start, barrier.s_end);
        if !(start >= 0.0 && end > start && end <= length + 1.0e-6) {
            return Err(invalid("does not lie within the road"));
        }
        if !(size(barrier.height) && size(barrier.width) && barrier.t.abs() <= MAX_OFFSET) {
            return Err(invalid("has a size or offset out of range"));
        }
        let count = ((end - start) / SEGMENT).ceil() as usize;
        take(count)?;
        let at = |index: usize| {
            let s = start + (end - start) * index as f64 / count as f64;
            graph
                .road_point(&barrier.road, s.min(length), barrier.t)
                .map_err(|error| invalid(&format!("cannot be placed: {error}")))
        };
        let mut from = at(0)?;
        for index in 1..=count {
            let to = at(index)?;
            let mut piece = segment(from, to, barrier)
                .ok_or_else(|| invalid("folds onto a point of the road"))?;
            piece.joined = index > 1;
            furniture.barriers.push(piece);
            from = to;
        }
    }
    for obstacle in obstacles {
        let invalid = |reason: &str| {
            AssetError::Manifest(format!("obstacle on road `{}` {reason}", obstacle.road))
        };
        let [length, width, height] = [obstacle.length, obstacle.width, obstacle.height];
        if !(size(length) && size(width) && size(height) && obstacle.t.abs() <= MAX_OFFSET) {
            return Err(invalid("has a size or offset out of range"));
        }
        take(1)?;
        let on = graph
            .road_point(&obstacle.road, obstacle.s, obstacle.t)
            .map_err(|error| invalid(&format!("cannot be placed: {error}")))?;
        furniture.obstacles.push(BoxObstacle {
            center: [on.x, on.y, on.z + height / 2.0],
            half_extents: [length / 2.0, width / 2.0, height / 2.0],
            yaw: on.yaw,
            pitch: 0.0,
            joined: false,
        });
    }
    Ok(furniture)
}

fn size(value: f64) -> bool {
    value > 0.0 && value <= MAX_SIZE
}

/// The straight piece of `barrier` between two points of its line on the road.
fn segment(from: Pose, to: Pose, barrier: &Barrier) -> Option<BoxObstacle> {
    let [dx, dy, dz] = [to.x - from.x, to.y - from.y, to.z - from.z];
    let flat = dx.hypot(dy);
    if flat < 1.0e-3 {
        return None;
    }
    let (yaw, pitch) = (dy.atan2(dx), dz.atan2(flat));
    // The middle of the box, along its own up axis from the road.
    let lift = (barrier.height - SKIRT) / 2.0;
    let (sin, cos) = pitch.sin_cos();
    Some(BoxObstacle {
        center: [
            (from.x + to.x) / 2.0 - lift * sin * yaw.cos(),
            (from.y + to.y) / 2.0 - lift * sin * yaw.sin(),
            (from.z + to.z) / 2.0 + lift * cos,
        ],
        half_extents: [
            flat.hypot(dz) / 2.0 + OVERLAP,
            barrier.width / 2.0,
            (barrier.height + SKIRT) / 2.0,
        ],
        yaw,
        pitch,
        joined: false,
    })
}
