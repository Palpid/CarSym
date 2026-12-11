//! Offline importer: an OpenStreetMap XML extract becomes an OpenDRIVE map and,
//! optionally, a `.carsymmap` package. This is a build-time tool: the game and
//! the core crates do not depend on it, and it never touches the network. See
//! `docs/OSM_IMPORT.md` for assumptions and limits.

pub mod network;
pub mod osm;
pub mod pack;
pub mod project;
pub mod synthetic;
pub mod xodr;

pub use network::{Network, Stats};

/// What can go wrong; none of these panic.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("not valid XML: {0}")]
    Xml(String),
    #[error("the root element is not <osm>")]
    NotOsm,
    #[error("input too large: more than {limit} {what}")]
    TooLarge { what: &'static str, limit: usize },
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("the extract has no usable road")]
    NoRoads,
    #[error("package: {0}")]
    Package(String),
}

/// Settings of one import.
#[derive(Debug, Clone)]
pub struct ImportOptions {
    /// Projection origin `(lat, lon)` in degrees; the centre of the roads when `None`.
    pub origin: Option<(f64, f64)>,
    /// Keep only nodes inside `[south, west, north, east]` (degrees).
    pub clip: Option<[f64; 4]>,
    /// `highway` values to import.
    pub highways: Vec<String>,
    /// Junction nodes closer than this, in metres, become one junction.
    pub merge_distance: f64,
    pub limits: osm::Limits,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            origin: None,
            clip: None,
            highways: ["primary", "secondary", "tertiary", "residential", "service"]
                .map(String::from)
                .to_vec(),
            merge_distance: 12.0,
            limits: osm::Limits::default(),
        }
    }
}

/// The converted map.
#[derive(Debug)]
pub struct Converted {
    pub network: Network,
    /// The `.xodr` text.
    pub xodr: String,
}

/// `source` is written into the file as a comment.
pub fn convert(
    osm_xml: &str,
    name: &str,
    source: &str,
    options: &ImportOptions,
) -> Result<Converted, ImportError> {
    let data = osm::parse(osm_xml, &options.limits)?;
    let network = network::build(&data, options)?;
    let xodr = xodr::write(&network, name, source);
    Ok(Converted { network, xodr })
}
