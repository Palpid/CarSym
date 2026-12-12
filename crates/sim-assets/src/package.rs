use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sim_core::BoxObstacle;
use sim_map::{ImportLimits, LaneGraph, LaneId, MapObjects, ObjectLimits, SurfaceLimits};

use crate::furniture::{Barrier, Furniture, RoadObstacle};
use crate::{APP_VERSION, AssetError, SCHEMA_VERSION, archive, furniture};

/// Largest difference between the declared bounds and those of the road, in
/// metres.
const BOUNDS_TOLERANCE: f64 = 0.05;
/// Longest free text of a manifest, in bytes.
const MAX_TEXT_BYTES: usize = 500;
const MAX_ID_BYTES: usize = 64;
/// Name of the optional entry with the signals and objects of the map.
pub const OBJECTS_FILE: &str = archive::OBJECTS;

/// Bounds on what an untrusted package may make the process read or build.
#[derive(Debug, Clone, Copy)]
pub struct PackageLimits {
    pub max_package_bytes: usize,
    pub max_manifest_bytes: usize,
    pub max_map_bytes: usize,
    pub max_licenses_bytes: usize,
    /// `map.objects.json`.
    pub max_objects_bytes: usize,
    pub max_spawn_points: usize,
    /// Boxes that barriers and obstacles of one map may amount to.
    pub max_boxes: usize,
    /// Its `max_bytes` is replaced by `max_map_bytes`.
    pub import: ImportLimits,
    /// Counts of the signals and objects of `map.objects.json`.
    pub objects: ObjectLimits,
    pub surface: SurfaceLimits,
}

impl Default for PackageLimits {
    fn default() -> Self {
        Self {
            max_package_bytes: 32 << 20,
            max_manifest_bytes: 64 << 10,
            max_map_bytes: 16 << 20,
            max_licenses_bytes: 256 << 10,
            max_objects_bytes: 4 << 20,
            max_spawn_points: 64,
            max_boxes: 2_048,
            import: ImportLimits {
                max_bytes: 16 << 20,
                max_nodes: 200_000,
                max_attributes: 1_000_000,
            },
            objects: ObjectLimits::default(),
            surface: SurfaceLimits {
                max_triangles: 500_000,
                ..SurfaceLimits::default()
            },
        }
    }
}

/// A named place of a lane where a vehicle may be put.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnPoint {
    pub name: String,
    pub road: String,
    pub section: u32,
    pub lane: i32,
    /// Road coordinate in metres.
    pub s: f64,
}

/// The box around the road surface, in the map frame.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    pub path: String,
    pub bytes: u64,
    /// Lowercase hexadecimal.
    pub sha256: String,
}

/// `manifest.json` of a package.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Lowercase letters, digits and hyphens; also the file name once installed.
    pub id: String,
    /// `major.minor.patch`.
    pub version: String,
    pub schema_version: u32,
    /// Revision of what the map was made from, or why there is none.
    pub source_commit: String,
    /// SPDX expression or `LicenseRef-` name; the texts are in `LICENSES`.
    pub license: String,
    pub attribution: String,
    pub min_app_version: String,
    pub bounds: Bounds,
    pub spawn_points: Vec<SpawnPoint>,
    /// Guard rails along the roads; schema 2.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub barriers: Vec<Barrier>,
    /// Fixed boxes placed in road coordinates; schema 2.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub obstacles: Vec<RoadObstacle>,
    /// Every file of the package but the manifest.
    pub files: Vec<FileEntry>,
}

/// What an author writes: a [`Manifest`] without what is computed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceManifest {
    id: String,
    version: String,
    schema_version: u32,
    source_commit: String,
    license: String,
    attribution: String,
    min_app_version: String,
    spawn_points: Vec<SpawnPoint>,
    #[serde(default)]
    barriers: Vec<Barrier>,
    #[serde(default)]
    obstacles: Vec<RoadObstacle>,
}

/// A package that has passed every check.
#[derive(Debug)]
pub struct Package {
    manifest: Manifest,
    /// The exact bytes of `manifest.json`.
    manifest_json: String,
    xodr: String,
    licenses: String,
    graph: LaneGraph,
    furniture: Furniture,
    /// The exact bytes of `map.objects.json`, if the package has one.
    objects_json: Option<String>,
}

