#![allow(dead_code)]

pub use osm2xodr::synthetic::synthetic_eixample;

pub const FIXTURE: &str = include_str!("../fixtures/grid2x2.osm");

/// Path of the raw Eixample extract, which is kept out of git.
pub fn eixample_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/eixample.osm")
}

/// A lattice of streets at the given offsets in metres (the same in both directions), as OSM XML around the
/// coordinates of the Eixample: every street is one way (`oneway`) or two way,
/// with `tags` as its only `highway` description. Original, not OSM data.
pub fn lattice(offsets: &[f64], tags: &str, oneway: bool) -> String {
    let n = offsets.len();
    let (lat0, lon0) = (41.3917, 2.1650);
    let per_deg_lat = 111_320.0;
    let per_deg_lon = 111_320.0 * f64::to_radians(lat0).cos();
    let id = |i: usize, j: usize| (i * 100 + j + 1) as i64;
    let mut out = String::from("<?xml version=\"1.0\"?>\n<osm version=\"0.6\">\n");
    for i in 0..n {
        for j in 0..n {
            let lat = lat0 + offsets[i] / per_deg_lat;
            let lon = lon0 + offsets[j] / per_deg_lon;
            out.push_str(&format!(
                "<node id=\"{}\" lat=\"{lat:.7}\" lon=\"{lon:.7}\"/>\n",
                id(i, j)
            ));
        }
    }
    for i in 0..n {
        for (way, along_rows) in [(10_000 + i, true), (20_000 + i, false)] {
            out.push_str(&format!("<way id=\"{way}\">"));
            for k in 0..n {
                let node = if along_rows { id(i, k) } else { id(k, i) };
                out.push_str(&format!("<nd ref=\"{node}\"/>"));
            }
            // Alternate the direction of one-way streets, so that the lattice
            // can be driven all around.
            let reverse = oneway && (i % 2 == 1);
            let flag = match (oneway, reverse) {
                (false, _) => "",
                (true, false) => "<tag k=\"oneway\" v=\"yes\"/>",
                (true, true) => "<tag k=\"oneway\" v=\"-1\"/>",
            };
            out.push_str(&format!("{tags}{flag}</way>\n"));
        }
    }
    out.push_str("</osm>\n");
    out
}
