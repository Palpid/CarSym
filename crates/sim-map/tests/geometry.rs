mod common;

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

use common::*;
use sim_map::{DrivingDirection, GeoOffset, MapError, TrafficRule};

#[test]
fn header_and_road_metadata_are_preserved() {
    let map = load(STRAIGHT);
    let header = map.header();
    assert_eq!((header.rev_major, header.rev_minor), (1, 6));
    assert_eq!(header.name, "straight");
    assert_eq!(
        header.geo_reference.as_deref(),
        Some("+proj=tmerc +lat_0=0 +lon_0=0")
    );
    assert_eq!(
        header.offset,
        Some(GeoOffset {
            x: 100.0,
            y: 200.0,
            z: 3.0,
            heading: 0.0
        })
    );
    let road = map.road("1").unwrap();
    assert_eq!(road.length, 100.0);
    assert_eq!(road.junction, None);
    assert_eq!(road.rule, TrafficRule::RightHand);
}

#[test]
fn only_driving_lanes_enter_the_graph_with_right_hand_directions() {
    let map = load(STRAIGHT);
    let lanes: Vec<_> = map
        .lanes()
        .map(|l| (l.id.clone(), l.direction, l.s_start, l.s_end))
        .collect();
    use DrivingDirection::{Backward, Forward};
    assert_eq!(
        lanes,
        [
            (lane("1", 0, -2), Forward, 0.0, 100.0),
            (lane("1", 0, -1), Forward, 0.0, 100.0),
            (lane("1", 0, 1), Backward, 0.0, 100.0),
        ]
    );
    assert!(map.lane(&lane("1", 0, -3)).is_none());
}

#[test]
fn straight_road_centerlines_follow_offset_widths_and_elevation() {
    let map = load(STRAIGHT);
    // Heading north from (10, 20): "left" is -X. Lane offset +0.5, z = 2 + 0.01 s.
    let at = |id| map.sample(&lane("1", 0, id), 50.0).unwrap();
    // t = 0.5 - 3.5 / 2
    assert_sample(at(-1), [11.25, 70.0, 2.5, FRAC_PI_2, 3.5]);
    // t = 0.5 + 3 / 2, driving south
    assert_sample(at(1), [8.0, 70.0, 2.5, -FRAC_PI_2, 3.0]);
    // width = 3 + 0.02 * 50 = 4, t = 0.5 - 3.5 - 2; dt/ds = -0.01
    assert_sample(at(-2), [15.0, 70.0, 2.5, FRAC_PI_2 - 0.01_f64.atan(), 4.0]);
}

#[test]
fn arc_centerlines_are_concentric_circles() {
    let map = load(ARC);
    let quarter = 50.0 * PI;
    let (right, left) = (lane("7", 0, -1), lane("7", 0, 1));
    assert_sample(
        map.sample(&right, quarter).unwrap(),
        [102.0, 100.0, 0.0, FRAC_PI_2, 4.0],
    );
    assert_sample(
        map.sample(&left, quarter).unwrap(),
        [98.0, 100.0, 0.0, -FRAC_PI_2, 4.0],
    );
    let r = 102.0 * FRAC_1_SQRT_2;
    assert_sample(
        map.sample(&right, quarter / 2.0).unwrap(),
        [r, 100.0 - r, 0.0, PI / 4.0, 4.0],
    );
}

#[test]
fn left_hand_traffic_reverses_lane_directions() {
    let xml = OneRoad {
        road_attributes: r#"rule="LHT""#,
        ..OneRoad::default()
    }
    .xml();
    let map = load(&xml);
    let id = lane("1", 0, -1);
    assert_eq!(map.road("1").unwrap().rule, TrafficRule::LeftHand);
    assert_eq!(map.lane(&id).unwrap().direction, DrivingDirection::Backward);
    assert_sample(map.sample(&id, 5.0).unwrap(), [5.0, -2.0, 0.0, PI, 4.0]);
}

/// Fresnel integrals C(1) and S(1), from their power series.
const C1: f64 = 0.779_893_400_376_822_9;
const S1: f64 = 0.438_259_147_390_354_7;

#[test]
fn spiral_matches_the_fresnel_integrals() {
    let map = load(SPIRAL);
    let sample = map.sample(&lane("3", 0, -1), 1.0).unwrap();
    // Reference end (C1, S1) with heading pi/2; the lane centre is 0.1 m to the right.
    close(sample.pose.x, C1 + 0.1, 1e-12);
    close(sample.pose.y, S1, 1e-12);
    close(sample.pose.yaw, FRAC_PI_2, 1e-12);
}

#[test]
fn tightly_wound_spiral_matches_a_fine_reference_integration() {
    // Curvature -1 to 2 over 40 m: 20 rad of net turn, several windings.
    let (k0, k1, length) = (-1.0_f64, 2.0_f64, 40.0_f64);
    let xml = OneRoad {
        shape: r#"<spiral curvStart="-1" curvEnd="2"/>"#,
        length,
        ..OneRoad::default()
    }
    .xml();
    let heading = |u: f64| k0 * u + 0.5 * (k1 - k0) / length * u * u;
    // Composite Simpson, independent of the importer's quadrature.
    let steps = 400_000;
    let h = length / f64::from(steps);
    let integral = |f: &dyn Fn(f64) -> f64| {
        let inner: f64 = (1..steps)
            .map(|i| f64::from(2 + 2 * (i % 2)) * f(f64::from(i) * h))
            .sum();
        (f(0.0) + inner + f(length)) * h / 3.0
    };
    let x = integral(&|u| heading(u).cos());
    let y = integral(&|u| heading(u).sin());
    let end = heading(length);
    let sample = load(&xml).sample(&lane("1", 0, -1), length);
    // At the end the curve turns left, so the right lane (t = -2) is outside it.
    let sample = sample.unwrap();
    close(sample.pose.x, x + 2.0 * end.sin(), 1e-9);
    close(sample.pose.y, y - 2.0 * end.cos(), 1e-9);
}

