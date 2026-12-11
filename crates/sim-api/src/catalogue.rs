//! The vehicles a world can use: the hand-picked ones of `sim_physics` and the
//! rows of the vehicle catalogue (data from CARLA blueprints, generic names).

use std::sync::OnceLock;

use sim_assets::{CatalogueVehicle, VehicleCatalogue};
use sim_physics::{BodyShape, VehicleSpec};

use crate::{ApiError, CatalogueRow, ErrorCode, VehicleCatalogueInfo, VehicleInfo, VehicleList};

/// The included catalogue, read once. A catalogue that does not validate is a
/// defect of the build, reported by every request that needs it.
fn included() -> Result<&'static VehicleCatalogue, ApiError> {
    static CATALOGUE: OnceLock<Result<VehicleCatalogue, String>> = OnceLock::new();
    CATALOGUE
        .get_or_init(|| VehicleCatalogue::included().map_err(|error| error.to_string()))
        .as_ref()
        .map_err(|message| ApiError::new(ErrorCode::Internal, message.clone()))
}

/// The physical model of a catalogue row, or why it has none.
fn spec_of(row: &CatalogueVehicle) -> Result<VehicleSpec, ApiError> {
    VehicleSpec::from_body(&BodyShape {
        class: row.class,
        length: row.length_m,
        width: row.width_m,
        height: row.height_m,
        wheelbase: row.wheelbase_m,
        mass_kg: row.mass_kg,
    })
    .map_err(|error| {
        ApiError::new(
            ErrorCode::InvalidArgument,
            format!("vehicle `{}` cannot be driven: {error}", row.id),
        )
        .with_hint("list_vehicle_catalogue says which vehicles are drivable")
    })
}

/// The specification of a vehicle of the catalogue, if there is one with `id`.
pub(crate) fn spec(id: &str) -> Result<Option<VehicleSpec>, ApiError> {
    included()?.find(id).map(spec_of).transpose()
}

pub(crate) fn vehicles() -> Result<VehicleList, ApiError> {
    let builtin = VehicleSpec::catalog()
        .into_iter()
        .map(|(id, spec)| VehicleInfo {
            id: id.to_string(),
            placeholder: true,
            spec,
            catalogue: None,
        });
    let catalogue = included()?.vehicles.iter().filter_map(|row| {
        spec_of(row).ok().map(|spec| VehicleInfo {
            id: row.id.clone(),
            placeholder: true,
            spec,
            catalogue: Some(row.clone()),
        })
    });
    Ok(VehicleList {
        vehicles: builtin.chain(catalogue).collect(),
    })
}

pub(crate) fn catalogue() -> Result<VehicleCatalogueInfo, ApiError> {
    let catalogue = included()?;
    Ok(VehicleCatalogueInfo {
        id: catalogue.id.clone(),
        version: catalogue.version.clone(),
        source: catalogue.source.clone(),
        license: catalogue.license.clone(),
        attribution: catalogue.attribution.clone(),
        estimate_methods: catalogue.estimate_methods.clone(),
        vehicles: catalogue
            .vehicles
            .iter()
            .map(|row| CatalogueRow {
                drivable: spec_of(row).is_ok(),
                vehicle: row.clone(),
            })
            .collect(),
    })
}