impl Package {
    /// Makes a package from the files an author keeps: `manifest.json` without
    /// `bounds` and `files`, the map and the licence texts.
    pub fn build(
        source_manifest: &str,
        xodr: String,
        licenses: String,
        limits: &PackageLimits,
    ) -> Result<Self, AssetError> {
        Self::build_with_objects(source_manifest, xodr, licenses, None, limits)
    }

    /// As [`Package::build`], with the signals and objects of the map as
    /// `map.objects.json`. An empty `objects` adds no entry. The entry is
    /// optional and needs no `schema_version` of its own: it is one more file
    /// in `files`. A reader from before it exists refuses such a package.
    pub fn build_with_objects(
        source_manifest: &str,
        xodr: String,
        licenses: String,
        objects: Option<&MapObjects>,
        limits: &PackageLimits,
    ) -> Result<Self, AssetError> {
        check_sizes(source_manifest.len(), xodr.len(), licenses.len(), limits)?;
        let source: SourceManifest = parse(source_manifest)?;
        let graph = import(&xodr, limits)?;
        let objects_json = match objects.filter(|objects| !objects.is_empty()) {
            Some(objects) => {
                let mut json = serde_json::to_string_pretty(objects)
                    .map_err(|error| AssetError::Manifest(error.to_string()))?;
                json.push('\n');
                check_objects_size(json.len(), limits)?;
                Some(json)
            }
            None => None,
        };
        let mut files = vec![
            file_entry("map.xodr", xodr.as_bytes()),
            file_entry("LICENSES", licenses.as_bytes()),
        ];
        files.extend(
            objects_json
                .as_ref()
                .map(|json| file_entry(OBJECTS_FILE, json.as_bytes())),
        );
        let manifest = Manifest {
            id: source.id,
            version: source.version,
            schema_version: source.schema_version,
            source_commit: source.source_commit,
            license: source.license,
            attribution: source.attribution,
            min_app_version: source.min_app_version,
            bounds: bounds(&graph, limits)?,
            spawn_points: source.spawn_points,
            barriers: source.barriers,
            obstacles: source.obstacles,
            files,
        };
        let mut manifest_json = serde_json::to_string_pretty(&manifest)
            .map_err(|error| AssetError::Manifest(error.to_string()))?;
        manifest_json.push('\n');
        // Reading what was written applies exactly the checks of an install.
        Self::check(
            manifest,
            manifest_json,
            xodr,
            licenses,
            objects_json,
            graph,
            limits,
        )
    }

    /// Reads and validates a package file.
    pub fn read(bytes: &[u8], limits: &PackageLimits) -> Result<Self, AssetError> {
        let (manifest, manifest_json, xodr, licenses, objects_json) = read_files(bytes, limits)?;
        let graph = import(&xodr, limits)?;
        Self::check(
            manifest,
            manifest_json,
            xodr,
            licenses,
            objects_json,
            graph,
            limits,
        )
    }
}

/// The files of a package, as far as they can be judged without importing the
/// map: the container, the manifest and the hashes it declares.
type Files = (Manifest, String, String, String, Option<String>);

