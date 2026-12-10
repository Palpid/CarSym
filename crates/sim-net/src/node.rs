//! A node: its physics, its link to the other node and the session logic.
//!
//! One loop owns everything. It polls the transport queue, applies the
//! simulated network conditions, handles messages, steps the local physics to
//! follow the shared tick, and sends the state of the own vehicle at a fixed
//! rate. There is no shared mutable state apart from the per-connection counters.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sim_core::{Control, Orientation};
use thiserror::Error;
use tokio::sync::mpsc;

use crate::arena::Arena;
use crate::clock::{Clock, ClockSync, tick_at};
use crate::impair::{Impairment, Link, Rng};
use crate::protocol::{MAX_FRAME, MAX_MEMBERS, Message, NodeKey, VehicleState, encode};
use crate::report::{Failover, ImpactRecord, Report, Sample, Summary};
use crate::session::Membership;
use crate::track::RemoteTrack;
use crate::transport::{
    CLOSE_FULL, INBOUND_CAPACITY, Inbound, NetError, Peer, PeerStats, Transport,
};

/// The fixed simulation rate of the core.
pub const TICK_HZ: u16 = 60;
const POLL: Duration = Duration::from_millis(1);
/// A peer that says nothing for this long is gone.
const SILENCE_US: u64 = 1_500_000;
const PING_EVERY_US: u64 = 250_000;
const SYNC_PING_EVERY_US: u64 = 100_000;
const HELLO_DEADLINE_US: u64 = 3_000_000;
/// The replica is respawned when it is this far from where its owner says the
/// vehicle was, in metres.
const SNAP_METRES: f64 = 1.5;
const SNAP_COOLDOWN_TICKS: u64 = 30;
const SAMPLE_EVERY_TICKS: u64 = 30;
/// Closest two states may be sent, in ticks, when the controls keep changing.
const MIN_TICKS_BETWEEN_STATES: u64 = 2;
/// Most ticks stepped in one pass of the loop when behind.
const MAX_CATCH_UP: u64 = 5;
const MAX_SAMPLES: usize = 4_000;
const HISTORY_TICKS: usize = 128;

#[derive(Debug, Clone)]
pub enum Role {
    Host,
    Join { invitation: String },
}

/// What a headless driver does. Time is in seconds since the start tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Idle,
    /// Straight at constant throttle, on parallel lanes.
    Cruise,
    /// Gentle turn at constant throttle, far apart.
    Circle,
    /// Head on, braking after five seconds.
    Approach,
    /// The host stays parked and the guest drives into it: the two physics
    /// worlds see the contact from opposite roles.
    Ram,
}

