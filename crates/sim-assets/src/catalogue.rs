//! The vehicle catalogue: measured bodies of road vehicles, as data only.
//!
//! One JSON file, validated before anything is used from it. It holds numbers
//! and generic names, never a mesh, a texture or a logo; the CARLA blueprint a
//! row was read from is kept as `provenance`. `docs/VEHICLE_CATALOGUE.md` is the
//! format and the sources.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sim_core::VehicleClass;

use crate::package::{valid_id, version};
use crate::{AssetError, CATALOGUE_SCHEMA_VERSION};

/// Longest free text of the header, in bytes.
const MAX_TEXT_BYTES: usize = 500;
/// Longest explanation of how an estimate was made, in bytes.
const MAX_METHOD_BYTES: usize = 1_000;
const MAX_NAME_BYTES: usize = 64;
const MAX_PROVENANCE_BYTES: usize = 100;

const INCLUDED: &str = include_str!("../../../assets/vehicles/carla-vehicles.json");

/// Bounds on what an untrusted catalogue may make the process read.
#[derive(Debug, Clone, Copy)]
pub struct CatalogueLimits {
    pub max_bytes: usize,
    pub max_vehicles: usize,
}

impl Default for CatalogueLimits {
    fn default() -> Self {
        Self {
            max_bytes: 256 << 10,
            max_vehicles: 256,
        }
    }
}

/// A number of a row that was not measured but worked out; the catalogue's
/// `estimate_methods` say how.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Estimated {
    Wheelbase,
    Mass,
}

impl Estimated {
    fn name(self) -> &'static str {
        match self {
            Self::Wheelbase => "wheelbase",
            Self::Mass => "mass",
        }
    }
}

/// One vehicle of the catalogue. Lengths are in metres, the box is the
/// bounding box of the whole body (mirrors included).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogueVehicle {
    /// What `create_world` takes as `vehicle`.
    pub id: String,
    /// A generic description, never a maker or a model.
    pub name: String,
    pub class: VehicleClass,
    /// Wheels on the ground; the class decides it.
    pub wheels: u8,
    pub length_m: f64,
    pub width_m: f64,
    pub height_m: f64,
    pub wheelbase_m: f64,
    pub mass_kg: f64,
    /// The CARLA blueprint id that the numbers come from.
    pub provenance: String,
    /// Which numbers are estimates rather than readings.
    pub estimated: Vec<Estimated>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VehicleCatalogue {
    pub schema_version: u32,
    pub id: String,
    /// `major.minor.patch`.
    pub version: String,
    /// Where the readings come from, with the revision.
    pub source: String,
    pub license: String,
    pub attribution: String,
    /// For each estimated number, how it was worked out.
    pub estimate_methods: BTreeMap<String, String>,
    /// Ordered by id, which is unique.
    pub vehicles: Vec<CatalogueVehicle>,
}

impl VehicleCatalogue {
    /// Reads and validates a catalogue; nothing of it is used before it is valid.
    pub fn parse(text: &str, limits: &CatalogueLimits) -> Result<Self, AssetError> {
        if text.len() > limits.max_bytes {
            return Err(AssetError::Limit {
                what: "catalogue bytes",
                limit: limits.max_bytes,
            });
        }
        let value: serde_json::Value = serde_json::from_str(text).map_err(invalid)?;
        match value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
        {
            Some(v) if v == u64::from(CATALOGUE_SCHEMA_VERSION) => {}
            Some(v) => {
                return Err(AssetError::Unsupported(format!(
                    "catalogue schema_version {v} is not {CATALOGUE_SCHEMA_VERSION}"
                )));
            }
            None => return Err(refuse("`schema_version` is missing")),
        }
        let catalogue: Self = serde_json::from_value(value).map_err(invalid)?;
        catalogue.validate(limits)?;
        Ok(catalogue)
    }

    /// The catalogue that comes inside the application.
    pub fn included() -> Result<Self, AssetError> {
        Self::parse(INCLUDED, &CatalogueLimits::default())
    }

    pub fn find(&self, id: &str) -> Option<&CatalogueVehicle> {
        self.vehicles.iter().find(|vehicle| vehicle.id == id)
    }

