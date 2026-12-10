//! One car on Rapier's raycast vehicle controller.
//!
//! Limits of that controller (`rapier3d` 0.36.1) that shape this code:
//!
//! - Its axes default to Y up, so they are set explicitly for this Z-up frame.
//! - A wheel with any engine force ignores its brake, so braking zeroes the engine.
//! - It wakes a sleeping chassis only for a positive engine force, never for
//!   reverse, so chassis are not allowed to sleep.
//! - `brake` is an impulse per step, whereas `engine_force` is a force.

use rapier3d_f64::control::{DynamicRayCastVehicleController, WheelTuning};
use rapier3d_f64::prelude::*;
use sim_core::{Control, Orientation, Velocity};

use crate::{DriveLayout, VehicleSpec};

/// Front left, front right, rear left, rear right.
const FRONT_WHEELS: usize = 2;
const WHEELS: usize = 4;

pub(crate) fn new_controller(
    chassis: RigidBodyHandle,
    spec: &VehicleSpec,
) -> DynamicRayCastVehicleController {
    let mut controller = DynamicRayCastVehicleController::new(chassis);
    controller.index_forward_axis = 0;
    controller.index_up_axis = 2;
    let tuning = WheelTuning {
        suspension_stiffness: spec.suspension_stiffness,
        suspension_compression: spec.damping_compression,
        suspension_damping: spec.damping_relaxation,
        max_suspension_travel: spec.max_suspension_travel,
        side_friction_stiffness: spec.side_friction_stiffness,
        friction_slip: spec.tyre_friction,
        max_suspension_force: spec.max_suspension_force,
    };
    for mount in mounts(spec) {
        controller.add_wheel(
            mount,
            -Vector::Z,
            // The controller rolls along `ground normal x axle`: -Y gives +X.
            -Vector::Y,
            spec.suspension_rest_length,
            spec.wheel_radius,
            &tuning,
        );
    }
    controller
}

/// Where the suspensions are mounted, in the body frame.
pub(crate) fn mounts(spec: &VehicleSpec) -> [Vector; WHEELS] {
    let (front, left) = (spec.wheelbase / 2.0, spec.track / 2.0);
    [
        (front, left),
        (front, -left),
        (-front, left),
        (-front, -left),
    ]
    .map(|(x, y)| Vector::new(x, y, spec.mount_height))
}

/// Turns pedals, wheel and gear into per-wheel commands. Every positive gear is
/// the single forward ratio; braking overrides the throttle.
pub(crate) fn apply_control(
    controller: &mut DynamicRayCastVehicleController,
    spec: &VehicleSpec,
    control: Control,
    forward_speed: f64,
    dt: f64,
) {
    let (max_force, max_speed, direction) = match control.gear {
        ..0 => (spec.max_reverse_force, spec.max_reverse_speed, -1.0),
        0 => (0.0, spec.max_speed, 0.0),
        _ => (spec.max_engine_force, spec.max_speed, 1.0),
    };
    let fade = (1.0 - forward_speed * direction / max_speed).clamp(0.0, 1.0);
    let engine = if control.brake > 0.0 {
        0.0
    } else {
        direction * control.throttle * max_force * fade
    };
    let driven = match spec.drive {
        DriveLayout::Front => 0..FRONT_WHEELS,
        DriveLayout::Rear => FRONT_WHEELS..WHEELS,
        DriveLayout::All => 0..WHEELS,
    };
    let per_driven_wheel = engine / driven.len() as f64;
    let brake_impulse = control.brake * spec.max_brake_force * dt / WHEELS as f64;
    let steering = control.steer * spec.max_steer_angle;

    for (index, wheel) in controller.wheels_mut().iter_mut().enumerate() {
        wheel.engine_force = if driven.contains(&index) {
            per_driven_wheel
        } else {
            0.0
        };
        wheel.brake = brake_impulse;
        wheel.steering = if index < FRONT_WHEELS { steering } else { 0.0 };
    }
}

pub(crate) fn pose(position: [f64; 3], orientation: Orientation) -> Pose {
    let Orientation { x, y, z, w } = orientation;
    Pose::from_parts(
        Vector::from_array(position),
        Rotation::from_xyzw(x, y, z, w),
    )
}

/// Position, orientation and velocities of a body, in `sim-core` terms.
pub(crate) fn state(body: &RigidBody) -> ([f64; 3], Orientation, Velocity) {
    let rotation = body.rotation();
    (
        body.translation().to_array(),
        Orientation {
            x: rotation.x,
            y: rotation.y,
            z: rotation.z,
            w: rotation.w,
        },
        Velocity {
            linear: body.linvel().to_array(),
            angular: body.angvel().to_array(),
        },
    )
}
