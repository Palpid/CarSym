mod common;

use common::*;
use sim_map::{ImportLimits, LaneGraph, MapError};

fn unsupported(xml: &str) -> &'static str {
    match error(xml) {
        MapError::Unsupported { feature, .. } => feature,
        other => panic!("expected unsupported, got {other}"),
    }
}

fn assert_invalid(xml: &str) {
    let found = error(xml);
    assert!(matches!(found, MapError::Invalid { .. }), "{found}");
}

#[test]
fn malformed_documents_are_xml_errors() {
    for xml in [MALFORMED, "", "<OpenDRIVE>", "\u{0}\u{1}"] {
        assert!(matches!(error(xml), MapError::Xml(_)), "{xml:?}");
    }
    assert_eq!(error("<svg/>"), MapError::NotOpenDrive);
}

#[test]
fn document_type_definitions_are_refused() {
    let xml = r#"<!DOCTYPE OpenDRIVE [<!ENTITY a "aaaa">]><OpenDRIVE>&a;</OpenDRIVE>"#;
    assert!(matches!(error(xml), MapError::Xml(_)));
}

#[test]
fn input_size_and_node_count_are_bounded() {
    let small = |max_bytes, max_nodes| {
        LaneGraph::from_xodr_with_limits(
            JUNCTION,
            ImportLimits {
                max_bytes,
                max_nodes,
                ..ImportLimits::default()
            },
        )
        .map(drop)
    };
    assert_eq!(
        small(100, u32::MAX),
        Err(MapError::TooLarge {
            what: "byte",
            limit: 100
        })
    );
    assert_eq!(
        small(usize::MAX, 10),
        Err(MapError::TooLarge {
            what: "XML node",
            limit: 10
        })
    );
}

#[test]
fn deeply_nested_input_does_not_overflow_the_stack() {
    let depth = 200_000;
    let xml = format!(
        r#"<OpenDRIVE><header revMajor="1" revMinor="6"/>{}{}</OpenDRIVE>"#,
        "<userData>".repeat(depth),
        "</userData>".repeat(depth)
    );
    assert!(LaneGraph::from_xodr(&xml).is_ok());
}

#[test]
fn unimplemented_geometry_is_refused_not_approximated() {
    for shape in [
        r#"<poly3 a="0" b="0" c="0" d="0"/>"#,
        r#"<paramPoly3 aU="0" bU="1" cU="0" dU="0" aV="0" bV="0" cV="0" dV="0"/>"#,
    ] {
        let xml = OneRoad {
            shape,
            ..OneRoad::default()
        };
        unsupported(&xml.xml());
    }
}

