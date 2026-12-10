//! The view of a remote vehicle that a node renders: interpolated between the
//! states received, extrapolated for a little while past the newest one.

use std::collections::VecDeque;

use sim_core::Orientation;

use crate::protocol::VehicleState;

const CAPACITY: usize = 32;
/// Longest the newest state is extrapolated, in ticks (a quarter of a second at 60 Hz).
pub const MAX_EXTRAPOLATION_TICKS: f64 = 15.0;

/// Where to draw the remote vehicle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rendered {
    pub position: [f64; 3],
    pub yaw: f64,
    pub linear: [f32; 3],
    pub extrapolated: bool,
}

#[derive(Debug, Default)]
pub struct RemoteTrack {
    states: VecDeque<VehicleState>,
    pub stale: u64,
}

impl RemoteTrack {
    /// Keeps a state unless it is older than what is held. A datagram that
    /// arrives late is not worth more than the newer one already received.
    pub fn push(&mut self, state: VehicleState) -> bool {
        if let Some(newest) = self.states.back()
            && (state.tick <= newest.tick || state.seq.wrapping_sub(newest.seq) > u32::MAX / 2)
        {
            self.stale += 1;
            return false;
        }
        if self.states.len() == CAPACITY {
            self.states.pop_front();
        }
        self.states.push_back(state);
        true
    }

    pub fn newest(&self) -> Option<&VehicleState> {
        self.states.back()
    }

    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// The pose at shared tick `tick` (fractional). `None` before the first
    /// state, or when the newest is more than [`MAX_EXTRAPOLATION_TICKS`] old.
    pub fn at(&self, tick: f64, tick_seconds: f64) -> Option<Rendered> {
        let newest = self.states.back()?;
        let yaw_of = |s: &VehicleState| {
            let [x, y, z, w] = s.orientation.map(f64::from);
            Orientation { x, y, z, w }.yaw()
        };
        if tick >= newest.tick as f64 {
            let ahead = tick - newest.tick as f64;
            if ahead > MAX_EXTRAPOLATION_TICKS {
                return None;
            }
            let seconds = ahead * tick_seconds;
            let mut position = newest.position;
            for (p, v) in position.iter_mut().zip(newest.linear) {
                *p += f64::from(v) * seconds;
            }
            return Some(Rendered {
                position,
                yaw: yaw_of(newest) + f64::from(newest.angular[2]) * seconds,
                linear: newest.linear,
                extrapolated: ahead > 0.0,
            });
        }
        let after = self.states.iter().position(|s| s.tick as f64 >= tick)?;
        let (b, a) = (
            self.states.get(after)?,
            self.states.get(after.checked_sub(1)?)?,
        );
        let t = (tick - a.tick as f64) / (b.tick - a.tick) as f64;
        let lerp = |x: f64, y: f64| x + (y - x) * t;
        let mut yaw_delta = yaw_of(b) - yaw_of(a);
        yaw_delta -= std::f64::consts::TAU * (yaw_delta / std::f64::consts::TAU).round();
        Some(Rendered {
            position: [
                lerp(a.position[0], b.position[0]),
                lerp(a.position[1], b.position[1]),
                lerp(a.position[2], b.position[2]),
            ],
            yaw: yaw_of(a) + yaw_delta * t,
            linear: [0, 1, 2].map(|i| lerp(f64::from(a.linear[i]), f64::from(b.linear[i])) as f32),
            extrapolated: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(seq: u32, tick: u64, x: f64, vx: f32) -> VehicleState {
        VehicleState {
            seq,
            tick,
            position: [x, 0.0, 0.5],
            orientation: [0.0, 0.0, 0.0, 1.0],
            linear: [vx, 0.0, 0.0],
            angular: [0.0; 3],
            throttle: 0.0,
            brake: 0.0,
            steer: 0.0,
            gear: 1,
        }
    }

    #[test]
    fn it_interpolates_between_two_states() {
        let mut track = RemoteTrack::default();
        track.push(state(1, 100, 0.0, 10.0));
        track.push(state(2, 110, 1.0, 10.0));
        let mid = track.at(105.0, 1.0 / 60.0).unwrap();
        assert!((mid.position[0] - 0.5).abs() < 1e-9);
        assert!(!mid.extrapolated);
    }

    #[test]
    fn it_extrapolates_for_a_while_and_then_gives_up() {
        let mut track = RemoteTrack::default();
        track.push(state(1, 100, 0.0, 6.0));
        let ahead = track.at(110.0, 1.0 / 60.0).unwrap();
        assert!((ahead.position[0] - 1.0).abs() < 1e-6);
        assert!(ahead.extrapolated);
        assert_eq!(
            track.at(100.0 + MAX_EXTRAPOLATION_TICKS + 1.0, 1.0 / 60.0),
            None
        );
        assert_eq!(track.at(90.0, 1.0 / 60.0), None);
    }

    #[test]
    fn old_and_repeated_states_are_dropped() {
        let mut track = RemoteTrack::default();
        assert!(track.push(state(5, 100, 0.0, 0.0)));
        assert!(!track.push(state(5, 100, 9.0, 0.0)));
        assert!(!track.push(state(4, 90, 9.0, 0.0)));
        assert_eq!(track.stale, 2);
        assert_eq!(track.len(), 1);
    }

    #[test]
    fn it_never_holds_more_than_its_capacity() {
        let mut track = RemoteTrack::default();
        for i in 0..1_000 {
            track.push(state(i, u64::from(i), 0.0, 0.0));
        }
        assert_eq!(track.len(), CAPACITY);
    }
}