fn read_files(bytes: &[u8], limits: &PackageLimits) -> Result<Files, AssetError> {
    if bytes.len() > limits.max_package_bytes {
        return Err(AssetError::Limit {
            what: "bytes in a package",
            limit: limits.max_package_bytes,
        });
    }
    let ([manifest, xodr, licenses], objects) = archive::read(bytes)?;
    check_sizes(manifest.len(), xodr.len(), licenses.len(), limits)?;
    if let Some(objects) = objects {
        check_objects_size(objects.len(), limits)?;
    }
    let utf8 = |name: &str, bytes: &[u8]| {
        String::from_utf8(bytes.to_vec()).map_err(|_| AssetError::Entry {
            name: name.to_string(),
            reason: "is not UTF-8 text",
        })
    };
    let manifest_json = utf8("manifest.json", manifest)?;
    let xodr = utf8("map.xodr", xodr)?;
    let licenses = utf8("LICENSES", licenses)?;
    let objects_json = objects.map(|data| utf8(OBJECTS_FILE, data)).transpose()?;
    // The version decides how the rest is read.
    let value: serde_json::Value = parse(&manifest_json)?;
    check_schema_version(value.get("schema_version"))?;
    let manifest: Manifest = parse(&manifest_json)?;
    // Hashes first: nothing parses a file that is not the declared one.
    let mut expected = vec![
        ("map.xodr", xodr.as_bytes()),
        ("LICENSES", licenses.as_bytes()),
    ];
    expected.extend(
        objects_json
            .as_ref()
            .map(|json| (OBJECTS_FILE, json.as_bytes())),
    );
    if manifest.files.len() != expected.len() {
        return Err(AssetError::Manifest(if objects_json.is_some() {
            format!("`files` must list map.xodr, LICENSES and {OBJECTS_FILE}")
        } else {
            "`files` must list map.xodr and LICENSES".into()
        }));
    }
    for (name, data) in expected {
        let declared = manifest.files.iter().find(|file| file.path == name);
        let declared = declared
            .ok_or_else(|| AssetError::Manifest(format!("`files` does not list {name}")))?;
        if *declared != file_entry(name, data) {
            return Err(AssetError::Hash {
                path: name.to_string(),
            });
        }
    }
    Ok((manifest, manifest_json, xodr, licenses, objects_json))
}

impl Package {
    fn check(
        manifest: Manifest,
        manifest_json: String,
        xodr: String,
        licenses: String,
        objects_json: Option<String>,
        mut graph: LaneGraph,
        limits: &PackageLimits,
    ) -> Result<Self, AssetError> {
        check_metadata(&manifest, &licenses, limits)?;
        check_spawn_points(&manifest.spawn_points, &graph)?;
        let actual = bounds(&graph, limits)?;
        let declared = manifest.bounds;
        // JSON numbers are finite, so the comparison cannot be unordered.
        let differs = |a: [f64; 3], b: [f64; 3]| {
            a.iter()
                .zip(b)
                .any(|(a, b)| (a - b).abs() > BOUNDS_TOLERANCE)
        };
        if differs(declared.min, actual.min) || differs(declared.max, actual.max) {
            return Err(AssetError::Manifest(
                "`bounds` are not those of the road surface".into(),
            ));
        }
        if let Some(json) = &objects_json {
            let objects: MapObjects = parse(json).map_err(|error| match error {
                AssetError::Manifest(reason) => {
                    AssetError::Manifest(format!("{OBJECTS_FILE}: {reason}"))
                }
                other => other,
            })?;
            graph = graph.with_objects(objects, &limits.objects)?;
        }
        let furniture = furniture::build(
            &manifest.barriers,
            &manifest.obstacles,
            &graph,
            limits.max_boxes,
        )?;
        Ok(Self {
            manifest,
            manifest_json,
            xodr,
            licenses,
            graph,
            furniture,
            objects_json,
        })
    }

    /// The package file. The same package always gives the same bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        archive::write(
            [
                self.manifest_json.as_bytes(),
                self.xodr.as_bytes(),
                self.licenses.as_bytes(),
            ],
            self.objects_json.as_deref().map(str::as_bytes),
        )
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn xodr(&self) -> &str {
        &self.xodr
    }

    pub fn licenses(&self) -> &str {
        &self.licenses
    }

    /// The imported `map.xodr`.
    pub fn graph(&self) -> &LaneGraph {
        &self.graph
    }

    pub fn into_graph(self) -> LaneGraph {
        self.graph
    }

    /// The signals and objects of the map, if the package carries them.
    pub fn map_objects(&self) -> Option<&MapObjects> {
        self.graph.map_objects()
    }

    /// The guard rails, as the boxes that vehicles collide with.
    pub fn barriers(&self) -> &[BoxObstacle] {
        &self.furniture.barriers
    }

    /// The other fixed objects of the map.
    pub fn obstacles(&self) -> &[BoxObstacle] {
        &self.furniture.obstacles
    }
}

