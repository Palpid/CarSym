//! Untrusted documents: bounded import work, whole-lane validation and the
//! OpenDRIVE constructs that were silently accepted or dropped.

mod common;

use std::fmt::Write;
use std::time::{Duration, Instant};

use common::*;
use sim_map::{ImportLimits, LaneGraph, LaneType, MapError};

fn attributes(count: usize, prefix: &str) -> String {
    (0..count).fold(String::new(), |mut text, i| {
        write!(text, " {prefix}{i}=\"1\"").unwrap();
        text
    })
}

/// The refusal, which must come quickly whatever the document is made of.
fn refused_quickly(xml: &str) -> &'static str {
    let started = Instant::now();
    let found = error(xml);
    let taken = started.elapsed();
    assert!(taken < Duration::from_secs(5), "took {taken:?}");
    match found {
        MapError::TooLarge { what, .. } => what,
        other => panic!("expected a size limit, got {other}"),
    }
}

fn document(body: &str) -> String {
    format!(r#"<OpenDRIVE><header revMajor="1" revMinor="6"/>{body}</OpenDRIVE>"#)
}

#[test]
fn an_element_with_very_many_attributes_is_refused_quickly() {
    let xml = document(&format!("<x{}/>", attributes(320_000, "a")));
    assert_eq!(refused_quickly(&xml), "attributes per element");
}

#[test]
fn very_many_namespace_declarations_are_refused_quickly() {
    // Few per element, so that only the total can catch them: each nested
    // element inherits all of them.
    let mut body = String::new();
    for element in 0..4_000 {
        write!(body, "<x{}>", attributes(60, &format!("xmlns:n{element}_"))).unwrap();
    }
    body.push_str(&"</x>".repeat(4_000));
    assert_eq!(refused_quickly(&document(&body)), "namespace declaration");
}

#[test]
fn the_total_number_of_attributes_is_bounded() {
    let xml = document(&format!("<x{}/>", attributes(8, "a")).repeat(100));
    let limits = ImportLimits {
        max_attributes: 500,
        ..ImportLimits::default()
    };
    assert_eq!(
        LaneGraph::from_xodr_with_limits(&xml, limits).map(drop),
        Err(MapError::TooLarge {
            what: "attribute",
            limit: 500
        })
    );
}

#[test]
fn quoted_commented_and_cdata_text_is_not_counted_as_attributes() {
    let noise = "a=1 ".repeat(1_000);
    let road = OneRoad {
        road_attributes: &format!(r#"name="x > y {noise} <" other='" > {noise}'"#),
        ..OneRoad::default()
    }
    .xml();
    // A `<` is not allowed inside an attribute value.
    let road = road.replace(" <\"", " \"");
    let xml = road.replace(
        "<header",
        &format!(
            "<!-- <x {noise}> --><?note <x {noise} ?><userData><![CDATA[<x {noise}>]]></userData><header"
        ),
    );
    load(&xml);
}

#[test]
fn every_drivable_lane_type_enters_the_graph_with_its_type() {
    for (name, expected) in [
        ("driving", LaneType::Driving),
        ("entry", LaneType::Entry),
        ("exit", LaneType::Exit),
        ("onRamp", LaneType::OnRamp),
        ("offRamp", LaneType::OffRamp),
        ("connectingRamp", LaneType::ConnectingRamp),
        ("bidirectional", LaneType::Bidirectional),
    ] {
        let lanes = ONE_LANE.replace("\"driving\"", &format!("\"{name}\""));
        let graph = load(
            &OneRoad {
                lanes: &lanes,
                ..OneRoad::default()
            }
            .xml(),
        );
        let found: Vec<_> = graph.lanes().map(|l| l.lane_type).collect();
        assert_eq!(found, [expected], "{name}");
    }
    for name in ["shoulder", "sidewalk", "parking", "none"] {
        let lanes = ONE_LANE.replace("\"driving\"", &format!("\"{name}\""));
        let xml = OneRoad {
            lanes: &lanes,
            ..OneRoad::default()
        }
        .xml();
        assert_eq!(load(&xml).lanes().count(), 0, "{name}");
    }
}

/// Two roads that both end at the same point: one-way lanes meet head-on there,
/// but a bidirectional lane can be left and entered through either end.
#[test]
fn a_bidirectional_lane_connects_in_both_directions() {
    let road = |id: u32, x: f64, heading: f64, kind: &str, link: &str| {
        format!(
            r#"<road id="{id}" length="10" junction="-1">{link}
<planView><geometry s="0" x="{x}" y="0" hdg="{heading}" length="10"><line/></geometry></planView>
<lanes><laneSection s="0"><right><lane id="-1" type="{kind}">
<link><successor id="-1"/></link><width sOffset="0" a="3" b="0" c="0" d="0"/>
</lane></right></laneSection></lanes></road>"#
        )
    };
    let link = |other: u32| {
        format!(
            r#"<link><successor elementType="road" elementId="{other}" contactPoint="end"/></link>"#
        )
    };
    let xml = document(&format!(
        "{}{}",
        road(1, 0.0, 0.0, "driving", &link(2)),
        road(2, 20.0, std::f64::consts::PI, "bidirectional", &link(1)),
    ));
    let graph = load(&xml);
    let (one_way, two_way) = (lane("1", 0, -1), lane("2", 0, -1));
    assert_eq!(
        graph.successors(&one_way).unwrap(),
        std::slice::from_ref(&two_way)
    );
    assert_eq!(graph.successors(&two_way).unwrap(), []);
    assert_eq!(graph.predecessors(&two_way).unwrap(), [one_way]);
}

#[test]
fn a_repeated_lane_block_is_refused_not_dropped() {
    let right = r#"<right><lane id="-1" type="driving"><width sOffset="0" a="4" b="0" c="0" d="0"/></lane></right>"#;
    for lanes in [
        format!(r#"<laneSection s="0">{right}{right}</laneSection>"#),
        format!(r#"<laneSection s="0"><center/><center/>{right}</laneSection>"#),
    ] {
        let xml = OneRoad {
            lanes: &lanes,
            ..OneRoad::default()
        }
        .xml();
        assert!(matches!(error(&xml), MapError::Invalid { .. }), "{lanes}");
    }
}

#[test]
fn a_reference_line_with_a_jump_is_refused() {
    let two = |x: f64, heading: f64| {
        OneRoad::default().xml().replace(
            r#"length="10"><line/></geometry>"#,
            &format!(
                r#"length="5"><line/></geometry><geometry s="5" x="{x}" y="0" hdg="{heading}" length="5"><line/></geometry>"#
            ),
        )
    };
    load(&two(5.0, 0.0));
    load(&two(5.004, std::f64::consts::TAU));
    for xml in [two(6.0, 0.0), two(5.0, 0.5)] {
        assert!(matches!(error(&xml), MapError::Invalid { .. }));
    }
}

#[test]
fn the_total_turn_of_the_reference_lines_is_bounded() {
    let spiral = OneRoad {
        shape: r#"<spiral curvStart="0" curvEnd="1"/>"#,
        length: 900.0,
        ..OneRoad::default()
    }
    .xml();
    let start = spiral.find("<road").unwrap();
    let end = spiral.find("</road>").unwrap() + "</road>".len();
    let roads: String = (0..2_000)
        .map(|i| spiral[start..end].replace(r#"road id="1""#, &format!(r#"road id="{i}""#)))
        .collect();
    assert_eq!(
        refused_quickly(&document(&roads)),
        "radian of reference line turn"
    );
}

/// Both lanes are fine where traffic enters them and broken further along.
#[test]
fn validation_covers_the_whole_lane_not_only_its_entry() {
    // Width 4 - s: negative from s = 4 to the end.
    let narrowing = OneRoad {
        lanes: &ONE_LANE.replace(r#"b="0""#, r#"b="-1""#),
        ..OneRoad::default()
    }
    .xml();
    // Positive at both ends, negative only around the middle.
    let pinched = OneRoad {
        lanes: &ONE_LANE.replace(r#"a="4" b="0" c="0""#, r#"a="4" b="-2" c="0.2""#),
        ..OneRoad::default()
    }
    .xml();
    // A left lane inside a curve whose radius shrinks below the lane offset.
    let folded = OneRoad {
        shape: r#"<spiral curvStart="0" curvEnd="1"/>"#,
        lanes: &ONE_LANE
            .replace("right>", "left>")
            .replace(r#"id="-1""#, r#"id="1""#),
        ..OneRoad::default()
    }
    .xml();
    // Narrow almost everywhere, with one wide bulge inside the curve.
    let bulge = OneRoad {
        shape: r#"<arc curvature="0.2"/>"#,
        lanes: &ONE_LANE
            .replace("right>", "left>")
            .replace(r#"id="-1""#, r#"id="1""#)
            .replace(r#"a="4" b="0" c="0""#, r#"a="4" b="4" c="-0.4""#),
        ..OneRoad::default()
    }
    .xml();
    for (name, xml) in [
        ("narrowing", narrowing),
        ("pinched", pinched),
        ("folded", folded),
        ("bulge", bulge),
    ] {
        let graph = load(&xml);
        let entry = graph.lanes().next().unwrap();
        let (id, s) = match entry.direction {
            sim_map::DrivingDirection::Forward => (entry.id.clone(), entry.s_start),
            sim_map::DrivingDirection::Backward => (entry.id.clone(), entry.s_end),
        };
        // The entry alone does not show the fault, except for lanes whose
        // entry is at the far end.
        if entry.direction == sim_map::DrivingDirection::Forward {
            graph.sample(&id, s).unwrap();
        }
        let found = graph.validate().unwrap_err();
        assert!(matches!(found, MapError::Invalid { .. }), "{name}: {found}");
    }
    for xml in [STRAIGHT, ARC, SPIRAL, LINK, JUNCTION] {
        load(xml).validate().unwrap();
    }
}

#[test]
fn the_work_of_validation_is_bounded() {
    let mut lanes = String::from(r#"<laneSection s="0"><right>"#);
    for id in 1..=128 {
        write!(lanes, r#"<lane id="-{id}" type="driving">"#).unwrap();
        for record in 0..200 {
            let offset = f64::from(record) * 0.04 + f64::from(id) * 0.0001;
            let offset = if record == 0 { 0.0 } else { offset };
            write!(
                lanes,
                r#"<width sOffset="{offset}" a="3" b="0" c="0" d="0"/>"#
            )
            .unwrap();
        }
        lanes.push_str("</lane>");
    }
    lanes.push_str("</right></laneSection>");
    let xml = OneRoad {
        lanes: &lanes,
        ..OneRoad::default()
    }
    .xml();
    let graph = load(&xml);
    let started = Instant::now();
    let found = graph.validate().unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(matches!(found, MapError::TooLarge { .. }), "{found}");
}

/// Thousands of lane sections on a road with thousands of reference line pieces:
/// each section only concerns the records inside it.
#[test]
fn many_sections_over_many_records_cost_no_more_than_their_sum() {
    const COUNT: u32 = 12_000;
    let step = 0.5;
    let mut xml = format!(
        r#"<OpenDRIVE><header revMajor="1" revMinor="6"/><road id="1" length="{}" junction="-1"><planView>"#,
        f64::from(COUNT) * step
    );
    for i in 0..COUNT {
        let s = f64::from(i) * step;
        write!(
            xml,
            r#"<geometry s="{s}" x="{s}" y="0" hdg="0" length="{step}"><line/></geometry>"#
        )
        .unwrap();
    }
    xml.push_str("</planView><lanes>");
    for i in 0..COUNT {
        let s = f64::from(i) * step;
        write!(
            xml,
            r#"<laneSection s="{s}"><right><lane id="-1" type="driving"><width sOffset="0" a="4" b="0" c="0" d="0"/></lane></right></laneSection>"#
        )
        .unwrap();
    }
    xml.push_str("</lanes></road></OpenDRIVE>");
    let graph = load(&xml);
    let started = Instant::now();
    graph.validate().unwrap();
    graph.surface(sim_map::SurfaceLimits::default()).unwrap();
    let taken = started.elapsed();
    assert!(taken < Duration::from_secs(2), "took {taken:?}");
}

#[test]
fn a_document_without_roads_is_not_a_usable_map() {
    let graph = load(&document(""));
    let found = graph.validate().unwrap_err();
    assert!(matches!(found, MapError::Invalid { .. }), "{found}");
}
