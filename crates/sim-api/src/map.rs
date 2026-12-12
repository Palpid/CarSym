use sha2::{Digest, Sha256};
use sim_assets::{MapStore, Package, PackageLimits, SpawnPoint};
use sim_core::{BoxObstacle, Pose};
use sim_map::{
    DrivingDirection, ImportLimits, Lane, LaneGraph, LaneId, MapError, RoadSurface, SurfaceLimits,
};
use sim_physics::VehicleSpec;
use sim_replay::RecordedMap;

use crate::{ApiError, ErrorCode, vehicle_spec};
use crate::{
    FileAccess, LaneInfo, LanePoint, Limits, MapInfo, MapObjectCounts, MapSource, MapSummary,
};

/// A map ready to use, with the spawn points and the fixed objects of its
/// package if it has one.
pub(crate) struct LoadedMap {
    pub graph: LaneGraph,
    pub spawn_points: Vec<SpawnPoint>,
    pub barriers: Vec<BoxObstacle>,
    pub obstacles: Vec<BoxObstacle>,
    /// What a recording keeps to find the same map again; only packages have it.
    pub identity: Option<RecordedMap>,
}

pub(crate) fn package_limits(limits: &Limits) -> PackageLimits {
    PackageLimits {
        max_package_bytes: limits.max_package_bytes,
        max_map_bytes: limits.max_map_bytes,
        max_boxes: limits.max_map_boxes,
        import: import_limits(limits),
        surface: surface_limits(limits),
        ..PackageLimits::default()
    }
}

fn import_limits(limits: &Limits) -> ImportLimits {
    ImportLimits {
        max_bytes: limits.max_map_bytes,
        max_nodes: limits.max_map_nodes,
        max_attributes: limits.max_map_attributes,
    }
}

fn surface_limits(limits: &Limits) -> SurfaceLimits {
    SurfaceLimits {
        max_triangles: limits.max_surface_triangles,
        ..SurfaceLimits::default()
    }
}

pub(crate) fn load(
    source: &MapSource,
    files: &FileAccess,
    maps: &MapStore,
    sibling: Option<&str>,
    limits: &Limits,
) -> Result<LoadedMap, ApiError> {
    let from_file;
    let xml = match source {
        MapSource::Package(id) => {
            let package = maps.load(id, &package_limits(limits))?;
            return Ok(from_package(package));
        }
        MapSource::Xodr(xml) => xml,
        MapSource::Path(path) => {
            from_file = files.read(path, sibling, limits.max_map_bytes)?;
            &from_file
        }
    };
    let graph = LaneGraph::from_xodr_with_limits(xml, import_limits(limits))?;
    // So that an accepted map does not fail later, part way along a lane.
    graph.validate()?;
    Ok(LoadedMap {
        graph,
        spawn_points: Vec::new(),
        barriers: Vec::new(),
        obstacles: Vec::new(),
        identity: None,
    })
}

fn from_package(package: Package) -> LoadedMap {
    let identity = RecordedMap {
        id: package.manifest().id.clone(),
        version: package.manifest().version.clone(),
        sha256: Sha256::digest(package.to_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    };
    LoadedMap {
        identity: Some(identity),
        spawn_points: package.manifest().spawn_points.clone(),
        barriers: package.barriers().to_vec(),
        obstacles: package.obstacles().to_vec(),
        graph: package.into_graph(),
    }
}

/// The road coordinate where a vehicle is put on `lane` unless told otherwise:
/// half its length inside the end where traffic enters, so that it does not
/// hang over the start of a road.
fn entry(lane: &Lane, spec: &VehicleSpec) -> f64 {
    let [half_length, ..] = spec.chassis_half_extents;
    let inward = half_length.min((lane.s_end - lane.s_start) / 2.0);
    match lane.direction {
        DrivingDirection::Forward => lane.s_start + inward,
        DrivingDirection::Backward => lane.s_end - inward,
    }
}

pub(crate) fn surface(graph: &LaneGraph, limits: &Limits) -> Result<RoadSurface, ApiError> {
    Ok(graph.surface(surface_limits(limits))?)
}

pub(crate) fn summary(graph: &LaneGraph) -> MapSummary {
    let header = graph.header();
    MapSummary {
        name: header.name.clone(),
        revision: format!("{}.{}", header.rev_major, header.rev_minor),
        roads: graph.roads().count(),
        junctions: graph.junctions().count(),
        driving_lanes: graph.lanes().count(),
        objects: graph.map_objects().map(|found| MapObjectCounts {
            signals: found.signals.len(),
            signal_references: found.signal_references.len(),
            controllers: found.controllers.len(),
            objects: found.objects.len(),
        }),
    }
}

pub(crate) fn info(graph: &LaneGraph, limits: &Limits) -> Result<MapInfo, ApiError> {
    let max = limits.max_listed_map_items;
    let lanes = graph
        .lanes()
        .take(max)
        .map(|lane| {
            let sample = graph.sample(&lane.id, entry(lane, &vehicle_spec()))?;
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
pub(crate) fn lane_pose(
    graph: Option<&LaneGraph>,
    point: &LanePoint,
    spec: &VehicleSpec,
) -> Result<Pose, ApiError> {
    let graph = graph.ok_or_else(|| {
        ApiError::new(ErrorCode::UnknownLane, "the world has no map")
            .with_hint("create the world with a map, or spawn at a pose")
    })?;
    let id = LaneId::new(point.road.clone(), point.section, point.lane);
    let lane = graph
        .lane(&id)
        .ok_or_else(|| ApiError::from(MapError::UnknownLane(id.clone())))?;
    Ok(graph
        .sample(&id, point.s.unwrap_or_else(|| entry(lane, spec)))?
        .pose)
}
