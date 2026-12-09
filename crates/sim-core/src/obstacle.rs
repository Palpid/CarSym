//! Static boxes: the geometry that vehicles can run into besides the road.

use serde::{Deserialize, Serialize};

use crate::Orientation;

/// A fixed box in the world.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxObstacle {
    /// Centre in the world frame, in metres.
    pub center: [f64; 3],
    pub half_extents: [f64; 3],
    /// Rotation about +Z in radians.
    #[serde(default)]
    pub yaw: f64,
    /// Climb of the box's own +X in radians, applied after `yaw`: positive
    /// raises that end. For barriers along a slope.
    #[serde(default)]
    pub pitch: f64,
    /// Whether this box continues the previous one as a single surface, as the
    /// pieces of a barrier do. The two end faces they share are not solid, so a
    /// car sliding along the chain is not caught on the seam.
    #[serde(default, skip_serializing_if = "is_false")]
    pub joined: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

impl BoxObstacle {
    /// The rotation of `yaw` followed by `pitch`.
    pub fn orientation(&self) -> Orientation {
        let (yaw_sin, yaw_cos) = (self.yaw * 0.5).sin_cos();
        // A positive climb turns about -Y.
        let (sin, cos) = (-self.pitch * 0.5).sin_cos();
        Orientation {
            x: -yaw_sin * sin,
            y: yaw_cos * sin,
            z: yaw_sin * cos,
            w: yaw_cos * cos,
        }
    }
}
