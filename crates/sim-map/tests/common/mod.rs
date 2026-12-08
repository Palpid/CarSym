#![allow(dead_code)] // each test binary uses its own subset

use std::f64::consts::PI;

use sim_map::{LaneGraph, LaneId, LaneSample, MapError};

pub const STRAIGHT: &str = include_str!("../../../../tests/fixtures/opendrive/straight.xodr");
pub const ARC: &str = include_str!("../../../../tests/fixtures/opendrive/arc.xodr");
pub const SPIRAL: &str = include_str!("../../../../tests/fixtures/opendrive/spiral.xodr");
pub const LINK: &str = include_str!("../../../../tests/fixtures/opendrive/link.xodr");
pub const JUNCTION: &str = include_str!("../../../../tests/fixtures/opendrive/junction.xodr");
pub const MALFORMED: &str = include_str!("../../../../tests/fixtures/opendrive/malformed.xodr");

pub fn load(xml: &str) -> LaneGraph {
    LaneGraph::from_xodr(xml).unwrap_or_else(|e| panic!("import failed: {e}"))
}

pub fn error(xml: &str) -> MapError {
    match LaneGraph::from_xodr(xml) {
        Err(error) => error,
        Ok(_) => panic!("import unexpectedly succeeded"),
    }
}

pub fn lane(road: &str, section: u32, lane: i32) -> LaneId {
    LaneId::new(road, section, lane)
}

pub fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "expected {expected}, got {actual}"
    );
}

/// Checks a sample against `(x, y, z, yaw, width)`; yaw compares as an angle.
pub fn assert_sample(sample: LaneSample, [x, y, z, yaw, width]: [f64; 5]) {
    close(sample.pose.x, x, 1e-9);
    close(sample.pose.y, y, 1e-9);
    close(sample.pose.z, z, 1e-9);
    let turn = (sample.pose.yaw - yaw + PI).rem_euclid(2.0 * PI) - PI;
    close(turn, 0.0, 1e-9);
    assert!(
        sample.pose.yaw > -PI && sample.pose.yaw <= PI,
        "yaw not normalized: {}",
        sample.pose.yaw
    );
    close(sample.width, width, 1e-9);
}

/// A one-road document built around the given fragments.
pub struct OneRoad<'a> {
    pub road_attributes: &'a str,
    pub shape: &'a str,
    pub length: f64,
    pub profiles: &'a str,
    pub lanes: &'a str,
}

pub const ONE_LANE: &str = r#"<laneSection s="0">
  <center><lane id="0" type="none"/></center>
  <right><lane id="-1" type="driving"><width sOffset="0" a="4" b="0" c="0" d="0"/></lane></right>
</laneSection>"#;

impl Default for OneRoad<'_> {
    fn default() -> Self {
        Self {
            road_attributes: "",
            shape: "<line/>",
            length: 10.0,
            profiles: "",
            lanes: ONE_LANE,
        }
    }
}

impl OneRoad<'_> {
    pub fn xml(&self) -> String {
        let Self {
            road_attributes,
            shape,
            length,
            profiles,
            lanes,
        } = self;
        format!(
            r#"<OpenDRIVE><header revMajor="1" revMinor="6"/>
<road id="1" length="{length}" junction="-1" {road_attributes}>
<planView><geometry s="0" x="0" y="0" hdg="0" length="{length}">{shape}</geometry></planView>
{profiles}<lanes>{lanes}</lanes></road></OpenDRIVE>"#
        )
    }
}
