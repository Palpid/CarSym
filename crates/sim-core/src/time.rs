use serde::{Deserialize, Serialize};

use crate::SimError;

/// Shortest step accepted, in seconds (10 kHz). Far shorter ones lose the motion
/// of a body to rounding and make rates such as `impulse / dt` meaningless.
pub const MIN_TIMESTEP: f64 = 1.0e-4;

/// Duration of one simulation step; always finite and at least [`MIN_TIMESTEP`].
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct Timestep(f64);

impl Timestep {
    pub fn from_seconds(seconds: f64) -> Result<Self, SimError> {
        if seconds.is_finite() && seconds >= MIN_TIMESTEP {
            Ok(Self(seconds))
        } else {
            Err(SimError::InvalidTimestep(seconds))
        }
    }

    pub fn seconds(self) -> f64 {
        self.0
    }
}

impl Default for Timestep {
    /// 60 Hz.
    fn default() -> Self {
        Self(1.0 / 60.0)
    }
}

impl TryFrom<f64> for Timestep {
    type Error = SimError;

    fn try_from(seconds: f64) -> Result<Self, Self::Error> {
        Self::from_seconds(seconds)
    }
}

impl From<Timestep> for f64 {
    fn from(timestep: Timestep) -> Self {
        timestep.0
    }
}
