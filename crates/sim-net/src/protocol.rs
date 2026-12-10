//! The wire protocol, version 1.
//!
//! Every message starts with `[VERSION, tag]`, has a fixed layout (the member
//! list of `Welcome` is the only variable part and is capped), and is refused
//! if it is shorter or longer than that layout, carries a number that is not
//! finite or is out of range, or lists too many members. Decoding never
//! allocates more than [`MAX_MEMBERS`] keys and never panics.
//!
//! Two channels carry it: a reliable stream for everything but [`Message::State`]
//! (frames of at most [`MAX_FRAME`] bytes) and unreliable datagrams for
//! `State` (at most [`MAX_DATAGRAM`] bytes).

use sim_core::MAX_COORDINATE;
use thiserror::Error;

/// Protocol version; also part of the ALPN so that peers of another version do
/// not even complete the handshake.
pub const VERSION: u8 = 1;
/// ALPN identifier of this protocol on the QUIC connection.
pub const ALPN: &[u8] = b"carsym/p2p/1";
/// Largest frame on the reliable stream, in bytes.
pub const MAX_FRAME: usize = 512;
/// Largest datagram, in bytes.
pub const MAX_DATAGRAM: usize = 128;
/// Most members a session lists.
pub const MAX_MEMBERS: usize = 8;
/// Fastest linear or angular speed a state may claim, in m/s and rad/s.
pub const MAX_SPEED: f32 = 1_000.0;

/// The public key of a node, which is its identity.
pub type NodeKey = [u8; 32];

const TAG_HELLO: u8 = 1;
const TAG_WELCOME: u8 = 2;
const TAG_PING: u8 = 3;
const TAG_PONG: u8 = 4;
const TAG_COORDINATOR: u8 = 5;
const TAG_IMPACT: u8 = 6;
const TAG_BYE: u8 = 7;
const TAG_STATE: u8 = 16;

/// The state of the vehicle a node owns: pose, velocity and driver controls.
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleState {
    /// Per-sender counter; an old or repeated one is a reordered datagram.
    pub seq: u32,
    /// Shared tick at which the sender measured this state.
    pub tick: u64,
    pub position: [f64; 3],
    /// Unit quaternion `x, y, z, w`.
    pub orientation: [f32; 4],
    pub linear: [f32; 3],
    pub angular: [f32; 3],
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32,
    pub gear: i8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Joiner to coordinator: asks to enter the session.
    Hello {
        node: NodeKey,
    },
    /// Coordinator to joiner: membership, clock reference and start tick.
    Welcome {
        session: u64,
        epoch: u32,
        coordinator: NodeKey,
        tick_hz: u16,
        shared_tick: u64,
        coordinator_time_us: u64,
        /// Shared tick at which the scripted drivers start.
        go_tick: u64,
        members: Vec<NodeKey>,
    },
    Ping {
        id: u32,
        sent_us: u64,
    },
    Pong {
        id: u32,
        echo_us: u64,
        coordinator_time_us: u64,
        shared_tick: u64,
    },
    /// A new coordinator took over after the previous one went away.
    CoordinatorChange {
        epoch: u32,
        coordinator: NodeKey,
    },
    /// The sender's physics saw its vehicle touch the replica of yours.
    Impact {
        tick: u64,
        relative_speed: f32,
        normal: [f32; 2],
    },
    Bye,
    State(VehicleState),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("protocol version {0} is not supported")]
    Version(u8),
    #[error("unknown message tag {0}")]
    Tag(u8),
    #[error("message is shorter or longer than its layout")]
    Length,
    #[error("a number is not finite or is out of range")]
    Range,
    #[error("more than {MAX_MEMBERS} members")]
    TooManyMembers,
}

