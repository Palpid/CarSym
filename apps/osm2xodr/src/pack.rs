//! `.carsymmap` packaging through `sim-assets`.

use sim_assets::{Package, PackageLimits};

use crate::ImportError;
use crate::network::{Network, RoadKind};
use crate::xodr::written_length;

/// What the package says about itself.
#[derive(Debug, Clone)]
pub struct PackOptions {
    pub id: String,
    pub version: String,
    /// SPDX expression, for example `ODbL-1.0` or `MIT`.
    pub license: String,
    pub attribution: String,
    /// Where the data came from; at most 500 bytes.
    pub source: String,
    /// Full text for the `LICENSES` file.
    pub licenses: String,
    pub spawn_points: usize,
}

/// `LICENSES` text for a map derived from OpenStreetMap.
pub fn osm_licenses(bbox: &str, extracted: &str) -> String {
    format!(
        "Map data: (c) OpenStreetMap contributors.\n\
         Licence: Open Database License (ODbL) 1.0, https://opendatacommons.org/licenses/odbl/1-0/\n\
         Source: OpenStreetMap, https://www.openstreetmap.org/copyright\n\
         Extract: bounding box {bbox} (south,west,north,east), extracted on {extracted}.\n\
         Changes: roads were filtered, projected to a local metric plane and converted to\n\
         OpenDRIVE by osm2xodr (lanes, junctions and connecting roads are generated).\n\
         \n\
         This map is a Derivative Database under the ODbL. Share-alike (ODbL 4.4) applies to\n\
         this map data only, not to the CarSym code or any other part of the game.\n"
    )
}

/// Evenly spaced spawn points on streets long enough to hold a car, at most `count` (1..=64).
fn spawn_points(network: &Network, count: usize) -> Vec<serde_json::Value> {
    let streets: Vec<_> = network
        .roads
        .iter()
        .filter(|r| matches!(r.kind, RoadKind::Street { .. }) && written_length(&r.pieces) >= 20.0)
        .collect();
    let count = count.clamp(1, 64).min(streets.len().max(1));
    let step = streets.len().div_ceil(count).max(1);
    streets
        .iter()
        .step_by(step)
        .take(count)
        .enumerate()
        .map(|(n, r)| {
            serde_json::json!({
                "name": format!("spawn-{}", n + 1),
                "road": r.id.to_string(),
                "section": 0,
                "lane": -1,
                "s": r6(written_length(&r.pieces) / 2.0),
            })
        })
        .collect()
}

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

/// A validated package of the map; its bytes are the `.carsymmap`.
pub fn pack(
    network: &Network,
    xodr: String,
    options: &PackOptions,
) -> Result<Vec<u8>, ImportError> {
    let spawns = spawn_points(network, options.spawn_points);
    if spawns.is_empty() {
        return Err(ImportError::Invalid(
            "no street long enough for a spawn point".into(),
        ));
    }
    let manifest = serde_json::json!({
        "id": options.id,
        "version": options.version,
        "schema_version": 2,
        "source_commit": options.source,
        "license": options.license,
        "attribution": options.attribution,
        "min_app_version": "0.1.0",
        "spawn_points": spawns,
    });
    let manifest =
        serde_json::to_string_pretty(&manifest).map_err(|e| ImportError::Package(e.to_string()))?;
    let package = Package::build(
        &manifest,
        xodr,
        options.licenses.clone(),
        &PackageLimits::default(),
    )
    .map_err(|e| ImportError::Package(e.to_string()))?;
    Ok(package.to_bytes())
}
