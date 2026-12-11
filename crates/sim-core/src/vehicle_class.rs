//! The kinds of road vehicle that the data of a catalogue distinguishes.

use serde::{Deserialize, Serialize};

/// Body type of a road vehicle. It decides how many wheels it has and, for the
/// four-wheeled ones, which defaults a physical model starts from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleClass {
    Bicycle,
    Motorbike,
    Car,
    Suv,
    Pickup,
    Van,
    Truck,
}

impl VehicleClass {
    /// Wheels on the ground: 2 for bicycles and motorbikes, 4 for the rest.
    pub const fn wheels(self) -> u8 {
        match self {
            Self::Bicycle | Self::Motorbike => 2,
            Self::Car | Self::Suv | Self::Pickup | Self::Van | Self::Truck => 4,
        }
    }
}
