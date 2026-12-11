use serde::{Deserialize, Serialize};
use sim_core::VehicleClass;

use crate::PhysicsError;

/// Gravitational acceleration along -Z, in m/s².
pub const GRAVITY: f64 = 9.81;

/// Which axle the engine drives.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriveLayout {
    Front,
    Rear,
    All,
}

/// Share of the static pitch limit that a force along the car may use: at the
/// limit itself, short cars pitch by more than 50 degrees.
const PITCH_MARGIN: f64 = 0.8;
/// Largest ratio of tyre friction times centre height to half the track: swerves
/// at speed already roll the car at 6, so 3 is the most accepted.
const MAX_SIDE_FACTOR: f64 = 3.0;

/// The measured body of a four-wheeled vehicle: what a catalogue says about it.
///
/// Lengths are in metres. The box is the bounding box of the whole body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyShape {
    pub class: VehicleClass,
    pub length: f64,
    pub width: f64,
    pub height: f64,
    pub wheelbase: f64,
    pub mass_kg: f64,
}

/// Parameters of a four-wheeled vehicle.
///
/// The [`Default`] values are hand-picked placeholders for a mid-size car. They
/// are not measured from any real vehicle and are not claimed to match CARLA.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VehicleSpec {
    pub mass_kg: f64,
    /// Half length (X), half width (Y) and half height (Z) of the chassis box.
    pub chassis_half_extents: [f64; 3],
    /// Distance between the front and rear axles, centred on the chassis.
    pub wheelbase: f64,
    /// Distance between the left and right wheels.
    pub track: f64,
    pub wheel_radius: f64,
    /// Height of the suspension mounts relative to the chassis centre.
    pub mount_height: f64,
    pub suspension_rest_length: f64,
    /// Largest compression from the rest length, in metres.
    pub max_suspension_travel: f64,
    /// Spring rate of one wheel per kilogram of chassis, in 1/s².
    pub suspension_stiffness: f64,
    /// Damping of one wheel per kilogram of chassis while compressing, in 1/s.
    pub damping_compression: f64,
    /// Same while extending.
    pub damping_relaxation: f64,
    /// Cap on the force of one wheel's suspension, in newtons.
    pub max_suspension_force: f64,
    /// Friction coefficient limiting tyre impulses.
    pub tyre_friction: f64,
    /// Fraction in `(0, 1]` of the lateral correction the tyres apply.
    pub side_friction_stiffness: f64,
    /// Total forward force at full throttle and standstill, in newtons.
    pub max_engine_force: f64,
    /// Total reverse force at full throttle and standstill, in newtons.
    pub max_reverse_force: f64,
    /// Speed at which the forward force has faded linearly to zero, in m/s.
    pub max_speed: f64,
    /// Same in reverse.
    pub max_reverse_speed: f64,
    /// Total braking force of the four wheels at full brake, in newtons.
    pub max_brake_force: f64,
    /// Front wheel angle at full steer, in radians.
    pub max_steer_angle: f64,
    pub drive: DriveLayout,
}

impl Default for VehicleSpec {
    fn default() -> Self {
        Self {
            mass_kg: 1500.0,
            chassis_half_extents: [2.2, 0.9, 0.4],
            wheelbase: 2.7,
            track: 1.6,
            wheel_radius: 0.35,
            mount_height: -0.2,
            suspension_rest_length: 0.35,
            max_suspension_travel: 0.2,
            suspension_stiffness: 30.0,
            damping_compression: 3.0,
            damping_relaxation: 4.0,
            max_suspension_force: 20_000.0,
            tyre_friction: 1.5,
            side_friction_stiffness: 1.0,
            max_engine_force: 6_000.0,
            max_reverse_force: 3_000.0,
            max_speed: 50.0,
            max_reverse_speed: 8.0,
            max_brake_force: 12_000.0,
            max_steer_angle: 0.6,
            drive: DriveLayout::Rear,
        }
    }
}