#[test]
fn geometry_pieces_and_records_are_selected_by_s() {
    // A line then an arc; elevation and lane offset change at s = 10.
    let xml = r#"<OpenDRIVE><header revMajor="1" revMinor="4"/>
<road id="1" length="20" junction="-1">
<planView>
 <geometry s="0" x="0" y="0" hdg="0" length="10"><line/></geometry>
 <geometry s="10" x="10" y="0" hdg="0" length="10"><arc curvature="0.1"/></geometry>
</planView>
<elevationProfile>
 <elevation s="0" a="0" b="0.1" c="0" d="0"/>
 <elevation s="10" a="1" b="0" c="0.01" d="0.001"/>
</elevationProfile>
<lanes>
 <laneOffset s="10" a="1" b="0" c="0" d="0"/>
 <laneSection s="0"><center><lane id="0" type="none"/></center>
  <right><lane id="-1" type="driving">
   <width sOffset="0" a="2" b="0" c="0" d="0"/>
   <width sOffset="5" a="2" b="0" c="0.04" d="0"/>
  </lane></right></laneSection>
 <laneSection s="10"><center><lane id="0" type="none"/></center>
  <right><lane id="-1" type="driving"><width sOffset="0" a="3" b="0" c="0" d="0"/></lane></right></laneSection>
</lanes></road></OpenDRIVE>"#;
    let map = load(xml);
    // Second width record: 2 + 0.04 * (7 - 5)^2; dt/ds = -0.5 * 0.08 * 2.
    let sample = map.sample(&lane("1", 0, -1), 7.0).unwrap();
    assert_sample(sample, [7.0, -1.08, 0.7, -0.08_f64.atan(), 2.16]);
    // The first section ends where the offset appears: it keeps the old offset.
    let end = map.sample(&lane("1", 0, -1), 10.0).unwrap();
    assert_sample(end, [10.0, -1.5, 1.0, -0.2_f64.atan(), 3.0]);
    // t = 1 - 1.5 = -0.5; z = 1 + 0.01 * 100 + 0.001 * 1000 at ds = 10.
    let sample = map.sample(&lane("1", 1, -1), 20.0).unwrap();
    let (sin, cos) = (1.0_f64.sin(), 1.0_f64.cos());
    assert_sample(
        sample,
        [
            10.0 + 10.0 * sin + 0.5 * sin,
            10.0 * (1.0 - cos) - 0.5 * cos,
            3.0,
            1.0,
            3.0,
        ],
    );
}

#[test]
fn centerline_is_ordered_in_driving_direction_and_includes_both_ends() {
    let map = load(STRAIGHT);
    let s = |id| {
        let samples = map.centerline(&lane("1", 0, id), 40.0).unwrap();
        samples.iter().map(|p| p.s).collect::<Vec<_>>()
    };
    assert_eq!(s(-1), [0.0, 40.0, 80.0, 100.0]);
    assert_eq!(s(1), [100.0, 80.0, 40.0, 0.0]);
    assert_eq!(map.centerline(&lane("1", 0, -1), 100.0).unwrap().len(), 2);
}

#[test]
fn bad_queries_are_typed_errors() {
    let map = load(STRAIGHT);
    let id = lane("1", 0, -1);
    let ghost = lane("1", 0, -9);
    assert_eq!(
        map.sample(&ghost, 0.0),
        Err(MapError::UnknownLane(ghost.clone()))
    );
    assert!(map.successors(&ghost).is_err());
    assert!(map.predecessors(&ghost).is_err());
    for s in [-1.0, 100.1, f64::NAN] {
        assert!(matches!(
            map.sample(&id, s),
            Err(MapError::OutOfRange { .. })
        ));
    }
    for spacing in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            map.centerline(&id, spacing),
            Err(MapError::InvalidSpacing(_))
        ));
    }
    assert!(matches!(
        map.centerline(&id, 1e-9),
        Err(MapError::TooLarge { .. })
    ));
}

#[test]
fn heading_of_a_widening_lane_on_a_curve_accounts_for_curvature() {
    let lanes = ONE_LANE.replace(r#"a="4" b="0""#, r#"a="2" b="0.2""#);
    let xml = OneRoad {
        shape: r#"<arc curvature="0.1"/>"#,
        lanes: &lanes,
        ..OneRoad::default()
    }
    .xml();
    // s = 5: width 3, t = -1.5, dt/ds = -0.1, and the lane advances
    // 1 - t * curvature = 1.15 m per metre of s. Reference heading 0.5 rad.
    let sample = load(&xml).sample(&lane("1", 0, -1), 5.0).unwrap();
    let (sin, cos) = 0.5_f64.sin_cos();
    let yaw = 0.5 + (-0.1_f64).atan2(1.15);
    assert_sample(
        sample,
        [
            10.0 * sin + 1.5 * sin,
            10.0 * (1.0 - cos) - 1.5 * cos,
            0.0,
            yaw,
            3.0,
        ],
    );
}