/// What a manifest says about itself, whatever the map holds.
fn check_metadata(
    manifest: &Manifest,
    licenses: &str,
    limits: &PackageLimits,
) -> Result<(), AssetError> {
    let invalid = |reason: String| AssetError::Manifest(reason);
    check_schema_version(Some(&manifest.schema_version.into()))?;
    if manifest.schema_version < 2
        && !(manifest.barriers.is_empty() && manifest.obstacles.is_empty())
    {
        return Err(invalid(
            "barriers and obstacles need schema_version 2".into(),
        ));
    }
    if !valid_id(&manifest.id) {
        return Err(invalid(format!(
            "`id` must be 1 to {MAX_ID_BYTES} lowercase letters, digits or hyphens, \
                 starting with a letter or digit, and not a device name"
        )));
    }
    version("version", &manifest.version)?;
    let needed = version("min_app_version", &manifest.min_app_version)?;
    if needed > version("application version", APP_VERSION)? {
        return Err(AssetError::Unsupported(format!(
            "it needs application version {} or later, this is {APP_VERSION}",
            manifest.min_app_version
        )));
    }
    for (field, text) in [
        ("source_commit", &manifest.source_commit),
        ("license", &manifest.license),
        ("attribution", &manifest.attribution),
    ] {
        if text.trim().is_empty() || text.len() > MAX_TEXT_BYTES {
            return Err(invalid(format!(
                "`{field}` must have 1 to {MAX_TEXT_BYTES} bytes"
            )));
        }
    }
    if licenses.trim().is_empty() {
        return Err(invalid("LICENSES is empty".into()));
    }
    check_spawn_names(&manifest.spawn_points, limits)
}

/// The manifest of a package file, checked without importing its map: enough to
/// list it. Only [`Package::read`] says that the map can be used.
pub(crate) fn read_manifest(bytes: &[u8], limits: &PackageLimits) -> Result<Manifest, AssetError> {
    let (manifest, _, _, licenses, _) = read_files(bytes, limits)?;
    check_metadata(&manifest, &licenses, limits)?;
    Ok(manifest)
}

/// What a list of maps shows of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub version: String,
    pub license: String,
    pub spawn_points: Vec<String>,
}

impl Summary {
    pub(crate) fn new(version: String, license: String, points: &[SpawnPoint]) -> Self {
        Self {
            version,
            license,
            spawn_points: points.iter().map(|point| point.name.clone()).collect(),
        }
    }
}

const CIRCUIT_MANIFEST: &str = include_str!("../../../assets/maps/carsym-circuit/manifest.json");

/// The ids and summaries of the included maps, without building them.
pub(crate) fn included_summaries() -> Result<Vec<(String, Summary)>, AssetError> {
    let source: SourceManifest = parse(CIRCUIT_MANIFEST)?;
    let summary = Summary::new(source.version, source.license, &source.spawn_points);
    Ok(vec![(source.id, summary)])
}

/// The maps that come inside the application.
pub fn included(limits: &PackageLimits) -> Result<Vec<Package>, AssetError> {
    Ok(vec![Package::build(
        CIRCUIT_MANIFEST,
        include_str!("../../../assets/maps/carsym-circuit/map.xodr").to_string(),
        include_str!("../../../assets/maps/carsym-circuit/LICENSES").to_string(),
        limits,
    )?])
}

/// Names that Windows keeps for devices, with any extension.
fn device_name(id: &str) -> bool {
    let numbered = |prefix: &str| {
        id.strip_prefix(prefix)
            .is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
    };
    matches!(id, "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
}

/// Safe as a file name on every platform.
pub(crate) fn valid_id(id: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    !device_name(id)
        && id.len() <= MAX_ID_BYTES
        && id.bytes().next().is_some_and(plain)
        && id.bytes().all(|b| plain(b) || b == b'-')
}

fn parse<'a, T: Deserialize<'a>>(json: &'a str) -> Result<T, AssetError> {
    serde_json::from_str(json).map_err(|error| AssetError::Manifest(error.to_string()))
}

fn check_schema_version(declared: Option<&serde_json::Value>) -> Result<(), AssetError> {
    match declared.and_then(serde_json::Value::as_u64) {
        Some(version) if (1..=u64::from(SCHEMA_VERSION)).contains(&version) => Ok(()),
        Some(version) => Err(AssetError::Unsupported(format!(
            "schema_version {version} is not 1 to {SCHEMA_VERSION}"
        ))),
        None => Err(AssetError::Manifest("`schema_version` is missing".into())),
    }
}

pub(crate) fn version(field: &str, text: &str) -> Result<[u32; 3], AssetError> {
    let parts: Vec<u32> = text
        .split('.')
        .map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            part.parse().ok().filter(|_| digits)
        })
        .collect::<Option<_>>()
        .unwrap_or_default();
    parts
        .try_into()
        .map_err(|_| AssetError::Manifest(format!("`{field}` is not major.minor.patch")))
}