impl VehicleSpec {
    /// The vehicles that can be chosen, by id; the first is the default.
    ///
    /// All values are placeholders, picked by hand so that the three differ in
    /// size and weight. None is measured from a real vehicle.
    pub fn catalog() -> [(&'static str, Self); 3] {
        let sedan = Self::default();
        let compact = Self {
            mass_kg: 1100.0,
            chassis_half_extents: [1.9, 0.85, 0.4],
            wheelbase: 2.45,
            track: 1.5,
            wheel_radius: 0.31,
            max_engine_force: 4_500.0,
            max_reverse_force: 2_200.0,
            max_brake_force: 9_000.0,
            ..sedan
        };
        let van = Self {
            mass_kg: 2200.0,
            chassis_half_extents: [2.4, 1.0, 0.6],
            wheelbase: 3.1,
            track: 1.7,
            wheel_radius: 0.36,
            mount_height: -0.4,
            suspension_stiffness: 35.0,
            damping_compression: 3.5,
            damping_relaxation: 4.5,
            max_suspension_force: 30_000.0,
            max_engine_force: 7_000.0,
            max_reverse_force: 3_500.0,
            max_brake_force: 15_000.0,
            max_speed: 40.0,
            ..sedan
        };
        [("sedan", sedan), ("compact", compact), ("van", van)]
    }

    /// The vehicle with the body of `body`, whose size, wheelbase and mass are
    /// kept exactly. Everything else is derived from the class and the body, and
    /// is as much a placeholder as the other vehicles: the tracks are 0.8 of the
    /// width (the box includes the mirrors), the wheels, springs and engine come
    /// from a table per class, the tyre grip and the forces are lowered where
    /// the body is so tall or short that the full values would roll or pitch it.
    ///
    /// Refuses a body with two wheels, or numbers that no road vehicle has.
    pub fn from_body(body: &BodyShape) -> Result<Self, PhysicsError> {
        if body.class.wheels() != 4 {
            return Err(invalid("class", "needs four wheels"));
        }
        let ranges = [
            ("length", body.length, 0.5, 30.0),
            ("width", body.width, 0.3, 5.0),
            ("height", body.height, 0.4, 8.0),
            ("wheelbase", body.wheelbase, 0.2, 30.0),
            ("mass_kg", body.mass_kg, 1.0, 1.0e5),
        ];
        if let Some(&(field, ..)) = ranges
            .iter()
            .find(|&&(_, value, min, max)| !(min..=max).contains(&value))
        {
            return Err(invalid(field, "is out of range"));
        }
        if body.wheelbase >= body.length {
            return Err(invalid("wheelbase", "must be shorter than the length"));
        }
        // (wheel radius, engine N/kg, brake N/kg, top speed, stiffer springs)
        let (wheel_radius, engine, brake, max_speed, heavy): (f64, f64, f64, f64, bool) =
            match body.class {
                VehicleClass::Van => (0.36, 3.2, 6.8, 40.0, true),
                VehicleClass::Truck => (0.5, 2.5, 6.0, 30.0, true),
                VehicleClass::Suv | VehicleClass::Pickup => (0.38, 3.6, 7.5, 45.0, false),
                _ => (0.33, 4.0, 8.0, 50.0, false),
            };
        let half_z = body.height / 2.0;
        let mut spec = Self {
            mass_kg: body.mass_kg,
            chassis_half_extents: [body.length / 2.0, body.width / 2.0, half_z],
            wheelbase: body.wheelbase,
            track: 0.8 * body.width,
            wheel_radius,
            mount_height: -(half_z - 0.2).max(0.0),
            suspension_stiffness: if heavy { 35.0 } else { 30.0 },
            damping_compression: if heavy { 3.5 } else { 3.0 },
            damping_relaxation: if heavy { 4.5 } else { 4.0 },
            max_suspension_force: 13.6 * body.mass_kg,
            max_speed,
            ..Self::default()
        };
        let height = spec.rest_height();
        spec.tyre_friction = spec
            .tyre_friction
            .min(0.95 * MAX_SIDE_FACTOR * spec.track / 2.0 / height);
        let lifting = 0.95 * spec.lifting_acceleration();
        spec.max_engine_force = engine.min(lifting) * body.mass_kg;
        spec.max_reverse_force = spec.max_engine_force / 2.0;
        spec.max_brake_force = brake.min(lifting) * body.mass_kg;
        spec.validate()?;
        Ok(spec)
    }

    /// Acceleration along the car, in m/s², above which a force at the ground
    /// lifts an axle: the controller keeps forces below this.
    fn lifting_acceleration(&self) -> f64 {
        PITCH_MARGIN * GRAVITY * self.wheelbase / 2.0 / self.rest_height()
    }

    /// Height of the chassis centre above flat ground when settled, which is the
    /// natural `z` to spawn at.
    pub fn rest_height(&self) -> f64 {
        self.suspension_rest_length - self.static_compression() + self.wheel_radius
            - self.mount_height
    }

    /// How far the weight of the car compresses each of the four springs.
    fn static_compression(&self) -> f64 {
        GRAVITY / (4.0 * self.suspension_stiffness)
    }

    /// Rejects values that are out of range or describe a car that cannot stand.
    pub fn validate(&self) -> Result<(), PhysicsError> {
        let [half_x, half_y, half_z] = self.chassis_half_extents;
        // (field, value, inclusive range). A NaN is outside every range.
        let ranges = [
            ("mass_kg", self.mass_kg, 1.0, 1.0e5),
            ("chassis_half_extents", half_x, 0.05, 20.0),
            ("chassis_half_extents", half_y, 0.05, 20.0),
            ("chassis_half_extents", half_z, 0.05, 20.0),
            ("wheelbase", self.wheelbase, 0.1, 20.0),
            ("track", self.track, 0.1, 10.0),
            ("wheel_radius", self.wheel_radius, 0.05, 3.0),
            ("mount_height", self.mount_height, -10.0, 10.0),
            (
                "suspension_rest_length",
                self.suspension_rest_length,
                0.01,
                3.0,
            ),
            (
                "max_suspension_travel",
                self.max_suspension_travel,
                0.001,
                3.0,
            ),
            (
                "suspension_stiffness",
                self.suspension_stiffness,
                1.0,
                1000.0,
            ),
            ("damping_compression", self.damping_compression, 0.0, 100.0),
            ("damping_relaxation", self.damping_relaxation, 0.0, 100.0),
            (
                "max_suspension_force",
                self.max_suspension_force,
                1.0,
                1.0e7,
            ),
            ("tyre_friction", self.tyre_friction, 0.01, 10.0),
            (
                "side_friction_stiffness",
                self.side_friction_stiffness,
                0.01,
                1.0,
            ),
            ("max_engine_force", self.max_engine_force, 0.0, 1.0e6),
            ("max_reverse_force", self.max_reverse_force, 0.0, 1.0e6),
            ("max_speed", self.max_speed, 0.1, 150.0),
            ("max_reverse_speed", self.max_reverse_speed, 0.1, 150.0),
            ("max_brake_force", self.max_brake_force, 0.0, 1.0e6),
            ("max_steer_angle", self.max_steer_angle, 0.0, 1.4),
        ];
        if let Some(&(field, ..)) = ranges
            .iter()
            .find(|&&(_, value, min, max)| !(min..=max).contains(&value))
        {
            return Err(invalid(field, "is out of range"));
        }
        if self.max_suspension_travel > self.suspension_rest_length {
            return Err(invalid(
                "max_suspension_travel",
                "must not exceed the rest length",
            ));
        }
        if self.static_compression() >= self.max_suspension_travel {
            return Err(invalid(
                "suspension_stiffness",
                "is too soft to hold the car within the suspension travel",
            ));
        }
        if 4.0 * self.max_suspension_force <= self.mass_kg * GRAVITY {
            return Err(invalid(
                "max_suspension_force",
                "cannot carry the weight of the car",
            ));
        }
        if self.rest_height() <= half_z {
            return Err(invalid(
                "mount_height",
                "leaves the chassis touching the ground at rest",
            ));
        }
        self.validate_rollover()?;
        self.validate_tyre_stability()
    }

    /// Keeps the driver from turning the car over on flat ground, from the
    /// height `h` of the centre of mass.
    ///
    /// Along the car the tyre forces act at ground level, so accelerating or
    /// braking at `a` lifts an axle once `a * h > g * wheelbase / 2`; the
    /// controller lets a tyre push forwards with up to `2 * friction` times its
    /// load. Across the car Rapier applies the force at a tenth of `h`, which
    /// would put the static limit at `friction * h = 10 * track / 2`; swerves at
    /// speed already roll the car at 6, so 3 is the most accepted.
    fn validate_rollover(&self) -> Result<(), PhysicsError> {
        let height = self.rest_height();
        if self.tyre_friction * height > MAX_SIDE_FACTOR * self.track / 2.0 {
            return Err(invalid(
                "tyre_friction",
                "grips too hard for the height and track, a swerve would roll the car",
            ));
        }
        let grip = 2.0 * self.tyre_friction * GRAVITY;
        let lifting = self.lifting_acceleration();
        for (field, force) in [
            ("max_engine_force", self.max_engine_force),
            ("max_reverse_force", self.max_reverse_force),
            ("max_brake_force", self.max_brake_force),
        ] {
            if (force / self.mass_kg).min(grip) > lifting {
                return Err(invalid(
                    field,
                    "can lift an axle off the ground for this mass and geometry",
                ));
            }
        }
        Ok(())
    }

    /// Rapier 0.36.1 sizes each wheel's sideways impulse from the chassis mass
    /// almost alone (its rotational term uses `|I^-1 a|^2`), so every step the
    /// four wheels together remove `0.8 * side_friction_stiffness * factor` of a
    /// yaw or lateral velocity. Above 2 that overshoots and chatters, whatever
    /// the timestep; 1.8 is used for margin, hence a factor of at most 2.25.
    fn validate_tyre_stability(&self) -> Result<(), PhysicsError> {
        /// Share of the roll arm at which Rapier applies the sideways impulse.
        const ROLL_INFLUENCE: f64 = 0.1;
        const MAX_FACTOR: f64 = 2.25;

        let [half_x, half_y, half_z] = self.chassis_half_extents;
        let stiffness = self.side_friction_stiffness;
        let gyration_squared = |a: f64, b: f64| (a * a + b * b) / 3.0;

        let arm = self.wheelbase / 2.0;
        let yaw = arm * arm / gyration_squared(half_x, half_y);
        if stiffness * yaw > MAX_FACTOR {
            return Err(invalid(
                "wheelbase",
                "is too long for the yaw inertia of the chassis, the tyres would chatter",
            ));
        }
        let depth = self.rest_height();
        let roll = 1.0 + ROLL_INFLUENCE * depth * depth / gyration_squared(half_y, half_z);
        if stiffness * roll > MAX_FACTOR {
            return Err(invalid(
                "chassis_half_extents",
                "are too small across for the ride height, the tyres would chatter",
            ));
        }
        Ok(())
    }

    /// The controller applies suspension impulses explicitly, once per step, so
    /// long steps make the spring or the damper overshoot and diverge.
    ///
    /// For a mode with natural frequency `w` and damping rate `c`, that explicit
    /// scheme is stable while `(w*dt)^2 + 2*c*dt < 4`; 3 is used for margin.
    pub(crate) fn max_timestep(&self) -> f64 {
        let ratio = self.fastest_mode_ratio();
        let damping = self.damping_compression.max(self.damping_relaxation);
        let rate = 4.0 * damping * ratio;
        let frequency_squared = 4.0 * self.suspension_stiffness * ratio;
        // The positive root of `w^2 dt^2 + 2 c dt - 3 = 0`.
        let root = (rate * rate + 3.0 * frequency_squared).sqrt();
        ((root - rate) / frequency_squared).min(0.05)
    }

    /// How much stiffer and more damped the fastest of heave, roll and pitch is
    /// than heave. For roll and pitch that is the square of the wheels' lever arm
    /// over the squared radius of gyration of the chassis box.
    fn fastest_mode_ratio(&self) -> f64 {
        let [half_x, half_y, half_z] = self.chassis_half_extents;
        let mode =
            |arm: f64, half_side: f64| 3.0 * arm * arm / (half_side * half_side + half_z * half_z);
        let roll = mode(self.track / 2.0, half_y);
        let pitch = mode(self.wheelbase / 2.0, half_x);
        roll.max(pitch).max(1.0)
    }
}

fn invalid(field: &'static str, requirement: &'static str) -> PhysicsError {
    PhysicsError::InvalidSpec { field, requirement }
}
