//! What a node measured, and the comparison of the two nodes' reports.

use serde::{Deserialize, Serialize};

/// Distribution of a measured quantity.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub count: usize,
    pub min: f64,
    pub mean: f64,
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
}

impl Summary {
    pub fn of(values: &[f64]) -> Self {
        let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
        if sorted.is_empty() {
            return Self::default();
        }
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
        Self {
            count: sorted.len(),
            min: sorted[0],
            mean: sorted.iter().sum::<f64>() / sorted.len() as f64,
            p50: at(0.5),
            p95: at(0.95),
            max: sorted[sorted.len() - 1],
        }
    }
}

/// One pose of a vehicle at a shared tick, stamped with the wall clock of the
/// machine (both nodes run on one machine in the prototype, so the stamps are
/// comparable).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub tick: u64,
    pub wall_us: u64,
    pub x: f64,
    pub y: f64,
    pub yaw: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImpactRecord {
    pub tick: u64,
    pub relative_speed: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Traffic {
    pub state_sent: u64,
    pub state_received: u64,
    pub reliable_sent: u64,
    pub reliable_received: u64,
    /// Application bytes, as the protocol writes them (state datagrams).
    pub datagram_bytes_sent: u64,
    pub datagram_bytes_received: u64,
    /// Reliable stream bytes, with their 2-byte length prefix.
    pub reliable_bytes_sent: u64,
    pub reliable_bytes_received: u64,
    /// What QUIC put on the wire, headers and acknowledgements included.
    pub udp_bytes_sent: u64,
    pub udp_bytes_received: u64,
    /// The same counters over the scripted run only (after the start tick),
    /// which is what a bandwidth figure should use: the totals include the
    /// handshake and the wait.
    pub run_seconds: f64,
    pub run_udp_bytes_sent: u64,
    pub run_udp_bytes_received: u64,
    pub run_datagram_bytes_sent: u64,
    pub run_reliable_bytes_sent: u64,
    /// QUIC's own round-trip estimate at the end, in ms.
    pub quic_rtt_ms: Option<f64>,
    pub seconds: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Rejected {
    pub malformed: u64,
    pub oversized: u64,
    pub rate_limited: u64,
    pub wrong_channel: u64,
    pub wrong_phase: u64,
    pub spoofed: u64,
    pub stale_states: u64,
    pub unsolicited_pongs: u64,
    pub queue_full: u64,
    pub simulated_loss: u64,
    pub link_full: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClockReport {
    pub synced: bool,
    pub offset_us: i64,
    pub best_rtt_us: Option<u64>,
    /// Measured from the offset samples: how much faster the coordinator's clock runs.
    pub drift_ppm: Option<f64>,
    pub rejected_samples: u64,
    pub injected_skew_ppm: f64,
    pub sync_enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GhostReport {
    /// States compared with where the replica was at the same shared tick.
    pub compared: u64,
    pub error_m_before_impact: Summary,
    pub error_m_after_impact: Summary,
    pub snaps: u64,
    pub snap_errors_m: Vec<f64>,
    pub respawn_refused: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Failover {
    /// Silence before the node declared the coordinator gone.
    pub silence_ms: f64,
    /// `silence` (nothing heard), `closed` (the connection ended) or `bye`
    /// (the coordinator left on purpose).
    pub cause: String,
    pub new_epoch: u32,
    pub takeover_tick: u64,
    pub ticks_after_takeover: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub role: String,
    pub script: String,
    pub tick_hz: u16,
    pub state_hz: u16,
    pub delay_ms: u32,
    pub jitter_ms: u32,
    pub loss: f64,
    pub joined: bool,
    pub ran_ticks: u64,
    pub go_tick: u64,
    pub rtt_ms: Summary,
    pub traffic: Traffic,
    pub rejected: Rejected,
    pub clock: ClockReport,
    pub ghost: GhostReport,
    pub impacts: Vec<ImpactRecord>,
    pub remote_impacts: Vec<ImpactRecord>,
    pub peer_lost: bool,
    pub failover: Option<Failover>,
    pub coordinator_at_end: bool,
    pub own: Vec<Sample>,
    pub ghost_view: Vec<Sample>,
}

/// The two reports side by side.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Comparison {
    /// Real time between the two nodes reaching the same shared tick, in ms:
    /// how far apart the two simulations run.
    pub misalignment_ms: Summary,
    /// Distance between a vehicle in its owner's physics and its replica in the
    /// other node's, at the same shared tick, before the first impact.
    pub replica_error_m_before_impact: Summary,
    pub replica_error_m_after_impact: Summary,
    pub impacts_host: usize,
    pub impacts_join: usize,
    /// Difference between the shared ticks at which the two nodes first saw the contact.
    pub first_impact_tick_delta: Option<i64>,
    pub first_impact_speed_host: Option<f64>,
    pub first_impact_speed_join: Option<f64>,
}

fn matching(samples: &[Sample], tick: u64) -> Option<&Sample> {
    samples.iter().find(|s| s.tick == tick)
}

pub fn compare(host: &Report, join: &Report) -> Comparison {
    let mut misalignment = Vec::new();
    for h in &host.own {
        if let Some(j) = matching(&join.own, h.tick) {
            misalignment.push(h.wall_us.abs_diff(j.wall_us) as f64 / 1000.0);
        }
    }
    let first = |r: &Report| r.impacts.first().cloned();
    let (fh, fj) = (first(host), first(join));
    // Samples at or after the earliest contact either node saw count as "after".
    let contact = [fh.as_ref(), fj.as_ref()]
        .into_iter()
        .flatten()
        .map(|i| i.tick)
        .min();
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for (owner, other) in [(host, join), (join, host)] {
        for own in &owner.own {
            if let Some(view) = matching(&other.ghost_view, own.tick) {
                let error = (own.x - view.x).hypot(own.y - view.y);
                if contact.is_some_and(|c| own.tick >= c) {
                    after.push(error);
                } else {
                    before.push(error);
                }
            }
        }
    }
    Comparison {
        misalignment_ms: Summary::of(&misalignment),
        replica_error_m_before_impact: Summary::of(&before),
        replica_error_m_after_impact: Summary::of(&after),
        impacts_host: host.impacts.len(),
        impacts_join: join.impacts.len(),
        first_impact_tick_delta: match (&fh, &fj) {
            (Some(a), Some(b)) => Some(a.tick as i64 - b.tick as i64),
            _ => None,
        },
        first_impact_speed_host: fh.map(|i| i.relative_speed),
        first_impact_speed_join: fj.map(|i| i.relative_speed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_orders_and_ignores_non_finite_values() {
        let s = Summary::of(&[3.0, 1.0, f64::NAN, 2.0, 10.0]);
        assert_eq!((s.count, s.min, s.max, s.p50), (4, 1.0, 10.0, 3.0));
        assert_eq!(Summary::of(&[]), Summary::default());
    }

    #[test]
    fn the_comparison_matches_samples_by_tick() {
        let at = |tick, wall_us, x| Sample {
            tick,
            wall_us,
            x,
            ..Sample::default()
        };
        let host = Report {
            own: vec![at(30, 1_000, 0.0), at(60, 2_000, 5.0)],
            ghost_view: vec![at(30, 1_000, 0.0), at(60, 2_000, 5.0)],
            impacts: vec![ImpactRecord {
                tick: 50,
                relative_speed: 8.0,
            }],
            ..Report::default()
        };
        let join = Report {
            own: vec![at(30, 4_000, 1.0), at(60, 7_000, 6.0)],
            ghost_view: vec![at(30, 4_000, 1.5), at(60, 7_000, 3.0)],
            impacts: vec![ImpactRecord {
                tick: 52,
                relative_speed: 7.5,
            }],
            ..Report::default()
        };
        let c = compare(&host, &join);
        assert_eq!(c.misalignment_ms.count, 2);
        assert_eq!(c.misalignment_ms.max, 5.0);
        assert_eq!(c.first_impact_tick_delta, Some(-2));
        // Tick 30 is before the contact, tick 60 after.
        assert_eq!(c.replica_error_m_before_impact.count, 2);
        assert_eq!(c.replica_error_m_after_impact.count, 2);
        assert!((c.replica_error_m_after_impact.max - 2.0).abs() < 1e-9);
    }
}