impl Script {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Cruise => "cruise",
            Self::Circle => "circle",
            Self::Approach => "approach",
            Self::Ram => "ram",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::Idle,
            Self::Cruise,
            Self::Circle,
            Self::Approach,
            Self::Ram,
        ]
        .into_iter()
        .find(|s| s.name() == name)
    }

    /// Where the vehicle of node `index` (0 the host, 1 the guest) starts.
    pub fn spawn(self, index: usize) -> (f64, f64, f64) {
        let side = if index == 0 { -1.0 } else { 1.0 };
        match self {
            Self::Approach => (
                side * 15.0,
                0.0,
                if index == 0 {
                    0.0
                } else {
                    std::f64::consts::PI
                },
            ),
            Self::Ram => (
                if index == 0 { 0.0 } else { 20.0 },
                0.0,
                if index == 0 {
                    0.0
                } else {
                    std::f64::consts::PI
                },
            ),
            Self::Circle => (side * 40.0, 0.0, 0.0),
            Self::Idle | Self::Cruise => (0.0, side * 6.0, 0.0),
        }
    }

    pub fn control(self, index: usize, seconds: f64) -> Control {
        let drive = |throttle, steer| Control {
            throttle,
            brake: 0.0,
            steer,
            gear: 1,
        };
        match self {
            Self::Idle => Control::default(),
            Self::Cruise => drive(0.4, 0.0),
            Self::Circle => drive(0.35, 0.3),
            Self::Ram if index == 0 => Control::default(),
            Self::Ram if seconds < 6.0 => drive(0.6, 0.0),
            Self::Approach if seconds < 5.0 => drive(0.6, 0.0),
            Self::Approach | Self::Ram => Control {
                brake: 1.0,
                gear: 1,
                ..Control::default()
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct NodeConfig {
    pub role: Role,
    pub bind: SocketAddr,
    pub impairment: Impairment,
    pub seed: u64,
    /// Makes this node's clock run fast (positive) or slow, in parts per million.
    pub clock_skew_ppm: f64,
    /// Whether the node follows the coordinator's clock. Off, it keeps the
    /// offset of the first exchange, to show what drift does without it.
    pub sync_enabled: bool,
    pub script: Script,
    /// Seconds of scripted driving after the start tick.
    pub run_seconds: f64,
    /// Seconds between the guest joining and the start tick.
    pub start_delay_seconds: f64,
    pub state_hz: u16,
    pub max_members: usize,
    /// How long the host waits for someone to join.
    pub join_timeout_seconds: f64,
}

impl Default for NodeConfig {
    fn default() -> Self {
        Self {
            role: Role::Host,
            bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            impairment: Impairment::default(),
            seed: 1,
            clock_skew_ppm: 0.0,
            sync_enabled: true,
            script: Script::Cruise,
            run_seconds: 10.0,
            start_delay_seconds: 2.0,
            state_hz: 20,
            max_members: 2,
            join_timeout_seconds: 30.0,
        }
    }
}

#[derive(Debug, Error)]
pub enum NodeError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("the physics refused its setup: {0}")]
    Physics(String),
    #[error("nobody joined in time")]
    NobodyJoined,
    #[error("the coordinator did not answer: {0}")]
    NoWelcome(&'static str),
    #[error("invalid configuration: {0}")]
    Config(&'static str),
}

struct Link2 {
    peer: Peer,
    /// The peer has said Hello (host) or Welcome (guest).
    active: bool,
    connected_us: u64,
    last_heard_us: u64,
}

struct Pings {
    next_id: u32,
    outstanding: BTreeMap<u32, u64>,
    last_sent_us: u64,
}

/// Runs a node to the end of its script and returns what it measured.
/// `on_invitation` receives the host's invitation code once it can be shared.
pub async fn run(
    config: NodeConfig,
    mut on_invitation: impl FnMut(&str),
) -> Result<Report, NodeError> {
    if config.state_hz == 0 || config.state_hz > TICK_HZ || config.max_members > MAX_MEMBERS {
        return Err(NodeError::Config("state rate or member limit out of range"));
    }
    let transport = Transport::bind(config.bind).await?;
    let me = transport.node_key();
    let clock = Clock::new(config.clock_skew_ppm);
    let (inbound_tx, mut inbound_rx) = mpsc::channel::<Inbound>(INBOUND_CAPACITY);
    let (conn_tx, mut conn_rx) = mpsc::channel(4);
    transport.listen(conn_tx);
    let hz = TICK_HZ;
    let dt = 1.0 / f64::from(hz);
    let state_every = u64::from(TICK_HZ / config.state_hz.max(1)).max(1);

    let is_host = matches!(config.role, Role::Host);
    let my_index = usize::from(!is_host);
    let mut report = Report {
        role: if is_host { "host" } else { "join" }.into(),
        script: config.script.name().into(),
        tick_hz: hz,
        state_hz: config.state_hz,
        delay_ms: config.impairment.delay_ms,
        jitter_ms: config.impairment.jitter_ms,
        loss: config.impairment.loss,
        ..Report::default()
    };
    report.clock.injected_skew_ppm = config.clock_skew_ppm;
    report.clock.sync_enabled = config.sync_enabled;

    let mut sync = ClockSync::default();
    let mut peer: Option<Link2> = None;
    let mut membership = Membership::new(rand_session(config.seed, &me), me);
    let mut coordinator_offset_us: i64 = 0;
    let mut link: Link<Inbound> = Link::new(config.impairment, config.seed ^ 0xA5A5, 4096);
    let mut pings = Pings {
        next_id: 1,
        outstanding: BTreeMap::new(),
        last_sent_us: 0,
    };
    let mut rtts_ms: Vec<f64> = Vec::new();
    let mut quic_rtt_ms: Option<f64> = None;
    let mut track = RemoteTrack::default();
    let mut arena: Option<Arena> = None;
    let mut base_tick: u64 = 0;
    let mut go_tick: Option<u64> = None;
    let mut joined_at_us: Option<u64> = None;
    let mut next_state_seq: u32 = 0;
    let mut last_sent_control: Option<Control> = None;
    let mut last_sent_tick: u64 = 0;
    let mut history: VecDeque<(u64, [f64; 3])> = VecDeque::new();
    let mut err_before: Vec<f64> = Vec::new();
    let mut err_after: Vec<f64> = Vec::new();
    let mut last_snap_tick: u64 = 0;
    let mut prev_relative: f64 = 0.0;
    let mut sim_ticks_run: u64 = 0;
    let mut stepped_to: u64 = 0;
    let mut run_started_us = 0_u64;
    // Counters when the scripted run began: udp tx, udp rx, datagram out, reliable out.
    let mut run_counters: Option<[u64; 4]> = None;
    let mut ended_us = 0_u64;
    let mut state_sent = 0_u64;
    let mut reliable_sent = 0_u64;
    let mut joining_phase = !is_host;
    let mut hello_sent = false;
    let started_us = clock.now_us();

    // The shared tick, from the coordinator's clock.
    let shared_tick =
        |clock: &Clock, sync: &ClockSync, membership: &Membership, offset: i64| -> (i64, u64) {
            let local = clock.now_us();
            let reference = if membership.coordinator == me {
                local as i64 + offset
            } else {
                sync.reference_us(local)
            };
            (reference, tick_at(reference, hz))
        };

    if is_host {
        on_invitation(&transport.invitation());
        arena = Some(make_arena(&config, my_index)?);
        base_tick = 0;
    }

    // The guest dials immediately.
    if let Role::Join { invitation } = &config.role {
        let connection = transport.connect(invitation).await?;
        let now = clock.now_us();
        let p = Peer::start(connection, true, inbound_tx.clone());
        p.send_reliable(encode(&Message::Hello { node: me }));
        reliable_sent += 1;
        hello_sent = true;
        peer = Some(Link2 {
            peer: p,
            active: false,
            connected_us: now,
            last_heard_us: now,
        });
        membership = Membership::new(0, me); // replaced by the Welcome
    }

    let mut ticker = tokio::time::interval(POLL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let hard_deadline_us = started_us
        + ((config.join_timeout_seconds + config.start_delay_seconds + config.run_seconds + 30.0)
            * 1.0e6) as u64;

    'main: loop {
        ticker.tick().await;
        let now = clock.now_us();
        if now > hard_deadline_us {
            break;
        }

        // New connections (the host, or a survivor that took over).
        while let Ok(connection) = conn_rx.try_recv() {
            let key = crate::transport::remote_key(&connection);
            let can_take = membership.coordinator == me
                && peer.is_none()
                && membership.members().len() < config.max_members;
            if !can_take {
                connection.close(
                    iroh::endpoint::VarInt::from_u32(CLOSE_FULL),
                    b"session full",
                );
                continue;
            }
            let _ = key;
            peer = Some(Link2 {
                peer: Peer::start(connection, false, inbound_tx.clone()),
                active: false,
                connected_us: now,
                last_heard_us: now,
            });
        }

        // Everything that arrived goes through the simulated link.
        while let Ok(item) = inbound_rx.try_recv() {
            let reliable = !matches!(item, Inbound::Datagram(..));
            link.push(now, item, reliable);
        }
        while let Some(item) = link.pop_due(now) {
            match item {
                Inbound::Closed(key) => {
                    if peer.as_ref().is_some_and(|p| p.peer.key == key) {
                        lose_peer(
                            &mut peer,
                            &mut membership,
                            &mut arena,
                            &mut track,
                            &mut history,
                            &mut report,
                            me,
                            &sync,
                            &mut coordinator_offset_us,
                            now,
                            stepped_to,
                            go_tick,
                            "closed",
                        );
                    }
                }
                Inbound::Reliable(key, message) => {
                    let Some(link2) = peer.as_mut().filter(|p| p.peer.key == key) else {
                        continue;
                    };
                    link2.last_heard_us = now;
                    match message {
                        Message::Hello { node } => {
                            if node != key {
                                report.rejected.spoofed += 1;
                                link2.peer.close(4, b"identity");
                                continue;
                            }
                            if membership.coordinator != me || link2.active {
                                report.rejected.wrong_phase += 1;
                                continue;
                            }
                            if !membership.admit(key, config.max_members) {
                                link2.peer.close(CLOSE_FULL, b"session full");
                                continue;
                            }
                            link2.active = true;
                            let (reference, tick) =
                                shared_tick(&clock, &sync, &membership, coordinator_offset_us);
                            let go = *go_tick.get_or_insert(
                                tick + (config.start_delay_seconds * f64::from(hz)) as u64,
                            );
                            let welcome = Message::Welcome {
                                session: membership.session,
                                epoch: membership.epoch,
                                coordinator: me,
                                tick_hz: hz,
                                shared_tick: tick,
                                coordinator_time_us: reference.max(0) as u64,
                                go_tick: go,
                                members: membership.members().to_vec(),
                            };
                            link2.peer.send_reliable(encode(&welcome));
                            reliable_sent += 1;
                            joined_at_us = Some(now);
                            report.joined = true;
                            report.go_tick = go;
                            let (x, y, yaw) = config.script.spawn(1);
                            if let Some(a) = arena.as_mut() {
                                a.place_replica(x, y, yaw);
                            }
                        }
                        Message::Welcome {
                            session,
                            epoch,
                            coordinator,
                            tick_hz,
                            coordinator_time_us,
                            go_tick: go,
                            members,
                            ..
                        } => {
                            if !joining_phase || tick_hz != hz || coordinator != key {
                                report.rejected.wrong_phase += 1;
                                continue;
                            }
                            membership =
                                Membership::from_welcome(session, epoch, coordinator, &members);
                            sync.seed(now, coordinator_time_us);
                            link2.active = true;
                            go_tick = Some(go);
                            report.go_tick = go;
                            report.joined = true;
                            joining_phase = false;
                            joined_at_us = Some(now);
                        }
                        Message::Ping { id, sent_us } => {
                            let (reference, tick) =
                                shared_tick(&clock, &sync, &membership, coordinator_offset_us);
                            link2.peer.send_reliable(encode(&Message::Pong {
                                id,
                                echo_us: sent_us,
                                coordinator_time_us: reference.max(0) as u64,
                                shared_tick: tick,
                            }));
                            reliable_sent += 1;
                        }
                        Message::Pong {
                            id,
                            coordinator_time_us,
                            ..
                        } => {
                            let Some(sent) = pings.outstanding.remove(&id) else {
                                report.rejected.unsolicited_pongs += 1;
                                continue;
                            };
                            quic_rtt_ms = link2.peer.quic_rtt_ms().or(quic_rtt_ms);
                            if rtts_ms.len() < 4_096 {
                                rtts_ms.push(now.saturating_sub(sent) as f64 / 1000.0);
                            }
                            let from_coordinator = membership.coordinator == key;
                            if from_coordinator && (config.sync_enabled || !sync.is_synced()) {
                                sync.sample(sent, now, coordinator_time_us);
                            }
                        }
                        Message::CoordinatorChange { epoch, coordinator } => {
                            if !membership.accept_change(epoch, coordinator) {
                                report.rejected.wrong_phase += 1;
                            }
                        }
                        Message::Impact {
                            tick,
                            relative_speed,
                            ..
                        } => {
                            if report.remote_impacts.len() < 64 {
                                report.remote_impacts.push(ImpactRecord {
                                    tick,
                                    relative_speed: f64::from(relative_speed),
                                });
                            }
                        }
                        Message::Bye => {
                            lose_peer(
                                &mut peer,
                                &mut membership,
                                &mut arena,
                                &mut track,
                                &mut history,
                                &mut report,
                                me,
                                &sync,
                                &mut coordinator_offset_us,
                                now,
                                stepped_to,
                                go_tick,
                                "bye",
                            );
                        }
                        Message::State(_) => report.rejected.wrong_channel += 1,
                    }
                }
                Inbound::Datagram(key, Message::State(state)) => {
                    let Some(link2) = peer.as_mut().filter(|p| p.peer.key == key && p.active)
                    else {
                        report.rejected.wrong_phase += 1;
                        continue;
                    };
                    link2.last_heard_us = now;
                    if !track.push(state.clone()) {
                        continue;
                    }
                    report.traffic.state_received += 1;
                    if let Some(a) = arena.as_mut() {
                        a.drive_replica(&state);
                        // Compare with where the replica was at the owner's tick.
                        if let Some(&(_, at)) = history.iter().find(|(t, _)| *t == state.tick) {
                            let error =
                                (at[0] - state.position[0]).hypot(at[1] - state.position[1]);
                            report.ghost.compared += 1;
                            if report.impacts.is_empty() && report.remote_impacts.is_empty() {
                                err_before.push(error);
                            } else {
                                err_after.push(error);
                            }
                            // A replica steered by late controls trails its owner by
                            // about speed times the age of the state: that much is expected.
                            let age = stepped_to.saturating_sub(state.tick) as f64 * dt;
                            let speed = f64::from(state.linear[0])
                                .hypot(f64::from(state.linear[1]))
                                .max(at[2]);
                            let allowed = SNAP_METRES + 1.5 * speed * age;
                            if error > allowed && stepped_to >= last_snap_tick + SNAP_COOLDOWN_TICKS
                            {
                                last_snap_tick = stepped_to;
                                report.ghost.snaps += 1;
                                report.ghost.snap_errors_m.push(error);
                                let lead =
                                    (stepped_to.saturating_sub(state.tick)).min(15) as f64 * dt;
                                let q = state.orientation.map(f64::from);
                                let yaw = Orientation {
                                    x: q[0],
                                    y: q[1],
                                    z: q[2],
                                    w: q[3],
                                }
                                .yaw();
                                let x = state.position[0] + f64::from(state.linear[0]) * lead;
                                let y = state.position[1] + f64::from(state.linear[1]) * lead;
                                if !a.place_replica(x, y, yaw) {
                                    report.ghost.respawn_refused += 1;
                                }
                                a.drive_replica(&state);
                            }
                        }
                    }
                }
                Inbound::Datagram(..) => report.rejected.wrong_channel += 1,
            }
        }

        // Pending connection that never says Hello.
        if let Some(p) = &peer {
            if !p.active && now.saturating_sub(p.connected_us) > HELLO_DEADLINE_US && !joining_phase
            {
                p.peer.close(4, b"no hello");
                peer = None;
            } else if joining_phase && now.saturating_sub(p.connected_us) > 5_000_000 {
                return Err(NodeError::NoWelcome("no welcome within 5 s"));
            }
        }
        if is_host && peer.is_none() && !report.joined {
            let waited = now.saturating_sub(started_us) as f64 / 1.0e6;
            if waited > config.join_timeout_seconds {
                return Err(NodeError::NobodyJoined);
            }
        }

        // Liveness.
        if let Some(p) = &peer
            && p.active
            && (now.saturating_sub(p.last_heard_us) > SILENCE_US || p.peer.is_closed())
        {
            lose_peer(
                &mut peer,
                &mut membership,
                &mut arena,
                &mut track,
                &mut history,
                &mut report,
                me,
                &sync,
                &mut coordinator_offset_us,
                now,
                stepped_to,
                go_tick,
                "silence",
            );
        }

        // Pings: fast until the guest has a clock estimate, then slowly.
        if let Some(p) = &peer {
            let every = if sync.is_synced() {
                PING_EVERY_US
            } else {
                SYNC_PING_EVERY_US
            };
            let wants = p.active || (hello_sent && !joining_phase);
            if wants && now.saturating_sub(pings.last_sent_us) >= every {
                pings.last_sent_us = now;
                let id = pings.next_id;
                pings.next_id = pings.next_id.wrapping_add(1);
                pings.outstanding.insert(id, now);
                while pings.outstanding.len() > 16 {
                    pings.outstanding.pop_first();
                }
                if p.peer
                    .send_reliable(encode(&Message::Ping { id, sent_us: now }))
                {
                    reliable_sent += 1;
                }
            }
        }

        // The guest starts its physics once it has a clock estimate.
        if !is_host && arena.is_none() && !joining_phase && sync.is_synced() {
            let (_, tick) = shared_tick(&clock, &sync, &membership, coordinator_offset_us);
            base_tick = tick;
            let mut a = make_arena(&config, my_index)?;
            let (x, y, yaw) = config.script.spawn(0);
            a.place_replica(x, y, yaw);
            arena = Some(a);
        }

        // Follow the shared tick.
        let Some(a) = arena.as_mut() else { continue };
        let (_, shared) = shared_tick(&clock, &sync, &membership, coordinator_offset_us);
        let target = shared.saturating_sub(base_tick);
        let mut steps = 0;
        while a.tick() < target && steps < MAX_CATCH_UP {
            let tick_now = base_tick + a.tick();
            let go = go_tick.unwrap_or(u64::MAX);
            let seconds = tick_now.saturating_sub(go) as f64 * dt;
            let control = if tick_now >= go {
                config.script.control(my_index, seconds)
            } else {
                Control::default()
            };
            a.drive_own(control);
            let before = relative_speed(a);
            let touched = a.step();
            steps += 1;
            stepped_to = base_tick + a.tick();
            if tick_now >= go && run_started_us == 0 {
                run_started_us = now;
            }
            if tick_now >= go
                && run_counters.is_none()
                && let Some(p) = peer.as_ref().filter(|p| p.active)
            {
                let (tx, rx) = p.peer.udp_bytes();
                run_counters = Some([
                    tx,
                    rx,
                    PeerStats::get(&p.peer.stats.datagram_bytes_out),
                    PeerStats::get(&p.peer.stats.reliable_bytes_out),
                ]);
            }
            if tick_now >= go {
                sim_ticks_run += 1;
            }
            prev_relative = if touched {
                before.max(prev_relative)
            } else {
                before
            };
            if touched {
                let relative = before.max(0.0);
                if report.impacts.len() < 64 {
                    report.impacts.push(ImpactRecord {
                        tick: stepped_to,
                        relative_speed: relative,
                    });
                }
                if let Some(p) = peer.as_ref().filter(|p| p.active) {
                    p.peer.send_reliable(encode(&Message::Impact {
                        tick: stepped_to,
                        relative_speed: relative as f32,
                        normal: [1.0, 0.0],
                    }));
                    reliable_sent += 1;
                }
            }
            if let Some(replica) = a.replica.and_then(|id| a.entity(id)) {
                let speed = replica.velocity.linear[0].hypot(replica.velocity.linear[1]);
                history.push_back((stepped_to, [replica.pose.x, replica.pose.y, speed]));
                if history.len() > HISTORY_TICKS {
                    history.pop_front();
                }
            }
            if let Some(own) = a.entity(a.own) {
                // At the fixed rate, and at once when the controls change, so that
                // the replica hears of a new input one tick after the owner applied
                // it instead of up to a whole state period later.
                let changed = last_sent_control != Some(own.control)
                    && stepped_to >= last_sent_tick + MIN_TICKS_BETWEEN_STATES;
                if (stepped_to.is_multiple_of(state_every) || changed)
                    && let Some(p) = peer.as_ref().filter(|p| p.active)
                {
                    last_sent_control = Some(own.control);
                    last_sent_tick = stepped_to;
                    next_state_seq = next_state_seq.wrapping_add(1);
                    let state = to_state(&own, next_state_seq, stepped_to);
                    if p.peer.send_datagram(encode(&Message::State(state))) {
                        state_sent += 1;
                    }
                }
                if stepped_to.is_multiple_of(SAMPLE_EVERY_TICKS)
                    && tick_now >= go
                    && report.own.len() < MAX_SAMPLES
                {
                    let wall = wall_us();
                    report.own.push(sample(&own, stepped_to, wall));
                    if let Some(replica) = a.replica.and_then(|id| a.entity(id)) {
                        report.ghost_view.push(sample(&replica, stepped_to, wall));
                    }
                }
            }
        }
        let _ = prev_relative;
        if let Some(go) = go_tick
            && shared >= go + (config.run_seconds * f64::from(hz)) as u64
        {
            ended_us = now;
            break 'main;
        }
    }

    // Goodbye, then the numbers.
    if let Some(p) = &peer {
        p.peer.send_reliable(encode(&Message::Bye));
        tokio::time::sleep(Duration::from_millis(150)).await;
        p.peer.say_goodbye();
    }
    if ended_us == 0 {
        ended_us = clock.now_us();
    }
    if let Some(p) = &peer {
        let (tx, rx) = p.peer.udp_bytes();
        report.traffic.udp_bytes_sent = tx;
        report.traffic.udp_bytes_received = rx;
    }
    if let Some(p) = &peer {
        absorb(&mut report, &p.peer.stats);
    }
    if let Some(start) = run_counters {
        let t = &mut report.traffic;
        t.run_udp_bytes_sent = t.udp_bytes_sent.saturating_sub(start[0]);
        t.run_udp_bytes_received = t.udp_bytes_received.saturating_sub(start[1]);
        t.run_datagram_bytes_sent = t.datagram_bytes_sent.saturating_sub(start[2]);
        t.run_reliable_bytes_sent = t.reliable_bytes_sent.saturating_sub(start[3]);
    }
    report.traffic.quic_rtt_ms = quic_rtt_ms;
    report.traffic.state_sent = state_sent;
    report.traffic.reliable_sent = reliable_sent;
    report.traffic.seconds = if run_started_us > 0 {
        ended_us.saturating_sub(run_started_us) as f64 / 1.0e6
    } else {
        0.0
    };
    report.traffic.run_seconds = report.traffic.seconds;
    report.rejected.stale_states += track.stale;
    report.rejected.simulated_loss = link.dropped_by_loss;
    report.rejected.link_full = link.dropped_by_capacity;
    report.rtt_ms = Summary::of(&rtts_ms);
    report.clock.synced = sync.is_synced();
    report.clock.offset_us = sync.offset_us();
    report.clock.best_rtt_us = sync.best_rtt_us();
    report.clock.drift_ppm = sync.drift_ppm();
    report.clock.rejected_samples = sync.rejected;
    report.ghost.error_m_before_impact = Summary::of(&err_before);
    report.ghost.error_m_after_impact = Summary::of(&err_after);
    report.ran_ticks = sim_ticks_run;
    report.coordinator_at_end = membership.coordinator == me;
    if let Some(f) = report.failover.as_mut() {
        f.ticks_after_takeover = stepped_to.saturating_sub(f.takeover_tick);
    }
    let _ = (joined_at_us, MAX_FRAME);
    transport.close().await;
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
fn lose_peer(
    peer: &mut Option<Link2>,
    membership: &mut Membership,
    arena: &mut Option<Arena>,
    track: &mut RemoteTrack,
    history: &mut VecDeque<(u64, [f64; 3])>,
    report: &mut Report,
    me: NodeKey,
    sync: &ClockSync,
    coordinator_offset_us: &mut i64,
    now: u64,
    tick: u64,
    go_tick: Option<u64>,
    cause: &'static str,
) {
    let Some(gone) = peer.take() else { return };
    gone.peer.close(0, b"gone");
    absorb(report, &gone.peer.stats);
    let (tx, rx) = gone.peer.udp_bytes();
    report.traffic.udp_bytes_sent = tx;
    report.traffic.udp_bytes_received = rx;
    report.peer_lost = cause != "bye";
    let silence_ms = now.saturating_sub(gone.last_heard_us) as f64 / 1000.0;
    if let Some(a) = arena.as_mut() {
        a.remove_replica();
    }
    *track = RemoteTrack::default();
    history.clear();
    let was_coordinator = membership.coordinator == gone.peer.key;
    if membership.remove(&gone.peer.key) == Some(me) && was_coordinator {
        // The survivor continues the same clock where the old coordinator left it.
        *coordinator_offset_us = sync.offset_us();
        report.failover = Some(Failover {
            silence_ms,
            cause: cause.into(),
            new_epoch: membership.epoch,
            takeover_tick: tick,
            ticks_after_takeover: 0,
        });
    }
    let _ = go_tick;
}

/// Adds what a connection counted to the report. Called when it ends, so that a
/// hostile connection that was closed still shows up in the numbers.
fn absorb(report: &mut Report, s: &PeerStats) {
    let t = &mut report.traffic;
    t.datagram_bytes_sent += PeerStats::get(&s.datagram_bytes_out);
    t.datagram_bytes_received += PeerStats::get(&s.datagram_bytes_in);
    t.reliable_bytes_sent += PeerStats::get(&s.reliable_bytes_out);
    t.reliable_bytes_received += PeerStats::get(&s.reliable_bytes_in);
    t.reliable_received += PeerStats::get(&s.reliable_in);
    let r = &mut report.rejected;
    r.malformed += PeerStats::get(&s.malformed);
    r.oversized += PeerStats::get(&s.oversized);
    r.rate_limited += PeerStats::get(&s.rate_limited);
    r.wrong_channel += PeerStats::get(&s.wrong_channel);
    r.queue_full += PeerStats::get(&s.queue_full);
}

fn make_arena(config: &NodeConfig, index: usize) -> Result<Arena, NodeError> {
    let (x, y, yaw) = config.script.spawn(index);
    Arena::new(config.seed, x, y, yaw).map_err(|e| NodeError::Physics(e.to_string()))
}

fn relative_speed(arena: &Arena) -> f64 {
    let (Some(own), Some(replica)) = (
        arena.entity(arena.own),
        arena.replica.and_then(|id| arena.entity(id)),
    ) else {
        return 0.0;
    };
    let (a, b) = (own.velocity.linear, replica.velocity.linear);
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn to_state(e: &sim_core::EntitySnapshot, seq: u32, tick: u64) -> VehicleState {
    let (o, v) = (e.orientation, e.velocity);
    VehicleState {
        seq,
        tick,
        position: [e.pose.x, e.pose.y, e.pose.z],
        orientation: [o.x as f32, o.y as f32, o.z as f32, o.w as f32],
        linear: v.linear.map(|c| c as f32),
        angular: v.angular.map(|c| c as f32),
        throttle: e.control.throttle as f32,
        brake: e.control.brake as f32,
        steer: e.control.steer as f32,
        gear: e.control.gear,
    }
}

fn sample(e: &sim_core::EntitySnapshot, tick: u64, wall_us: u64) -> Sample {
    Sample {
        tick,
        wall_us,
        x: e.pose.x,
        y: e.pose.y,
        yaw: e.pose.yaw,
        vx: e.velocity.linear[0],
        vy: e.velocity.linear[1],
    }
}

fn wall_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as u64)
}

/// A session id that is not secret and not meant to be: it only tells sessions apart.
fn rand_session(seed: u64, me: &NodeKey) -> u64 {
    let mut rng = Rng::new(seed ^ u64::from_le_bytes(me[..8].try_into().expect("32 bytes")));
    rng.next_u64()
}
