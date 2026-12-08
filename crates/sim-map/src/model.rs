use std::fmt;

use serde::{Deserialize, Serialize};
use sim_core::Pose;

/// A drivable lane, named by its OpenDRIVE ids.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LaneId {
    /// `road@id`.
    pub road: String,
    /// Zero-based position of the lane section along the road; OpenDRIVE gives
    /// sections no id of their own.
    pub section: u32,
    /// `lane@id`: positive left of the reference line, negative right of it.
    pub lane: i32,
}

impl LaneId {
    pub fn new(road: impl Into<String>, section: u32, lane: i32) -> Self {
        Self {
            road: road.into(),
            section,
            lane,
        }
    }
}

impl fmt::Display for LaneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}/{}", self.road, self.section, self.lane)
    }
}

/// The OpenDRIVE lane types that vehicles drive on, with their names in the file.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaneType {
    Driving,
    Entry,
    Exit,
    OnRamp,
    OffRamp,
    ConnectingRamp,
    /// Open to traffic in both directions; [`Lane::direction`] is then only the
    /// direction its side of the road suggests.
    Bidirectional,
}

impl LaneType {
    pub(crate) fn from_attribute(name: &str) -> Option<Self> {
        Some(match name {
            "driving" => Self::Driving,
            "entry" => Self::Entry,
            "exit" => Self::Exit,
            "onRamp" => Self::OnRamp,
            "offRamp" => Self::OffRamp,
            "connectingRamp" => Self::ConnectingRamp,
            "bidirectional" => Self::Bidirectional,
            _ => return None,
        })
    }
}

/// Which way traffic runs relative to the road's `s` coordinate.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrivingDirection {
    /// Towards increasing `s`.
    Forward,
    /// Towards decreasing `s`.
    Backward,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrafficRule {
    #[default]
    #[serde(rename = "RHT")]
    RightHand,
    #[serde(rename = "LHT")]
    LeftHand,
}

/// The end of a road, in terms of `s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactPoint {
    Start,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub id: LaneId,
    pub lane_type: LaneType,
    pub direction: DrivingDirection,
    /// Start of the lane section along the road, in metres.
    pub s_start: f64,
    /// End of the lane section along the road, in metres.
    pub s_end: f64,
}

/// A point on a lane centerline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LaneSample {
    /// Road reference line coordinate, in metres.
    pub s: f64,
    /// World frame of `sim-core`; yaw points the way traffic drives.
    pub pose: Pose,
    pub width: f64,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Road {
    pub id: String,
    pub name: String,
    pub length: f64,
    /// Junction this road connects through, if it is a connecting road.
    pub junction: Option<String>,
    pub rule: TrafficRule,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Junction {
    pub id: String,
    pub name: String,
    pub connections: Vec<Connection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    pub incoming_road: String,
    pub connecting_road: String,
    /// End of the connecting road that touches the incoming road.
    pub contact_point: ContactPoint,
    /// `(incoming lane id, connecting lane id)`.
    pub lane_links: Vec<(i32, i32)>,
}

/// Shift between the file's coordinates and its georeference. It is reported,
/// not applied: positions stay in the file's local frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoOffset {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub heading: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub rev_major: u32,
    pub rev_minor: u32,
    pub name: String,
    pub geo_reference: Option<String>,
    pub offset: Option<GeoOffset>,
}
