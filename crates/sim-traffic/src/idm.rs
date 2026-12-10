//! The Intelligent Driver Model (Treiber, Hennecke and Helbing, 2000).

use sim_core::SimRng;

use crate::TrafficError;

/// Hardest braking a vehicle may command, in m/s^2. The model asks for more
/// only when a vehicle is already too close to its leader.
pub const MAX_BRAKING: f64 = 9.0;

/// Smallest gap the model divides by, in metres.
const MIN_DIVISOR_GAP: f64 = 0.01;

/// Per-vehicle driver and body parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IdmParams {
    /// Speed on a free road, in m/s.
    pub desired_speed: f64,
    /// Time gap kept to the leader, in seconds.
    pub time_headway: f64,
    /// Bumper-to-bumper gap kept at a standstill, in metres.
    pub min_gap: f64,
    /// Maximum acceleration, in m/s^2.
    pub max_accel: f64,
    /// Comfortable deceleration, in m/s^2 (positive).
    pub comfortable_decel: f64,
    /// Body length and width, in metres.
    pub length: f64,
    pub width: f64,
}

impl Default for IdmParams {
    fn default() -> Self {
        Self {
            desired_speed: 13.0,
            time_headway: 1.5,
            min_gap: 2.0,
            max_accel: 1.5,
            comfortable_decel: 2.0,
            length: 4.5,
            width: 1.8,
        }
    }
}

impl IdmParams {
    /// Parameters drawn from urban ranges; consumes a fixed number of draws.
    pub fn sample(rng: &mut SimRng) -> Self {
        let mut between = |low: f64, high: f64| low + (high - low) * unit(rng);
        Self {
            desired_speed: between(9.0, 14.0),
            time_headway: between(1.0, 1.8),
            min_gap: between(1.5, 2.5),
            max_accel: between(1.0, 2.0),
            comfortable_decel: between(1.5, 2.5),
            length: between(3.8, 4.8),
            width: 1.8,
        }
    }

    pub fn validate(&self) -> Result<(), TrafficError> {
        let positive = [
            ("desired_speed", self.desired_speed),
            ("time_headway", self.time_headway),
            ("max_accel", self.max_accel),
            ("comfortable_decel", self.comfortable_decel),
            ("length", self.length),
            ("width", self.width),
        ];
        for (name, value) in positive {
            if !(value.is_finite() && value > 0.0 && value <= 1_000.0) {
                return Err(TrafficError::InvalidParameter(name));
            }
        }
        if !(self.min_gap.is_finite() && (0.0..=100.0).contains(&self.min_gap)) {
            return Err(TrafficError::InvalidParameter("min_gap"));
        }
        Ok(())
    }
}

/// A uniform draw from `[0, 1)`.
pub(crate) fn unit(rng: &mut SimRng) -> f64 {
    (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64
}

/// Acceleration in m/s^2. `leader` is `(bumper gap, leader speed)` if there is
/// something ahead.
pub fn acceleration(params: &IdmParams, speed: f64, leader: Option<(f64, f64)>) -> f64 {
    let free = 1.0 - (speed / params.desired_speed).powi(4);
    let interaction = leader.map_or(0.0, |(gap, leader_speed)| {
        let closing = speed - leader_speed;
        let wanted = params.min_gap
            + (speed * params.time_headway
                + speed * closing / (2.0 * (params.max_accel * params.comfortable_decel).sqrt()))
            .max(0.0);
        (wanted / gap.max(MIN_DIVISOR_GAP)).powi(2)
    });
    (params.max_accel * (free - interaction)).max(-MAX_BRAKING)
}
