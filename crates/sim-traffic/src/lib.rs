//! Deterministic, headless traffic on the lanes of an OpenDRIVE map.
//!
//! Traffic vehicles are kinematic agents on lane centrelines, not rigid bodies
//! (only those near a managed vehicle get a body, and only on request, see
//! [`LodConfig`]):
//! they know a lane and a distance along it, and publish a pose in the world
//! frame of `sim-core` (metres, Z up, yaw counter-clockwise from +X). They follow
//! each other with the Intelligent Driver Model, take turns through junctions
//! one connecting lane at a time, and treat other actors as leaders when those
//! are ahead and in line. Optional fixed-time signals (synthetic plans, from the
//! step count) stop them at the line on red. See `docs/TRAFFIC_MODEL.md` for the rules and limits.
//!
//! Nothing that shapes the state reads a clock (only `Traffic::step_timed`, a
//! measuring aid, does) or iterates a hash map, and all randomness comes
//! from [`sim_core::SimRng`]: the same map, seed, vehicle count and inputs give
//! the same state, bit for bit, on the same build and platform.

mod demand;
mod idm;
mod network;
mod signals;
mod traffic;

pub use demand::{
    DemandConfig, DemandProfile, DemandStatus, ESTIMATE_SOURCE, HOURS, MAX_LABEL,
    MAX_SEGMENT_WEIGHT, MAX_SEGMENT_WEIGHTS, MAX_TIME_SCALE,
};
pub use idm::{IdmParams, MAX_BRAKING, acceleration};
pub use signals::{
    ALL_RED_RANGE, AMBER_RANGE, GREEN_RANGE, MAX_SIGNAL_JUNCTIONS, PlanSource, SignalConfig,
    SignalHead, SignalSettings, SignalState,
};
pub use traffic::{
    BODY_HALF_HEIGHT, BODY_MASS_KG, BodyContact, BodyDrive, BodyState, ExternalActor, LodConfig,
    MANAGED_CLEAR, MAX_BODIES, MAX_COLLISION_HISTORY, MAX_VEHICLES, StepProfile, Traffic,
    TrafficBody, TrafficCollision, TrafficConfig, TrafficError, TrafficVehicle, VehicleStatus,
};
