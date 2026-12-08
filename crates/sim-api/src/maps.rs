//! Map packages and the vehicle catalog.

use sim_assets::{EXTENSION, MapStore, Package};
use sim_core::Pose;
use sim_map::LaneId;
use sim_physics::VehicleSpec;

use crate::map::{self, package_limits};
use crate::{
    ApiError, CreateMapPackage, ErrorCode, FileAccess, Limits, MapList, MapListing, MapPackageInfo,
    PackageCreated, PackageInstalled, PackageValidation, SpawnPose, VehicleInfo, VehicleList,
};

pub(crate) fn list(maps: &MapStore, limits: &Limits) -> Result<MapList, ApiError> {
    let maps = maps
        .list(&package_limits(limits))?
        .into_iter()
        .map(|entry| {
            let manifest = entry.package.as_ref().ok().map(Package::manifest);
            MapListing {
                included: entry.included,
                version: manifest.map(|m| m.version.clone()),
                license: manifest.map(|m| m.license.clone()),
                spawn_points: manifest
                    .iter()
                    .flat_map(|m| &m.spawn_points)
                    .map(|point| point.name.clone())
                    .collect(),
                error: entry.package.as_ref().err().map(ToString::to_string),
                id: entry.id,
            }
        })
        .collect();
    Ok(MapList { maps })
}

pub(crate) fn describe(
    id: &str,
    maps: &MapStore,
    limits: &Limits,
) -> Result<MapPackageInfo, ApiError> {
    let bounds = package_limits(limits);
    let included = sim_assets::included(&bounds)?
        .iter()
        .any(|package| package.manifest().id == id);
    let package = maps.load(id, &bounds)?;
    let graph = package.graph();
    let spawn_points = package
        .manifest()
        .spawn_points
        .iter()
        .map(|point| {
            let lane = LaneId::new(point.road.clone(), point.section, point.lane);
            let pose: Pose = graph.sample(&lane, point.s)?.pose;
            Ok(SpawnPose {
                point: point.clone(),
                pose,
            })
        })
        .collect::<Result<_, ApiError>>()?;
    Ok(MapPackageInfo {
        included,
        manifest: package.manifest().clone(),
        map: map::summary(graph),
        spawn_points,
    })
}

/// The package in the file `path`.
fn read(path: &str, files: &FileAccess, limits: &Limits) -> Result<Package, ApiError> {
    let bytes = files.read_bytes(path, None, limits.max_package_bytes)?;
    Ok(Package::read(&bytes, &package_limits(limits))?)
}

pub(crate) fn validate(
    path: &str,
    files: &FileAccess,
    limits: &Limits,
) -> Result<PackageValidation, ApiError> {
    Ok(PackageValidation {
        valid: true,
        manifest: read(path, files, limits)?.manifest().clone(),
    })
}

pub(crate) fn create(
    request: CreateMapPackage,
    files: &FileAccess,
    limits: &Limits,
) -> Result<PackageCreated, ApiError> {
    if !request.output.ends_with(&format!(".{EXTENSION}")) {
        return Err(ApiError::new(
            ErrorCode::InvalidArgument,
            format!("`output` must end in .{EXTENSION}"),
        ));
    }
    let bounds = package_limits(limits);
    let source =
        |name: &str, max: usize| files.read(&format!("{}/{name}", request.source), None, max);
    let package = Package::build(
        &source("manifest.json", bounds.max_manifest_bytes)?,
        source("map.xodr", bounds.max_map_bytes)?,
        source("LICENSES", bounds.max_licenses_bytes)?,
        &bounds,
    )?;
    let bytes = package.to_bytes();
    files.create(&request.output, &bytes)?;
    Ok(PackageCreated {
        id: package.manifest().id.clone(),
        version: package.manifest().version.clone(),
        output: request.output,
        bytes: bytes.len(),
    })
}

pub(crate) fn install(
    path: &str,
    files: &FileAccess,
    maps: &MapStore,
    limits: &Limits,
) -> Result<PackageInstalled, ApiError> {
    let package = read(path, files, limits)?;
    let replaced_version = maps.install(&package, &package_limits(limits))?;
    Ok(PackageInstalled {
        id: package.manifest().id.clone(),
        version: package.manifest().version.clone(),
        replaced_version,
    })
}

pub(crate) fn vehicles() -> VehicleList {
    VehicleList {
        vehicles: VehicleSpec::catalog()
            .into_iter()
            .map(|(id, spec)| VehicleInfo {
                id,
                placeholder: true,
                spec,
            })
            .collect(),
    }
}
