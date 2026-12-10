//! Deterministic, headless traffic on the lanes of an OpenDRIVE map.
//!
//! Traffic vehicles are kinematic agents on lane centrelines, not rigid bodies:
//! they know a lane and a distance along it, and publish a pose in the world
//! frame of `sim-core` (metres, Z up, yaw counter-clockwise from +X). They follow
//! each other with the Intelligent Driver Model, take turns through junctions
//! one connecting lane at a time, and treat other actors as leaders when those
//! are ahead and in line. Optional fixed-time signals (synthetic plans, from the
//! step count) stop them at the line on red. See `docs/TRAFFIC_MODEL.md` for the rules and limits.
//!
//! Nothing here reads a clock or iterates a hash map, and all randomness comes
//! from [`sim_core::SimRng`]: the same map, seed, vehicle count and inputs give
//! the same state, bit for bit, on the same build and platform.

mod idm;
mod network;
mod signals;
mod traffic;

pub use idm::{IdmParams, MAX_BRAKING, acceleration};
pub use signals::{
    ALL_RED_RANGE, AMBER_RANGE, GREEN_RANGE, MAX_SIGNAL_JUNCTIONS, PlanSource, SignalConfig,
    SignalHead, SignalSettings, SignalState,
};
pub use traffic::{
    ExternalActor, MAX_VEHICLES, Traffic, TrafficConfig, TrafficError, TrafficVehicle,
};