/// Serialises `message`. The result is always within the bound of its channel.
pub fn encode(message: &Message) -> Vec<u8> {
    let mut out = Vec::with_capacity(96);
    out.push(VERSION);
    match message {
        Message::Hello { node } => {
            out.push(TAG_HELLO);
            out.extend_from_slice(node);
        }
        Message::Welcome {
            session,
            epoch,
            coordinator,
            tick_hz,
            shared_tick,
            coordinator_time_us,
            go_tick,
            members,
        } => {
            out.push(TAG_WELCOME);
            out.extend_from_slice(&session.to_le_bytes());
            out.extend_from_slice(&epoch.to_le_bytes());
            out.extend_from_slice(coordinator);
            out.extend_from_slice(&tick_hz.to_le_bytes());
            out.extend_from_slice(&shared_tick.to_le_bytes());
            out.extend_from_slice(&coordinator_time_us.to_le_bytes());
            out.extend_from_slice(&go_tick.to_le_bytes());
            out.push(members.len().min(MAX_MEMBERS + 1) as u8);
            for member in members.iter().take(MAX_MEMBERS + 1) {
                out.extend_from_slice(member);
            }
        }
        Message::Ping { id, sent_us } => {
            out.push(TAG_PING);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&sent_us.to_le_bytes());
        }
        Message::Pong {
            id,
            echo_us,
            coordinator_time_us,
            shared_tick,
        } => {
            out.push(TAG_PONG);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&echo_us.to_le_bytes());
            out.extend_from_slice(&coordinator_time_us.to_le_bytes());
            out.extend_from_slice(&shared_tick.to_le_bytes());
        }
        Message::CoordinatorChange { epoch, coordinator } => {
            out.push(TAG_COORDINATOR);
            out.extend_from_slice(&epoch.to_le_bytes());
            out.extend_from_slice(coordinator);
        }
        Message::Impact {
            tick,
            relative_speed,
            normal,
        } => {
            out.push(TAG_IMPACT);
            out.extend_from_slice(&tick.to_le_bytes());
            out.extend_from_slice(&relative_speed.to_le_bytes());
            for v in normal {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        Message::Bye => out.push(TAG_BYE),
        Message::State(s) => {
            out.push(TAG_STATE);
            out.extend_from_slice(&s.seq.to_le_bytes());
            out.extend_from_slice(&s.tick.to_le_bytes());
            for v in s.position {
                out.extend_from_slice(&v.to_le_bytes());
            }
            for v in s.orientation.iter().chain(&s.linear).chain(&s.angular) {
                out.extend_from_slice(&v.to_le_bytes());
            }
            // Pedals and steering are quantised to 16 bits: 1.5e-5 resolution.
            for v in [s.throttle, s.brake, s.steer] {
                out.extend_from_slice(&quantise(v).to_le_bytes());
            }
            out.push(s.gear as u8);
        }
    }
    out
}

fn quantise(v: f32) -> i16 {
    // Saturating float-to-int conversion; NaN becomes zero.
    (v.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
}

/// A cursor that refuses to read past the end.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], ProtocolError> {
        let (head, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or(ProtocolError::Length)?;
        self.0 = rest;
        Ok(*head)
    }
    fn u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, ProtocolError> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64, ProtocolError> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32, ProtocolError> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn f64(&mut self) -> Result<f64, ProtocolError> {
        Ok(f64::from_le_bytes(self.take()?))
    }
    fn key(&mut self) -> Result<NodeKey, ProtocolError> {
        self.take()
    }
    fn finish(&self) -> Result<(), ProtocolError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ProtocolError::Length)
        }
    }
}

fn finite_f32(v: f32, bound: f32) -> Result<f32, ProtocolError> {
    if v.is_finite() && v.abs() <= bound {
        Ok(v)
    } else {
        Err(ProtocolError::Range)
    }
}

fn vec3(r: &mut Reader, bound: f32) -> Result<[f32; 3], ProtocolError> {
    Ok([
        finite_f32(r.f32()?, bound)?,
        finite_f32(r.f32()?, bound)?,
        finite_f32(r.f32()?, bound)?,
    ])
}

