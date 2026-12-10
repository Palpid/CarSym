//! The generated surface coincides with the lane graph, is well formed, covers
//! junctions and has a bounded cost.

mod common;

use std::time::Instant;

use sim_core::{SurfaceKind, SurfaceMesh};
use sim_map::{LaneGraph, MapError, SurfaceLimits};

/// How far the surface may be from the lane graph, vertically and sideways.
const TOLERANCE: f64 = 0.012;

const FIXTURES: [&str; 9] = [
    "straight",
    "arc",
    "spiral",
    "flat",
    "link",
    "junction",
    "hill",
    "hill-junction",
    "curve",
];

fn graph(name: &str) -> LaneGraph {
    let path = format!(
        "{}/../../tests/fixtures/opendrive/{name}.xodr",
        env!("CARGO_MANIFEST_DIR")
    );
    LaneGraph::from_xodr(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn surface(graph: &LaneGraph) -> SurfaceMesh {
    graph.surface(SurfaceLimits::default()).unwrap().mesh
}

/// The highest point of the surface straight below or above `(x, y)`.
fn top(mesh: &SurfaceMesh, x: f64, y: f64) -> Option<(f64, SurfaceKind)> {
    let mut best: Option<(f64, SurfaceKind)> = None;
    for patch in &mesh.patches {
        for (triangle, &kind) in patch.triangles.iter().zip(&patch.kinds) {
            let [a, b, c] = triangle.map(|i| patch.vertices[i as usize]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            let v = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / area;
            let w = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area;
            if v >= -1e-7 && w >= -1e-7 && v + w <= 1.0 + 1e-7 {
                let z = a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2]);
                if best.is_none_or(|(found, _)| z > found) {
                    best = Some((z, kind));
                }
            }
        }
    }
    best
}

#[test]
fn every_driving_lane_lies_on_the_surface() {
    for name in FIXTURES {
        let graph = graph(name);
        let mesh = surface(&graph);
        for lane in graph.lanes() {
            for sample in graph.centerline(&lane.id, 0.43).unwrap() {
                // The centre and both edges, a hair inside the lane.
                let side = sample.width / 2.0 - TOLERANCE;
                // A widening lane is not quite square to its heading, so step
                // in far enough that the edge points stay on the road.
                let s = sample.s.clamp(lane.s_start + 0.05, lane.s_end - 0.05);
                let pose = graph.sample(&lane.id, s).unwrap().pose;
                for across in [-side, 0.0, side] {
                    let x = pose.x - across * pose.yaw.sin();
                    let y = pose.y + across * pose.yaw.cos();
                    let found = top(&mesh, x, y).unwrap_or_else(|| {
                        panic!(
                            "{name} {} s={} across={across}: no surface",
                            lane.id, sample.s
                        )
                    });
                    // Where lanes of a junction cross, the higher one counts;
                    // these fixtures are level there.
                    assert!(
                        (found.0 - pose.z).abs() <= TOLERANCE,
                        "{name} {} s={} across={across}: {} not {}",
                        lane.id,
                        sample.s,
                        found.0,
                        pose.z
                    );
                }
            }
        }
    }
}

/// straight.xodr runs along +Y from (10, 20); lane offset 0.5 to the left,
/// lane 1 3 m wide, lanes -1, -2, -3 of 3.5, 3 + 0.02 s and 2 m.
#[test]
fn the_edges_and_kinds_follow_offset_and_widths() {
    let mesh = surface(&graph("straight"));
    for s in [0.5, 33.3, 99.5] {
        let at = |t: f64| top(&mesh, 10.0 - t, 20.0 + s);
        let height = 2.0 + 0.01 * s;
        let left = 0.5 + 3.0;
        let right_driving = 0.5 - 3.5 - (3.0 + 0.02 * s);
        let edge = right_driving - 2.0;
        assert!(at(left + TOLERANCE).is_none(), "{s}");
        assert!(at(edge - TOLERANCE).is_none(), "{s}");
        for (t, kind) in [
            (left - TOLERANCE, SurfaceKind::Driving),
            (right_driving + TOLERANCE, SurfaceKind::Driving),
            (right_driving - TOLERANCE, SurfaceKind::Sidewalk),
            (edge + TOLERANCE, SurfaceKind::Sidewalk),
        ] {
            let (z, found) = at(t).unwrap_or_else(|| panic!("s={s} t={t}"));
            assert_eq!(found, kind, "s={s} t={t}");
            assert!((z - height).abs() < 1e-9, "{z} {height}");
        }
    }
}

#[test]
fn the_mesh_is_well_formed_and_repeats_exactly() {
    for name in FIXTURES {
        let graph = graph(name);
        let mesh = surface(&graph);
        assert!(mesh.triangle_count() > 0, "{name}");
        assert_eq!(mesh, surface(&graph), "{name}");
        for patch in &mesh.patches {
            assert!(patch.vertices.len() <= 4096, "{name} {}", patch.source);
            assert_eq!(patch.triangles.len(), patch.kinds.len());
            for triangle in &patch.triangles {
                let [a, b, c] = triangle.map(|i| patch.vertices[i as usize]);
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                assert!(area > 1e-6, "{name} {}: area {area}", patch.source);
            }
        }
    }
}

#[test]
fn a_junction_is_paved_between_its_lanes() {
    for (name, level) in [("junction", 0.0), ("hill-junction", 2.4)] {
        let built = graph(name).surface(SurfaceLimits::default()).unwrap();
        assert_eq!(built.unfilled_junctions, Vec::<String>::new());
        // Left of the straight lanes and inside the turn: no lane covers it.
        let (z, kind) = top(&built.mesh, 42.0, 4.5).expect(name);
        assert_eq!(kind, SurfaceKind::Junction, "{name}");
        assert!(z < level && level - z < 0.03, "{name}: {z}");
    }
}

fn road(length: f64, elevation: &str, lanes: u32, width: f64, geometry: &str) -> String {
    let lanes: String = (1..=lanes)
        .map(|n| {
            format!(
                r#"<lane id="-{n}" type="driving"><width sOffset="0" a="{width}" b="0" c="0" d="0"/></lane>"#
            )
        })
        .collect();
    format!(
        r#"<OpenDRIVE><header revMajor="1" revMinor="6"/>
<road id="1" length="{length}" junction="-1">
<planView><geometry s="0" x="0" y="0" hdg="0" length="{length}">{geometry}</geometry></planView>
<elevationProfile>{elevation}</elevationProfile>
<lanes><laneSection s="0"><right>{lanes}</right></laneSection></lanes>
</road></OpenDRIVE>"#
    )
}

fn refuse(xml: &str, limits: SurfaceLimits) -> MapError {
    let graph = LaneGraph::from_xodr(xml).unwrap();
    let started = Instant::now();
    let error = graph.surface(limits).unwrap_err();
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    error
}

#[test]
fn an_enormous_surface_is_refused_early() {
    let wide = road(1.0e6, "", 128, 3.0, "<line/>");
    let error = refuse(&wide, SurfaceLimits::default());
    assert!(matches!(error, MapError::TooLarge { .. }), "{error}");
    // Tight enough to need very short steps over a long road.
    let coil = road(
        999.0,
        "",
        1,
        0.5,
        r#"<spiral curvStart="0" curvEnd="1.0"/>"#,
    );
    let limits = SurfaceLimits {
        max_work: 100_000,
        ..SurfaceLimits::default()
    };
    let error = refuse(&coil, limits);
    assert!(matches!(error, MapError::TooLarge { .. }), "{error}");
    let limits = SurfaceLimits {
        max_triangles: 10,
        ..SurfaceLimits::default()
    };
    let error = refuse(&road(100.0, "", 2, 3.0, "<line/>"), limits);
    assert!(matches!(error, MapError::TooLarge { .. }), "{error}");
}

#[test]
fn cliffs_and_steps_are_refused() {
    for elevation in [
        r#"<elevation s="0" a="0" b="1.5" c="0" d="0"/>"#,
        r#"<elevation s="0" a="0" b="0" c="0" d="0"/><elevation s="50" a="0.5" b="0" c="0" d="0"/>"#,
        r#"<elevation s="0" a="2e7" b="0" c="0" d="0"/>"#,
    ] {
        let xml = road(100.0, elevation, 1, 3.0, "<line/>");
        let error = refuse(&xml, SurfaceLimits::default());
        assert!(matches!(error, MapError::Invalid { .. }), "{error}");
    }
}
