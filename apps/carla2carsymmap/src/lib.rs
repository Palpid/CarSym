//! Offline converter: a CARLA OpenDRIVE map becomes a minified OpenDRIVE and a
//! `.carsymmap` package. It is a build-time tool: the game and the core crates
//! do not depend on it, and it never touches the network. See
//! `docs/CARLA_IMPORT.md`.
//!
//! Packaging itself is `osm2xodr::pack` (one writer for every `.carsymmap`);
//! this crate only adds what is specific to CARLA files: the minifier, spawn
//! points picked from the lane graph, and the CARLA licence text.

pub mod minify;
pub mod spawn;

use osm2xodr::pack::PackOptions;
use sim_assets::{Package, PackageLimits};
use sim_map::{ImportLimits, LaneGraph, MapObjects, ObjectLimits, read_objects};

pub use minify::minify;
pub use spawn::spawn_points;

/// What can go wrong; none of these panic.
#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("not valid XML: {0}")]
    Xml(String),
    #[error("the map does not load: {0}")]
    Map(String),
    #[error("no lane is long and quiet enough for a spawn point")]
    NoSpawnPoint,
    #[error("package: {0}")]
    Package(String),
}

/// Settings of one conversion.
#[derive(Debug, Clone)]
pub struct ConvertOptions {
    pub id: String,
    pub version: String,
    /// Digits kept in numeric attributes; `None` keeps the numbers as written.
    pub digits: Option<u32>,
    /// Spawn points to write (1..=64).
    pub spawn_points: usize,
    /// SHA-256 of the input file, recorded in the package as provenance.
    pub input_sha256: String,
    /// Carry the signals, controllers and objects of the map as the optional
    /// `map.objects.json` (names and `userData` are dropped).
    pub objects: bool,
}

impl ConvertOptions {
    pub fn new(id: &str, version: &str, input_sha256: &str) -> Self {
        Self {
            id: id.to_string(),
            version: version.to_string(),
            digits: Some(10),
            spawn_points: 16,
            input_sha256: input_sha256.to_string(),
            objects: true,
        }
    }
}

/// `LICENSES` text of a package made from a CARLA map.
pub fn carla_licenses(id: &str, input_sha256: &str, digits: Option<u32>) -> String {
    let rounding = match digits {
        Some(d) => format!("numeric attributes rounded to {d} significant digits"),
        None => "numbers kept as written".to_string(),
    };
    format!(
        "Map data: CARLA Simulator, https://carla.org, (c) Computer Vision Center (CVC),\n\
         Universitat Autonoma de Barcelona (UAB).\n\
         Licences published by CARLA: CARLA specific code is MIT, CARLA specific assets are\n\
         CC-BY (https://creativecommons.org/licenses/by/4.0/). The CARLA project team has given\n\
         the CarSym owner written authorization to convert and redistribute its maps, on the\n\
         condition that CARLA is acknowledged. Third-party material stays under its own licence.\n\
         Source: the official OpenDRIVE file of the map, SHA-256 {input_sha256} (see\n\
         docs/CARLA_IMPORT.md in the CarSym repository).\n\
         Changes: this is a conversion, package id `{id}`. Whitespace between elements, comments\n\
         and processing instructions were removed ({rounding}), authoring data was removed\n\
         (vendor annotation elements; names and text of signals, objects and controllers), and spawn\n\
         points were added.\n\
         Roads, lanes, junctions and geometry are CARLA's. Signals and road objects are also\n\
         CARLA's; map.objects.json (when present) keeps only their positions, sizes, kinds and\n\
         signal grouping, without their names or authoring data.\n"
    )
}

/// The converted map.
#[derive(Debug)]
pub struct Converted {
    /// The minified `.xodr`.
    pub xodr: String,
    /// The `.carsymmap` file.
    pub package: Vec<u8>,
}

/// Minifies `xodr` and packages it. The same input and options always give the
/// same bytes.
pub fn convert(xodr: &str, options: &ConvertOptions) -> Result<Converted, ConvertError> {
    let minified = minify(xodr, options.digits)?;
    let graph = LaneGraph::from_xodr(&minified).map_err(|e| ConvertError::Map(e.to_string()))?;
    let spawns = spawn_points(&graph, options.spawn_points)?;
    let sha = &options.input_sha256;
    let pack = PackOptions {
        id: options.id.clone(),
        version: options.version.clone(),
        license: "MIT AND CC-BY-4.0".to_string(),
        attribution: "CARLA Simulator, CVC/UAB, https://carla.org".to_string(),
        source: format!("CARLA OpenDRIVE, input SHA-256 {sha}, converted by carla2carsymmap"),
        licenses: carla_licenses(&options.id, sha, options.digits),
        spawn_points: options.spawn_points,
    };
    let objects = if options.objects {
        // From the original: the minifier drops the `userData` that holds the
        // turn relation of a signal reference.
        read_objects(xodr, ImportLimits::default(), &ObjectLimits::default())
            .map_err(|e| ConvertError::Map(e.to_string()))?
    } else {
        MapObjects::default()
    };
    let manifest = serde_json::json!({
        "id": pack.id,
        "version": pack.version,
        "schema_version": 2,
        "source_commit": pack.source,
        "license": pack.license,
        "attribution": pack.attribution,
        "min_app_version": "0.1.0",
        "spawn_points": spawns,
    });
    let manifest = serde_json::to_string_pretty(&manifest)
        .map_err(|e| ConvertError::Package(e.to_string()))?;
    let package = Package::build_with_objects(
        &manifest,
        minified.clone(),
        pack.licenses.clone(),
        Some(&objects),
        &PackageLimits::default(),
    )
    .map_err(|e| ConvertError::Package(e.to_string()))?;
    Ok(Converted {
        xodr: minified,
        package: package.to_bytes(),
    })
}
