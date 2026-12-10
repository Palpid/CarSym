#![allow(dead_code)]

use osm2xodr::project::Projection;

pub const FIXTURE: &str = include_str!("../fixtures/grid2x2.osm");

/// Path of the raw Eixample extract, which is kept out of git.
pub fn eixample_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/eixample.osm")
}

/// An original, synthetic stand-in for the Eixample: 5 x 5 street axes (4 x 4
/// blocks) 133.3 m apart, rotated 45 degrees like Cerda's grid, around the real
/// coordinates of the district. It is not OpenStreetMap data.
///
/// Lattice points are in half-blocks (`-1..=9`); streets run along `u` or `v`
/// at even values, with a node in the middle of every block and a 66 m stub
/// past each end of the grid (dead ends). Streets of one direction alternate
/// one-way and two-way, one is a four-lane avenue and one a primary road.
pub fn synthetic_eixample() -> String {
    let projection = Projection::new(41.3917, 2.1650);
    let half = 133.3 / 2.0;
    let (sin, cos) = std::f64::consts::FRAC_PI_4.sin_cos();
    let id = |u: i32, v: i32| i64::from((u + 1) * 100 + (v + 1) + 1);
    let mut out = String::from("<?xml version=\"1.0\"?>\n<osm version=\"0.6\">\n");
    for u in -1..=9 {
        for v in -1..=9 {
            let (a, b) = (f64::from(u - 4) * half, f64::from(v - 4) * half);
            let (lat, lon) = projection.inverse(a * cos - b * sin, a * sin + b * cos);
            out.push_str(&format!(
                "<node id=\"{}\" lat=\"{lat:.7}\" lon=\"{lon:.7}\"/>\n",
                id(u, v)
            ));
        }
    }
    for direction in 0..2 {
        for street in 0..5 {
            let tags = match (direction, street) {
                (0, 2) => "<tag k=\"highway\" v=\"secondary\"/><tag k=\"lanes\" v=\"4\"/>",
                (1, 2) => "<tag k=\"highway\" v=\"primary\"/>",
                (_, 0 | 4) => "<tag k=\"highway\" v=\"tertiary\"/>",
                (_, s) if (s + direction) % 4 == 1 => {
                    "<tag k=\"highway\" v=\"residential\"/><tag k=\"oneway\" v=\"yes\"/>"
                }
                (_, 3) if direction == 0 => {
                    "<tag k=\"highway\" v=\"residential\"/><tag k=\"oneway\" v=\"-1\"/>"
                }
                _ => "<tag k=\"highway\" v=\"residential\"/>",
            };
            out.push_str(&format!("<way id=\"{}\">", 1000 + direction * 10 + street));
            for along in -1..=9 {
                let (u, v) = if direction == 0 {
                    (along, 2 * street)
                } else {
                    (2 * street, along)
                };
                out.push_str(&format!("<nd ref=\"{}\"/>", id(u, v)));
            }
            out.push_str(&format!("{tags}</way>\n"));
        }
    }
    out.push_str("</osm>\n");
    out
}
