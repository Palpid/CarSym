//! Demand by time of day: how many traffic vehicles are on the road at an hour.
//!
//! A [`DemandProfile`] is a curve of 24 hourly factors in `[0, 1]`, linearly
//! interpolated and wrapping at midnight. The number of active vehicles is
//! `round(cap * factor(hour))`. Every profile says where it comes from
//! (`source`) and, unless it is the built-in estimate, who it is attributed to.
//!
//! **No hourly counts exist for the Eixample in open data** (see
//! `docs/DATA_LICENSES.md`), so [`DemandProfile::estimate`] is a generic urban
//! shape that was made up for this simulator: it is labelled `"estimate"` and
//! is not a measurement. A caller with real data supplies its own profile.

use std::collections::BTreeMap;

use crate::TrafficError;

/// Hours in the curve.
pub const HOURS: usize = 24;
/// The `source` of the built-in profile.
pub const ESTIMATE_SOURCE: &str = "estimate";
/// Longest `source` or `attribution`, in bytes.
pub const MAX_LABEL: usize = 256;
/// Most per-road weights in one profile.
pub const MAX_SEGMENT_WEIGHTS: usize = 4_096;
/// Highest per-road weight.
pub const MAX_SEGMENT_WEIGHT: f64 = 100.0;
/// Highest `time_scale`: one simulated hour per simulated second.
pub const MAX_TIME_SCALE: f64 = 3_600.0;

/// Generic urban demand at the start of each hour, as a fraction of the peak.
/// An assumption, not data: night valley, peaks near 8 h and 18 h, a midday
/// plateau, and a late-evening decline.
const ESTIMATE_HOURLY: [f64; HOURS] = [
    0.20, 0.14, 0.10, 0.09, 0.12, 0.25, // 0..5
    0.50, 0.85, 1.00, 0.82, 0.72, 0.70, // 6..11
    0.72, 0.74, 0.72, 0.74, 0.86, 0.97, // 12..17
    1.00, 0.90, 0.70, 0.52, 0.38, 0.27, // 18..23
];

/// A 24-hour curve of relative demand, with where it comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct DemandProfile {
    source: String,
    attribution: Option<String>,
    hourly: [f64; HOURS],
    /// Per-road multipliers of how likely a road is to receive a new vehicle,
    /// relative to its number of lanes. Absent roads count as 1.
    segment_weights: BTreeMap<String, f64>,
}

impl DemandProfile {
    /// The built-in generic urban curve, `source` `"estimate"`.
    pub fn estimate() -> Self {
        Self {
            source: ESTIMATE_SOURCE.to_owned(),
            attribution: None,
            hourly: ESTIMATE_HOURLY,
            segment_weights: BTreeMap::new(),
        }
    }

