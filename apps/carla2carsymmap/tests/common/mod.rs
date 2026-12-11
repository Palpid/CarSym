//! Shared helpers of the converter tests; each test binary uses some of them.
#![allow(dead_code)]

use std::path::PathBuf;

use sim_map::{LaneGraph, SurfaceLimits};

pub const HILL: &str = include_str!("../../../../tests/fixtures/packages/hill/map.xodr");

/// Where `ci/fetch-carla-map.sh` puts the real Town05 file (outside git).
pub fn town05_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/carla/Town05.xodr")
}

/// Rewrites the numeric attributes the way RoadRunner (the exporter of the real
/// CARLA files) prints them: sixteen digits and an exponent. Own work for tests.
pub fn roadrunner_style(xml: &str) -> String {
    const NUMERIC: &[&str] = &[
        "s",
        "x",
        "y",
        "z",
        "hdg",
        "length",
        "a",
        "b",
        "c",
        "d",
        "width",
        "sOffset",
        "tOffset",
        "curvature",
    ];
    let mut out = String::new();
    let mut rest = xml;
    while let Some(eq) = rest.find("=\"") {
        let (head, tail) = rest.split_at(eq + 2);
        out.push_str(head);
        let end = tail.find('"').expect("closing quote");
        let (value, after) = tail.split_at(end);
        let name = head[..head.len() - 2]
            .rsplit(|c: char| c.is_whitespace())
            .next()
            .unwrap_or("");
        match value.parse::<f64>() {
            Ok(n) if NUMERIC.contains(&name) => out.push_str(&format!("{n:.16e}")),
            _ => out.push_str(value),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// What the importer makes of a map, in numbers that must survive minifying.
#[derive(Debug)]
pub struct Shape {
    pub roads: usize,
    pub junctions: usize,
    pub lanes: usize,
    /// Lane-to-lane links of the lane graph.
    pub links: usize,
    /// Sum of the lane lengths, metres.
    pub lane_length: f64,
    pub vertices: usize,
    pub triangles: usize,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

pub fn shape(xodr: &str) -> Result<Shape, String> {
    let graph = LaneGraph::from_xodr(xodr).map_err(|e| e.to_string())?;
    graph.validate().map_err(|e| e.to_string())?;
    let surface = graph
        .surface(SurfaceLimits::default())
        .map_err(|e| e.to_string())?;
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut vertices = 0;
    for v in surface.mesh.patches.iter().flat_map(|p| &p.vertices) {
        vertices += 1;
        for i in 0..3 {
            min[i] = min[i].min(v[i]);
            max[i] = max[i].max(v[i]);
        }
    }
    let links = graph
        .lanes()
        .map(|l| graph.successors(&l.id).map_or(0, <[_]>::len))
        .sum();
    Ok(Shape {
        roads: graph.roads().count(),
        junctions: graph.junctions().count(),
        lanes: graph.lanes().count(),
        links,
        lane_length: graph.lanes().map(|l| l.s_end - l.s_start).sum(),
        vertices,
        triangles: surface.mesh.triangle_count(),
        min,
        max,
    })
}

/// Whether the minified map reads as the same lane graph: identical roads,
/// junctions, lanes and links; total lane length within 1 cm; mesh extents
/// within 1 mm; mesh size within 0.1 % (the tessellation adds or drops a few
/// vertices where a chord error sits at its threshold, so exact equality of
/// counts is not a property of any rounding, not even twelve digits).
pub fn equivalent(original: &Shape, minified: &Shape) -> Result<(), String> {
    let same = |what: &str, a: usize, b: usize| {
        (a == b)
            .then_some(())
            .ok_or_else(|| format!("{what}: {a} vs {b}"))
    };
    same("roads", original.roads, minified.roads)?;
    same("junctions", original.junctions, minified.junctions)?;
    same("lanes", original.lanes, minified.lanes)?;
    same("links", original.links, minified.links)?;
    let close = |what: &str, a: usize, b: usize| {
        (a.abs_diff(b) as f64 <= a as f64 / 1000.0)
            .then_some(())
            .ok_or_else(|| format!("{what}: {a} vs {b}"))
    };
    close("vertices", original.vertices, minified.vertices)?;
    close("triangles", original.triangles, minified.triangles)?;
    let length = (original.lane_length - minified.lane_length).abs();
    if length > 0.01 {
        return Err(format!(
            "lane length {} vs {}",
            original.lane_length, minified.lane_length
        ));
    }
    for i in 0..3 {
        let apart = (original.min[i] - minified.min[i])
            .abs()
            .max((original.max[i] - minified.max[i]).abs());
        if apart > 1e-3 {
            return Err(format!("extent {i} differs by {apart} m"));
        }
    }
    Ok(())
}