    fn validate(&self, limits: &CatalogueLimits) -> Result<(), AssetError> {
        if !valid_id(&self.id) {
            return Err(refuse("`id` is not 1 to 64 of a-z, 0-9 and `-`"));
        }
        version("version", &self.version)?;
        for (field, text) in [
            ("source", &self.source),
            ("license", &self.license),
            ("attribution", &self.attribution),
        ] {
            text_within(field, text, MAX_TEXT_BYTES)?;
        }
        for (field, method) in &self.estimate_methods {
            if !["wheelbase", "mass"].contains(&field.as_str()) {
                return Err(refuse(format!(
                    "`estimate_methods.{field}` is not an estimate"
                )));
            }
            text_within(field, method, MAX_METHOD_BYTES)?;
        }
        if self.vehicles.is_empty() || self.vehicles.len() > limits.max_vehicles {
            return Err(AssetError::Limit {
                what: "catalogue vehicles",
                limit: limits.max_vehicles,
            });
        }
        let mut names = BTreeSet::new();
        let mut provenances = BTreeSet::new();
        for pair in self.vehicles.windows(2) {
            if pair[0].id >= pair[1].id {
                return Err(refuse(format!(
                    "vehicles must be ordered by unique id, but `{}` comes before `{}`",
                    pair[0].id, pair[1].id
                )));
            }
        }
        for vehicle in &self.vehicles {
            vehicle.validate(&self.estimate_methods)?;
            if !names.insert(&vehicle.name) || !provenances.insert(&vehicle.provenance) {
                return Err(refuse(format!(
                    "`{}` repeats the name or the provenance of another vehicle",
                    vehicle.id
                )));
            }
        }
        Ok(())
    }
}

impl CatalogueVehicle {
    fn validate(&self, methods: &BTreeMap<String, String>) -> Result<(), AssetError> {
        let id = &self.id;
        if !valid_id(id) {
            return Err(refuse(format!(
                "vehicle id `{id}` is not 1 to 64 of a-z, 0-9 and `-`"
            )));
        }
        text_within("name", &self.name, MAX_NAME_BYTES)?;
        if !self.name.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
            return Err(refuse(format!(
                "`{id}` has a name with other than printable ASCII"
            )));
        }
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b);
        if self.provenance.is_empty()
            || self.provenance.len() > MAX_PROVENANCE_BYTES
            || !self.provenance.bytes().all(plain)
        {
            return Err(refuse(format!("`{id}` has an invalid `provenance`")));
        }
        if self.wheels != self.class.wheels() {
            return Err(refuse(format!(
                "`{id}` is {:?} and must have {} wheels, not {}",
                self.class,
                self.class.wheels(),
                self.wheels
            )));
        }
        let ranges = [
            ("length_m", self.length_m, 0.5, 30.0),
            ("width_m", self.width_m, 0.3, 5.0),
            ("height_m", self.height_m, 0.4, 8.0),
            ("wheelbase_m", self.wheelbase_m, 0.2, 30.0),
            ("mass_kg", self.mass_kg, 1.0, 1.0e5),
        ];
        // A NaN is outside every range.
        if let Some(&(field, ..)) = ranges
            .iter()
            .find(|&&(_, value, min, max)| !(min..=max).contains(&value))
        {
            return Err(refuse(format!("`{id}`: `{field}` is out of range")));
        }
        if self.wheelbase_m >= self.length_m {
            return Err(refuse(format!(
                "`{id}`: `wheelbase_m` must be shorter than the length"
            )));
        }
        for pair in self.estimated.windows(2) {
            if pair[0] >= pair[1] {
                return Err(refuse(format!(
                    "`{id}`: `estimated` must be ordered and unique"
                )));
            }
        }
        for field in &self.estimated {
            if !methods.contains_key(field.name()) {
                return Err(refuse(format!(
                    "`{id}` estimates `{}` but no `estimate_methods` explains it",
                    field.name()
                )));
            }
        }
        Ok(())
    }
}

fn text_within(field: &str, text: &str, max: usize) -> Result<(), AssetError> {
    if text.trim().is_empty() || text.len() > max {
        return Err(refuse(format!(
            "`{field}` is empty or longer than {max} bytes"
        )));
    }
    Ok(())
}

fn refuse(reason: impl Into<String>) -> AssetError {
    AssetError::Catalogue(reason.into())
}

fn invalid(error: serde_json::Error) -> AssetError {
    refuse(error.to_string())
}