    /// A profile from outside, such as one made from real counts. `source`
    /// says what kind of data it is; any `source` other than `"estimate"` also
    /// needs an `attribution` (who made it, which dataset and licence), so a
    /// number cannot be passed off as measured without a name behind it.
    pub fn new(
        source: &str,
        attribution: Option<&str>,
        hourly: &[f64],
        segment_weights: BTreeMap<String, f64>,
    ) -> Result<Self, TrafficError> {
        let source = source.trim();
        if source.is_empty() || source.len() > MAX_LABEL {
            return Err(TrafficError::InvalidDemand(format!(
                "the source must be 1 to {MAX_LABEL} bytes of text"
            )));
        }
        let attribution = attribution.map(str::trim).filter(|a| !a.is_empty());
        if attribution.is_some_and(|a| a.len() > MAX_LABEL) {
            return Err(TrafficError::InvalidDemand(format!(
                "the attribution must be at most {MAX_LABEL} bytes of text"
            )));
        }
        if source != ESTIMATE_SOURCE && attribution.is_none() {
            return Err(TrafficError::InvalidDemand(format!(
                "a profile whose source is not `{ESTIMATE_SOURCE}` needs an attribution"
            )));
        }
        let hourly: [f64; HOURS] = hourly.try_into().map_err(|_| {
            TrafficError::InvalidDemand(format!(
                "the profile needs {HOURS} hourly factors, got {}",
                hourly.len()
            ))
        })?;
        if hourly
            .iter()
            .any(|f| !(f.is_finite() && (0.0..=1.0).contains(f)))
        {
            return Err(TrafficError::InvalidDemand(
                "hourly factors are fractions of the peak, from 0 to 1".to_owned(),
            ));
        }
        if segment_weights.len() > MAX_SEGMENT_WEIGHTS {
            return Err(TrafficError::InvalidDemand(format!(
                "at most {MAX_SEGMENT_WEIGHTS} segment weights"
            )));
        }
        if segment_weights
            .values()
            .any(|w| !(w.is_finite() && (0.0..=MAX_SEGMENT_WEIGHT).contains(w)))
        {
            return Err(TrafficError::InvalidDemand(format!(
                "segment weights are from 0 to {MAX_SEGMENT_WEIGHT}"
            )));
        }
        Ok(Self {
            source: source.to_owned(),
            attribution: attribution.map(str::to_owned),
            hourly,
            segment_weights,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn attribution(&self) -> Option<&str> {
        self.attribution.as_deref()
    }

    pub fn hourly(&self) -> &[f64; HOURS] {
        &self.hourly
    }

    pub fn segment_weights(&self) -> &BTreeMap<String, f64> {
        &self.segment_weights
    }

    /// Where the per-road weights come from: the profile's own source when it
    /// carries weights, otherwise `"estimate"` (spawns proportional to the
    /// number of driving lanes of a road; no road-class data is used).
    pub fn segment_weights_source(&self) -> &str {
        if self.segment_weights.is_empty() {
            ESTIMATE_SOURCE
        } else {
            &self.source
        }
    }

    /// Demand at `hour` (any real number; it wraps at 24): the factors at the
    /// two surrounding whole hours, interpolated linearly, so 23.5 lies between
    /// the values at 23 and at 0.
    pub fn factor_at(&self, hour: f64) -> f64 {
        let hour = wrap_hour(hour);
        let whole = hour.floor();
        let index = (whole as usize).min(HOURS - 1);
        let (from, to) = (self.hourly[index], self.hourly[(index + 1) % HOURS]);
        from + (to - from) * (hour - whole)
    }
}

/// Folds any hour into `[0, 24)`.
pub(crate) fn wrap_hour(hour: f64) -> f64 {
    let wrapped = hour.rem_euclid(HOURS as f64);
    // `rem_euclid` can return 24.0 for a tiny negative input.
    if wrapped >= HOURS as f64 {
        0.0
    } else {
        wrapped
    }
}

/// A profile and the clock that reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct DemandConfig {
    pub profile: DemandProfile,
    /// Hour of day at tick 0, in `[0, 24)`.
    pub start_hour: f64,
    /// Simulated seconds of the clock per simulated second of the world: 1 is
    /// real time, 60 makes an hour pass in a minute, 0 stops the clock.
    pub time_scale: f64,
}

impl DemandConfig {
    /// The estimate, from 8 h, in real time.
    pub fn new(profile: DemandProfile) -> Self {
        Self {
            profile,
            start_hour: 8.0,
            time_scale: 1.0,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), TrafficError> {
        if !(self.start_hour.is_finite() && (0.0..24.0).contains(&self.start_hour)) {
            return Err(TrafficError::InvalidDemand(
                "start_hour must be in [0, 24)".to_owned(),
            ));
        }
        if !(self.time_scale.is_finite() && (0.0..=MAX_TIME_SCALE).contains(&self.time_scale)) {
            return Err(TrafficError::InvalidDemand(format!(
                "time_scale must be from 0 to {MAX_TIME_SCALE}"
            )));
        }
        Ok(())
    }

    /// Hour of day after `tick` steps of `dt` seconds: a pure function of the
    /// step count, no wall clock.
    pub fn hour_at(&self, tick: u64, dt: f64) -> f64 {
        wrap_hour(self.start_hour + tick as f64 * dt * self.time_scale / 3_600.0)
    }
}

/// What the demand is doing now.
#[derive(Debug, Clone, PartialEq)]
pub struct DemandStatus {
    /// Hour of the simulated day, in `[0, 24)`.
    pub hour: f64,
    /// Fraction of the peak that is wanted now.
    pub factor: f64,
    /// Vehicles wanted now: `round(cap * factor)`, wrecks included.
    pub target_vehicles: usize,
    /// The most vehicles, at factor 1.
    pub cap: usize,
    pub time_scale: f64,
    pub profile_source: String,
    pub profile_attribution: Option<String>,
    pub segment_weights_source: String,
    /// Vehicles taken off the road because demand fell.
    pub removed: u64,
}