#[test]
fn features_that_would_move_lanes_are_refused() {
    for profiles in [
        r#"<lateralProfile><superelevation s="0" a="0.1" b="0" c="0" d="0"/></lateralProfile>"#,
        r#"<lateralProfile><shape s="0" t="0" a="0" b="0.1" c="0" d="0"/></lateralProfile>"#,
        r#"<surface><CRG file="x.crg"/></surface>"#,
        r#"<include file="/etc/passwd"/>"#,
    ] {
        let xml = OneRoad {
            profiles,
            ..OneRoad::default()
        };
        unsupported(&xml.xml());
    }
    let with_lane = |attributes: &str, body: &str| {
        let lanes = format!(
            r#"<laneSection s="0"><center><lane id="0" type="none"/></center>
<right><lane id="-1" type="driving" {attributes}>{body}</lane></right></laneSection>"#
        );
        OneRoad {
            lanes: &lanes,
            ..OneRoad::default()
        }
        .xml()
    };
    let width = r#"<width sOffset="0" a="4" b="0" c="0" d="0"/>"#;
    unsupported(&with_lane(
        "",
        r#"<border sOffset="0" a="-4" b="0" c="0" d="0"/>"#,
    ));
    unsupported(&with_lane(r#"direction="reversed""#, width));
    unsupported(&with_lane(
        "",
        &format!(r#"{width}<height sOffset="0" inner="0.1" outer="0.1"/>"#),
    ));
    let single_side = ONE_LANE.replace(r#"s="0""#, r#"s="0" singleSide="true""#);
    unsupported(
        &OneRoad {
            lanes: &single_side,
            ..OneRoad::default()
        }
        .xml(),
    );
    unsupported(
        &OneRoad::default()
            .xml()
            .replace(r#"revMajor="1""#, r#"revMajor="2""#),
    );
    let direct = JUNCTION.replace(r#"name="tee""#, r#"name="tee" type="direct""#);
    unsupported(&direct);
}

#[test]
fn bad_values_are_invalid() {
    let base = OneRoad::default().xml();
    for (from, to) in [
        (r#"x="0""#, r#"x="NaN""#),
        (r#"x="0""#, r#"x="1e300""#),
        (r#"x="0""#, r#"x="east""#),
        (r#" y="0""#, ""),
        (r#"revMinor="6""#, r#"revMinor="-1""#),
        (r#"<line/>"#, ""),
        (r#"<line/>"#, r#"<arc curvature="1e9"/>"#),
        (r#"<geometry s="0""#, r#"<geometry s="1""#),
        (r#"<road id="1" length="10""#, r#"<road id="1" length="11""#),
        (r#"junction="-1""#, r#"junction="-1" rule="UK""#),
        (r#"<lane id="-1""#, r#"<lane id="-2""#),
        (r#"<lane id="-1""#, r#"<lane id="1""#),
        (r#"sOffset="0""#, r#"sOffset="1""#),
        (r#"<laneSection s="0">"#, r#"<laneSection s="2">"#),
    ] {
        assert!(base.contains(from), "{from}");
        assert_invalid(&base.replacen(from, to, 1));
    }
    // Duplicate road ids.
    let start = base.find("<road").unwrap();
    let end = base.find("</road>").unwrap() + "</road>".len();
    let twice = base.replace(
        "</OpenDRIVE>",
        &format!("{}</OpenDRIVE>", &base[start..end]),
    );
    assert_invalid(&twice);
}

#[test]
fn negative_widths_and_folded_lanes_fail_when_sampled() {
    for xml in [
        // width = 4 - s
        OneRoad::default().xml().replace(r#"b="0""#, r#"b="-1""#),
        // radius 1 m with the lane centre 2 m inside the curve
        OneRoad {
            shape: r#"<arc curvature="-1"/>"#,
            ..OneRoad::default()
        }
        .xml(),
    ] {
        let found = load(&xml).sample(&lane("1", 0, -1), 10.0);
        assert!(matches!(found, Err(MapError::Invalid { .. })), "{found:?}");
    }
}

#[test]
fn dangling_references_are_reported() {
    for (from, to) in [
        (r#"elementId="100""#, r#"elementId="999""#),
        (
            r#"elementId="2" contactPoint"#,
            r#"elementId="99" contactPoint"#,
        ),
        (r#"connectingRoad="5""#, r#"connectingRoad="99""#),
        (r#"incomingRoad="1""#, r#"incomingRoad="99""#),
        (
            r#"<laneLink from="-1" to="-1"/>"#,
            r#"<laneLink from="-7" to="-1"/>"#,
        ),
        (r#"<successor id="-1"/>"#, r#"<successor id="-7"/>"#),
    ] {
        assert!(JUNCTION.contains(from), "{from}");
        let found = error(&JUNCTION.replacen(from, to, 1));
        assert!(
            matches!(found, MapError::DanglingReference { .. }),
            "{to}: {found}"
        );
    }
}

#[test]
fn head_on_lane_links_are_rejected() {
    // Both lanes drive away from the shared section boundary.
    let xml = LINK.replacen(r#"<successor id="1"/>"#, r#"<successor id="-1"/>"#, 1);
    assert_invalid(&xml);
}

#[test]
fn damaged_fixtures_never_panic() {
    for xml in [STRAIGHT, ARC, SPIRAL, LINK, JUNCTION] {
        for cut in (0..xml.len()).step_by(7) {
            let _ = LaneGraph::from_xodr(&xml[..cut]);
        }
        for value in ["", "-1", "0", "1e9", "-1e9", "999999999999", "x"] {
            for (start, _) in xml.match_indices("=\"") {
                let open = start + 2;
                let close = open + xml[open..].find('"').unwrap();
                let damaged = format!("{}{value}{}", &xml[..open], &xml[close..]);
                if let Ok(map) = LaneGraph::from_xodr(&damaged) {
                    for lane in map.lanes() {
                        let _ = map.centerline(&lane.id, 1e5);
                    }
                }
            }
        }
    }
}

#[test]
fn oversized_ids_are_refused() {
    // Ids are copied into every lane and edge, so their length is bounded.
    let id = format!(r#"<road id="{}""#, "9".repeat(65));
    let xml = OneRoad::default().xml().replacen(r#"<road id="1""#, &id, 1);
    assert_invalid(&xml);
}

#[test]
fn links_on_non_driving_lanes_do_not_affect_the_import() {
    let lanes = ONE_LANE.replace(
        "</right>",
        r#"<lane id="-2" type="sidewalk"><link><successor id="-2"/></link>
<width sOffset="0" a="2" b="0" c="0" d="0"/></lane></right>"#,
    );
    let xml = OneRoad {
        lanes: &lanes,
        ..OneRoad::default()
    }
    .xml();
    assert_eq!(load(&xml).lanes().count(), 1);
}