/// Parses one message, refusing anything that does not match the protocol.
pub fn decode(bytes: &[u8]) -> Result<Message, ProtocolError> {
    let mut r = Reader(bytes);
    let version = r.u8()?;
    if version != VERSION {
        return Err(ProtocolError::Version(version));
    }
    let message = match r.u8()? {
        TAG_HELLO => Message::Hello { node: r.key()? },
        TAG_WELCOME => {
            let session = r.u64()?;
            let epoch = r.u32()?;
            let coordinator = r.key()?;
            let tick_hz = r.u16()?;
            if !(1..=1000).contains(&tick_hz) {
                return Err(ProtocolError::Range);
            }
            let shared_tick = r.u64()?;
            let coordinator_time_us = r.u64()?;
            let go_tick = r.u64()?;
            let count = usize::from(r.u8()?);
            if count > MAX_MEMBERS {
                return Err(ProtocolError::TooManyMembers);
            }
            let members = (0..count).map(|_| r.key()).collect::<Result<_, _>>()?;
            Message::Welcome {
                session,
                epoch,
                coordinator,
                tick_hz,
                shared_tick,
                coordinator_time_us,
                go_tick,
                members,
            }
        }
        TAG_PING => Message::Ping {
            id: r.u32()?,
            sent_us: r.u64()?,
        },
        TAG_PONG => Message::Pong {
            id: r.u32()?,
            echo_us: r.u64()?,
            coordinator_time_us: r.u64()?,
            shared_tick: r.u64()?,
        },
        TAG_COORDINATOR => Message::CoordinatorChange {
            epoch: r.u32()?,
            coordinator: r.key()?,
        },
        TAG_IMPACT => Message::Impact {
            tick: r.u64()?,
            relative_speed: finite_f32(r.f32()?, MAX_SPEED * 2.0)?,
            normal: [finite_f32(r.f32()?, 1.5)?, finite_f32(r.f32()?, 1.5)?],
        },
        TAG_BYE => Message::Bye,
        TAG_STATE => {
            let seq = r.u32()?;
            let tick = r.u64()?;
            let mut position = [0.0; 3];
            for v in &mut position {
                *v = r.f64()?;
                if !(v.is_finite() && v.abs() <= MAX_COORDINATE) {
                    return Err(ProtocolError::Range);
                }
            }
            let mut orientation = [0.0; 4];
            for v in &mut orientation {
                *v = finite_f32(r.f32()?, 1.5)?;
            }
            let norm = orientation.iter().map(|v| v * v).sum::<f32>().sqrt();
            if (norm - 1.0).abs() > 0.05 {
                return Err(ProtocolError::Range);
            }
            for v in &mut orientation {
                *v /= norm;
            }
            let linear = vec3(&mut r, MAX_SPEED)?;
            let angular = vec3(&mut r, MAX_SPEED)?;
            let pedal = |raw: i16| f32::from(raw) / f32::from(i16::MAX);
            let throttle = pedal(i16::from_le_bytes(r.take()?));
            let brake = pedal(i16::from_le_bytes(r.take()?));
            let steer = pedal(i16::from_le_bytes(r.take()?));
            // Dequantising can overshoot by one step at -32768.
            if throttle.abs() > 1.0001 || brake.abs() > 1.0001 || steer.abs() > 1.0001 {
                return Err(ProtocolError::Range);
            }
            let gear = r.u8()? as i8;
            Message::State(VehicleState {
                seq,
                tick,
                position,
                orientation,
                linear,
                angular,
                throttle: throttle.clamp(-1.0, 1.0),
                brake: brake.clamp(-1.0, 1.0),
                steer: steer.clamp(-1.0, 1.0),
                gear,
            })
        }
        tag => return Err(ProtocolError::Tag(tag)),
    };
    r.finish()?;
    Ok(message)
}
