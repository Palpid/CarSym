//! The clocks of a session.
//!
//! The coordinator's clock is the reference and the shared tick is a pure
//! function of it. Every other node estimates the coordinator's clock from
//! ping/pong exchanges and steps its simulation to follow it.

use std::collections::VecDeque;
use std::time::Instant;

/// A node's own monotonic clock, in microseconds since the node started.
/// `skew_ppm` makes it run fast or slow, to measure drift without a second machine.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    origin: Instant,
    skew_ppm: f64,
}

impl Clock {
    pub fn new(skew_ppm: f64) -> Self {
        Self {
            origin: Instant::now(),
            skew_ppm,
        }
    }

    pub fn now_us(&self) -> u64 {
        let real = self.origin.elapsed().as_micros() as f64;
        (real * (1.0 + self.skew_ppm * 1.0e-6)) as u64
    }
}

/// Estimate of the coordinator's clock from a node's own.
#[derive(Debug, Default)]
pub struct ClockSync {
    /// `(rtt_us, offset_us, local_us)` of the recent accepted samples.
    samples: VecDeque<(u64, i64, u64)>,
    offset_us: i64,
    synced: bool,
    pub rejected: u64,
}

/// Samples kept for the drift estimate: about two minutes at one every 250 ms.
const WINDOW: usize = 512;

impl ClockSync {
    /// Starts from a first guess, such as the time in the `Welcome`, which
    /// ignores the latency of the message.
    pub fn seed(&mut self, local_us: u64, coordinator_us: u64) {
        self.offset_us = coordinator_us as i64 - local_us as i64;
    }

    /// A completed exchange: the ping left at `sent_local_us`, the pong came back
    /// at `received_local_us` carrying the coordinator's clock at `coordinator_us`.
    pub fn sample(&mut self, sent_local_us: u64, received_local_us: u64, coordinator_us: u64) {
        let Some(rtt) = received_local_us.checked_sub(sent_local_us) else {
            self.rejected += 1;
            return;
        };
        // Assumes the two directions take the same time.
        let offset = coordinator_us as i64 + (rtt / 2) as i64 - received_local_us as i64;
        let best = self.samples.iter().map(|s| s.0).min().unwrap_or(rtt);
        // A sample that waited in a queue says more about the queue than the clock.
        if self.synced && rtt > best * 3 / 2 + 2_000 {
            self.rejected += 1;
            return;
        }
        self.samples.push_back((rtt, offset, received_local_us));
        if self.samples.len() > WINDOW {
            self.samples.pop_front();
        }
        self.offset_us = offset;
        self.synced = true;
    }

    /// The coordinator's clock now, estimated, in microseconds.
    pub fn reference_us(&self, local_us: u64) -> i64 {
        local_us as i64 + self.offset_us
    }

    pub fn offset_us(&self) -> i64 {
        self.offset_us
    }

    pub fn is_synced(&self) -> bool {
        self.synced
    }

    /// Smallest round trip among the recent samples.
    pub fn best_rtt_us(&self) -> Option<u64> {
        self.samples.iter().map(|s| s.0).min()
    }

    /// Rate at which the offset changes, in parts per million: how much faster
    /// the coordinator's clock runs than this one. A least-squares line through
    /// the samples whose round trip is close to the best one, because a slow
    /// round trip carries a wrong offset. `None` without eight such samples
    /// spanning two seconds.
    ///
    /// Resolution: the offset of one sample is good to roughly the polling
    /// period of the loop, so a span of `T` seconds resolves the drift to about
    /// `2 ms / T`, that is 330 ppm over 6 s and 33 ppm over a minute.
    pub fn drift_ppm(&self) -> Option<f64> {
        let best = self.samples.iter().map(|s| s.0).min()?;
        let good: Vec<(f64, f64)> = self
            .samples
            .iter()
            .filter(|s| s.0 <= best + best / 4 + 500)
            .map(|s| (s.2 as f64, s.1 as f64))
            .collect();
        let span = good.last()?.0 - good.first()?.0;
        if good.len() < 8 || span < 2.0e6 {
            return None;
        }
        let n = good.len() as f64;
        let (mx, my) = (
            good.iter().map(|p| p.0).sum::<f64>() / n,
            good.iter().map(|p| p.1).sum::<f64>() / n,
        );
        let sxx: f64 = good.iter().map(|p| (p.0 - mx).powi(2)).sum();
        let sxy: f64 = good.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
        (sxx > 0.0).then(|| sxy / sxx * 1.0e6)
    }
}

/// The shared tick for a coordinator-clock time.
pub fn tick_at(reference_us: i64, tick_hz: u16) -> u64 {
    (reference_us.max(0) as u128 * u128::from(tick_hz) / 1_000_000) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symmetric_exchange_recovers_the_offset() {
        let mut sync = ClockSync::default();
        // The coordinator is 5 s ahead; 20 ms each way.
        sync.sample(1_000_000, 1_040_000, 6_020_000 + 1_000_000 - 1_000_000);
        assert_eq!(sync.offset_us(), 6_020_000 + 20_000 - 1_040_000);
        assert_eq!(sync.reference_us(1_040_000), 6_040_000);
    }

    #[test]
    fn a_slow_sample_is_ignored_once_synced() {
        let mut sync = ClockSync::default();
        sync.sample(0, 1_000, 10_500);
        let before = sync.offset_us();
        sync.sample(2_000_000, 2_300_000, 2_010_000);
        assert_eq!(sync.offset_us(), before);
        assert_eq!(sync.rejected, 1);
    }

    #[test]
    fn drift_is_the_slope_of_the_offset() {
        let mut sync = ClockSync::default();
        // The local clock runs 500 ppm slow: the offset grows 500 us per second.
        for i in 1..21_u64 {
            let local = i * 500_000;
            let coordinator = local + local / 2_000 + 1_000_000 - 100;
            sync.sample(local - 200, local, coordinator);
        }
        let drift = sync.drift_ppm().expect("enough samples");
        assert!((drift - 500.0).abs() < 5.0, "{drift}");
    }

    #[test]
    fn ticks_follow_the_reference_clock() {
        assert_eq!(tick_at(1_000_000, 60), 60);
        assert_eq!(tick_at(-5, 60), 0);
        assert_eq!(tick_at(16_667, 60), 1);
    }
}
