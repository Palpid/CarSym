use sim_core::Pose;
use sim_map::{
    DrivingDirection, ImportLimits, Lane, LaneGraph, LaneId, MapError, RoadSurface, SurfaceLimits,
};

use crate::{ApiError, ErrorCode, vehicle_spec};
use crate::{FileAccess, LaneInfo, LanePoint, Limits, MapInfo, MapSource, MapSummary};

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
        max_attributes: limits.max_map_attributes,
    };
    let graph = LaneGraph::from_xodr_with_limits(xml, import)?;
    // So that an accepted map does not fail later, part way along a lane.
    graph.validate()?;
    Ok(graph)
}

/// The road coordinate where a vehicle is put on `lane` unless told otherwise:
/// half its length inside the end where traffic enters, so that it does not
/// hang over the start of a road.
fn entry(lane: &Lane) -> f64 {
    let [half_length, ..] = vehicle_spec().chassis_half_extents;
    let inward = half_length.min((lane.s_end - lane.s_start) / 2.0);
    match lane.direction {
        DrivingDirection::Forward => lane.s_start + inward,
        DrivingDirection::Backward => lane.s_end - inward,
    }
}

pub(crate) fn surface(graph: &LaneGraph, limits: &Limits) -> Result<RoadSurface, ApiError> {
    let bounds = SurfaceLimits {
        max_triangles: limits.max_surface_triangles,
        ..SurfaceLimits::default()
    };
    Ok(graph.surface(bounds)?)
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

pub(crate) fn info(graph: &LaneGraph, limits: &Limits) -> Result<MapInfo, ApiError> {
    let max = limits.max_listed_map_items;
    let lanes = graph
        .lanes()
        .take(max)
        .map(|lane| {
            let sample = graph.sample(&lane.id, entry(lane))?;
            Ok(LaneInfo {
                id: lane.id.clone(),
                lane_type: lane.lane_type,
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

/// Position on the road and heading for a point of a lane.
pub(crate) fn lane_pose(graph: Option<&LaneGraph>, point: &LanePoint) -> Result<Pose, ApiError> {
    let graph = graph.ok_or_else(|| {
        ApiError::new(ErrorCode::UnknownLane, "the world has no map")
            .with_hint("create the world with a map, or spawn at a pose")
    })?;
    let id = LaneId::new(point.road.clone(), point.section, point.lane);
    let lane = graph
        .lane(&id)
        .ok_or_else(|| ApiError::from(MapError::UnknownLane(id.clone())))?;
    Ok(graph
        .sample(&id, point.s.unwrap_or_else(|| entry(lane)))?
        .pose)
}
