#![allow(dead_code)]

pub use osm2xodr::synthetic::synthetic_eixample;

pub const FIXTURE: &str = include_str!("../fixtures/grid2x2.osm");

/// Path of the raw Eixample extract, which is kept out of git.
pub fn eixample_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/eixample.osm")
}
