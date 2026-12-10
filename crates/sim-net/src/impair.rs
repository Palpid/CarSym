//! Simulated network conditions, applied in-process to what a node receives.
//!
//! No root tools and no kernel queueing: every incoming message is given a due
//! time, or dropped, here. Loss applies to datagrams. A reliable stream does not
//! lose messages, it retransmits them, so a "lost" reliable message is delayed
//! by a retransmission timeout instead and keeps its order.

use std::collections::BTreeMap;

/// A small deterministic generator (xorshift64*), so that a run can be repeated.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// What the link between two nodes does to what arrives.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Impairment {
    /// Added to every message, in each direction (so the round trip grows by twice).
    pub delay_ms: u32,
    /// Extra delay drawn uniformly from `0..=jitter_ms`; datagrams may reorder.
    pub jitter_ms: u32,
    /// Probability in `[0, 1]` that a datagram is lost.
    pub loss: f64,
}

/// Holds messages until their due time. Bounded: a full queue refuses more.
#[derive(Debug)]
pub struct Link<T> {
    impairment: Impairment,
    rng: Rng,
    queue: BTreeMap<(u64, u64), T>,
    sequence: u64,
    last_reliable_due: u64,
    capacity: usize,
    pub dropped_by_loss: u64,
    pub dropped_by_capacity: u64,
}

impl<T> Link<T> {
    pub fn new(impairment: Impairment, seed: u64, capacity: usize) -> Self {
        Self {
            impairment,
            rng: Rng::new(seed),
            queue: BTreeMap::new(),
            sequence: 0,
            last_reliable_due: 0,
            capacity,
            dropped_by_loss: 0,
            dropped_by_capacity: 0,
        }
    }

    /// Accepts a message that arrived at `now_us`; returns whether it was kept.
    pub fn push(&mut self, now_us: u64, item: T, reliable: bool) -> bool {
        let Impairment {
            delay_ms,
            jitter_ms,
            loss,
        } = self.impairment;
        let lost = loss > 0.0 && self.rng.unit() < loss;
        let delay = u64::from(delay_ms) * 1_000;
        let jitter = (self.rng.unit() * f64::from(jitter_ms) * 1_000.0) as u64;
        let mut due = now_us + delay + jitter;
        if reliable {
            if lost {
                // One retransmission timeout: twice the one-way delay plus 50 ms.
                due += 2 * delay + 50_000;
            }
            due = due.max(self.last_reliable_due);
            self.last_reliable_due = due;
        } else if lost {
            self.dropped_by_loss += 1;
            return false;
        }
        if self.queue.len() >= self.capacity {
            self.dropped_by_capacity += 1;
            return false;
        }
        self.sequence += 1;
        self.queue.insert((due, self.sequence), item);
        true
    }

    /// The next message whose time has come.
    pub fn pop_due(&mut self, now_us: u64) -> Option<T> {
        let (&key, _) = self.queue.first_key_value()?;
        if key.0 > now_us {
            return None;
        }
        self.queue.remove(&key)
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(delay_ms: u32, jitter_ms: u32, loss: f64) -> Link<u32> {
        let impairment = Impairment {
            delay_ms,
            jitter_ms,
            loss,
        };
        Link::new(impairment, 7, 100_000)
    }

    #[test]
    fn a_message_is_held_for_the_delay() {
        let mut link = link(100, 0, 0.0);
        assert!(link.push(1_000, 1, false));
        assert_eq!(link.pop_due(100_999), None);
        assert_eq!(link.pop_due(101_000), Some(1));
    }

    #[test]
    fn loss_follows_the_rate_for_datagrams_and_never_drops_reliable_ones() {
        let mut datagrams = link(0, 0, 0.05);
        let kept = (0..20_000).filter(|&i| datagrams.push(0, i, false)).count();
        let lost = 20_000 - kept;
        assert!((800..1_200).contains(&lost), "lost {lost} of 20000");
        let mut reliable = link(10, 0, 0.5);
        assert!((0..1_000).all(|i| reliable.push(0, i, true)));
        assert_eq!(reliable.len(), 1_000);
    }

    #[test]
    fn reliable_messages_keep_their_order_despite_jitter_and_retransmission() {
        let mut link = link(10, 40, 0.3);
        for i in 0..200 {
            link.push(u64::from(i) * 1_000, i, true);
        }
        let mut out = Vec::new();
        while let Some(i) = link.pop_due(u64::MAX) {
            out.push(i);
        }
        assert_eq!(out, (0..200).collect::<Vec<_>>());
    }

    #[test]
    fn the_queue_is_bounded() {
        let mut link = Link::new(Impairment::default(), 1, 4);
        let kept = (0..10).filter(|&i| link.push(0, i, false)).count();
        assert_eq!(kept, 4);
        assert_eq!(link.dropped_by_capacity, 6);
    }
}