fn check_objects_size(size: usize, limits: &PackageLimits) -> Result<(), AssetError> {
    if size > limits.max_objects_bytes {
        return Err(AssetError::Limit {
            what: "bytes in map.objects.json",
            limit: limits.max_objects_bytes,
        });
    }
    Ok(())
}

fn check_sizes(
    manifest: usize,
    map: usize,
    licenses: usize,
    limits: &PackageLimits,
) -> Result<(), AssetError> {
    for (what, size, limit) in [
        (
            "bytes in manifest.json",
            manifest,
            limits.max_manifest_bytes,
        ),
        ("bytes in map.xodr", map, limits.max_map_bytes),
        ("bytes in LICENSES", licenses, limits.max_licenses_bytes),
    ] {
        if size > limit {
            return Err(AssetError::Limit { what, limit });
        }
    }
    Ok(())
}

fn import(xodr: &str, limits: &PackageLimits) -> Result<LaneGraph, AssetError> {
    let import = ImportLimits {
        max_bytes: limits.max_map_bytes,
        ..limits.import
    };
    let graph = LaneGraph::from_xodr_with_limits(xodr, import)?;
    graph.validate()?;
    Ok(graph)
}

fn bounds(graph: &LaneGraph, limits: &PackageLimits) -> Result<Bounds, AssetError> {
    let surface = graph.surface(limits.surface)?;
    let mut bounds = Bounds {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };
    for vertex in surface.mesh.patches.iter().flat_map(|p| &p.vertices) {
        let sides = bounds.min.iter_mut().zip(&mut bounds.max);
        for ((min, max), &value) in sides.zip(vertex) {
            *min = min.min(value);
            *max = max.max(value);
        }
    }
    if surface.mesh.vertex_count() == 0 {
        return Err(AssetError::Manifest("the map has no road surface".into()));
    }
    Ok(bounds)
}

fn check_spawn_points(points: &[SpawnPoint], graph: &LaneGraph) -> Result<(), AssetError> {
    for point in points {
        let lane = LaneId::new(point.road.clone(), point.section, point.lane);
        graph.sample(&lane, point.s).map_err(|error| {
            AssetError::Manifest(format!(
                "spawn point `{}` is not on the map: {error}",
                point.name
            ))
        })?;
    }
    Ok(())
}

fn check_spawn_names(points: &[SpawnPoint], limits: &PackageLimits) -> Result<(), AssetError> {
    if points.is_empty() {
        return Err(AssetError::Manifest("there are no `spawn_points`".into()));
    }
    if points.len() > limits.max_spawn_points {
        return Err(AssetError::Limit {
            what: "spawn points",
            limit: limits.max_spawn_points,
        });
    }
    let mut names = BTreeSet::new();
    for point in points {
        let invalid =
            |reason: &str| AssetError::Manifest(format!("spawn point `{}` {reason}", point.name));
        if point.name.is_empty() || point.name.len() > MAX_ID_BYTES {
            return Err(invalid("has an empty or too long name"));
        }
        if !names.insert(&point.name) {
            return Err(invalid("is declared twice"));
        }
    }
    Ok(())
}

fn file_entry(path: &str, data: &[u8]) -> FileEntry {
    FileEntry {
        path: path.to_string(),
        bytes: data.len() as u64,
        sha256: Sha256::digest(data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    }
}
