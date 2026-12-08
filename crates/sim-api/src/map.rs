use sim_core::Pose;
use sim_map::{DrivingDirection, ImportLimits, Lane, LaneGraph, LaneId, MapError};

use crate::{ApiError, ErrorCode};
use crate::{FileAccess, LaneInfo, LanePoint, Limits, MapInfo, MapSource, MapSummary};

/// Highest lane elevation that still counts as the flat ground, in metres.
const FLAT_TOLERANCE: f64 = 0.01;

pub(crate) fn load(
    source: &MapSource,
    files: &FileAccess,
    sibling: Option<&str>,
    limits: &Limits,
) -> Result<LaneGraph, ApiError> {
    let from_file;
    let xml = match source {
        MapSource::Xodr(xml) => xml,
        MapSource::Path(path) => {
            from_file = files.read(path, sibling, limits.max_map_bytes)?;
            &from_file
        }
    };
    let import = ImportLimits {
        max_bytes: limits.max_map_bytes,
        max_nodes: limits.max_map_nodes,
    };
    Ok(LaneGraph::from_xodr_with_limits(xml, import)?)
}

/// The road coordinate at which traffic enters `lane`.
fn entry(lane: &Lane) -> f64 {
    match lane.direction {
        DrivingDirection::Forward => lane.s_start,
        DrivingDirection::Backward => lane.s_end,
    }
}

pub(crate) fn summary(graph: &LaneGraph) -> MapSummary {
    let header = graph.header();
    MapSummary {
        name: header.name.clone(),
        revision: format!("{}.{}", header.rev_major, header.rev_minor),
        roads: graph.roads().count(),
        junctions: graph.junctions().count(),
        driving_lanes: graph.lanes().count(),
    }
}

/// Import alone does not evaluate geometry, so every lane is sampled once.
pub(crate) fn check_lanes(graph: &LaneGraph) -> Result<(), ApiError> {
    for lane in graph.lanes() {
        graph.sample(&lane.id, entry(lane))?;
    }
    Ok(())
}

pub(crate) fn info(graph: &LaneGraph, limits: &Limits) -> Result<MapInfo, ApiError> {
    let max = limits.max_listed_map_items;
    let lanes = graph
        .lanes()
        .take(max)
        .map(|lane| {
            let sample = graph.sample(&lane.id, entry(lane))?;
            Ok(LaneInfo {
                id: lane.id.clone(),
                direction: lane.direction,
                s_start: lane.s_start,
                s_end: lane.s_end,
                predecessors: graph.predecessors(&lane.id)?.to_vec(),
                successors: graph.successors(&lane.id)?.to_vec(),
                spawn_pose: sample.pose,
                width: sample.width,
            })
        })
        .collect::<Result<_, MapError>>()?;
    let summary = summary(graph);
    Ok(MapInfo {
        truncated: summary.roads > max || summary.driving_lanes > max,
        roads: graph.roads().take(max).cloned().collect(),
        lanes,
        summary,
    })
}

/// Position and heading on the flat ground for a point of a lane.
pub(crate) fn lane_pose(graph: Option<&LaneGraph>, point: &LanePoint) -> Result<Pose, ApiError> {
    let graph = graph.ok_or_else(|| {
        ApiError::new(ErrorCode::UnknownLane, "the world has no map")
            .with_hint("create the world with a map, or spawn at a pose")
    })?;
    let id = LaneId::new(point.road.clone(), point.section, point.lane);
    let lane = graph
        .lane(&id)
        .ok_or_else(|| ApiError::from(MapError::UnknownLane(id.clone())))?;
    let pose = graph
        .sample(&id, point.s.unwrap_or_else(|| entry(lane)))?
        .pose;
    if pose.z.abs() > FLAT_TOLERANCE {
        return Err(ApiError::new(
            ErrorCode::UnsupportedElevation,
            format!(
                "lane {id} is at {:.2} m, but physics has only flat ground at 0",
                pose.z
            ),
        )
        .with_hint("spawn at a pose, or use a flat part of the map"));
    }
    Ok(pose)
}
