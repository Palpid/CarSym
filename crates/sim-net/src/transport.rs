//! iroh over QUIC, restricted to direct local addresses.
//!
//! The endpoint is built without relays and without any address lookup, bound
//! to the one socket address the caller names, so nothing here contacts a public
//! service: no relay, no DNS, no pkarr, no port mapping (the crate feature is
//! off). A peer is reached only through the addresses inside its ticket.
//!
//! Hostile peers: frames are length-checked before anything is allocated,
//! messages are decoded strictly, every channel is bounded, a token bucket
//! limits what each connection may send, and a connection that breaks the
//! rules is closed.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use iroh::endpoint::{
    Connection, IdleTimeout, QuicTransportConfig, RecvStream, SendStream, VarInt, presets,
};
use iroh::{Endpoint, EndpointId};
use iroh_tickets::Ticket;
use iroh_tickets::endpoint::EndpointTicket;
use thiserror::Error;
use tokio::sync::{Semaphore, mpsc};

use crate::protocol::{ALPN, MAX_DATAGRAM, MAX_FRAME, Message, NodeKey, decode};

/// Connections that are still shaking hands, at most.
const MAX_PENDING_CONNECTIONS: usize = 8;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(3);
/// Malformed messages tolerated from one connection before it is closed.
const MAX_MALFORMED: u64 = 8;
/// Messages dropped for exceeding the rate before the connection is closed.
const MAX_RATE_DROPS: u64 = 5_000;
/// Messages per second, with a burst of twice that, per channel.
const RELIABLE_RATE: f64 = 100.0;
const DATAGRAM_RATE: f64 = 400.0;
/// Capacity of the queue between a connection and the node loop.
pub const INBOUND_CAPACITY: usize = 512;
const OUTBOUND_CAPACITY: usize = 64;

const CLOSE_BYE: u32 = 0;
const CLOSE_OVERSIZE: u32 = 1;
const CLOSE_FLOOD: u32 = 2;
const CLOSE_MALFORMED: u32 = 3;
const CLOSE_PROTOCOL: u32 = 4;
pub const CLOSE_FULL: u32 = 5;

#[derive(Debug, Error)]
pub enum NetError {
    #[error("cannot bind the endpoint: {0}")]
    Bind(String),
    #[error("not a valid invitation code: {0}")]
    Ticket(String),
    #[error("cannot connect: {0}")]
    Connect(String),
}

/// What the node loop hears from a connection.
#[derive(Debug)]
pub enum Inbound {
    /// A message from the reliable stream.
    Reliable(NodeKey, Message),
    /// A state from the datagram channel.
    Datagram(NodeKey, Message),
    /// The connection is over.
    Closed(NodeKey),
}

/// Counters of one connection, written by its tasks and read by the node.
#[derive(Debug, Default)]
pub struct PeerStats {
    pub reliable_bytes_in: AtomicU64,
    pub reliable_bytes_out: AtomicU64,
    pub datagram_bytes_in: AtomicU64,
    pub datagram_bytes_out: AtomicU64,
    pub reliable_in: AtomicU64,
    pub datagrams_in: AtomicU64,
    pub malformed: AtomicU64,
    pub oversized: AtomicU64,
    pub rate_limited: AtomicU64,
    pub wrong_channel: AtomicU64,
    pub queue_full: AtomicU64,
}

impl PeerStats {
    pub fn get(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }
    fn add(counter: &AtomicU64, n: u64) {
        counter.fetch_add(n, Ordering::Relaxed);
    }
}

/// One iroh endpoint.
#[derive(Clone)]
pub struct Transport {
    endpoint: Endpoint,
}

impl Transport {
    /// Binds `bind` (use port 0 for any free port) with no relay and no lookup.
    pub async fn bind(bind: SocketAddr) -> Result<Self, NetError> {
        let quic = QuicTransportConfig::builder()
            // The one stream the protocol uses, opened by the dialer.
            .max_concurrent_bidi_streams(VarInt::from_u32(1))
            .max_concurrent_uni_streams(VarInt::from_u32(0))
            // The datagram queue is bounded: past it the oldest are dropped.
            .datagram_receive_buffer_size(Some(32 * 1024))
            .datagram_send_buffer_size(32 * 1024)
            .max_idle_timeout(Some(
                IdleTimeout::try_from(Duration::from_secs(10)).expect("10 s is a valid timeout"),
            ))
            .keep_alive_interval(Duration::from_secs(2))
            .build();
        let endpoint = Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .bind_addr(bind)
            .map_err(|e| NetError::Bind(e.to_string()))?
            .alpns(vec![ALPN.to_vec()])
            .transport_config(quic)
            .bind()
            .await
            .map_err(|e| NetError::Bind(e.to_string()))?;
        Ok(Self { endpoint })
    }

    pub fn node_key(&self) -> NodeKey {
        *self.endpoint.id().as_bytes()
    }

    /// The invitation code: this endpoint's id and its direct addresses.
    pub fn invitation(&self) -> String {
        EndpointTicket::new(self.endpoint.addr()).encode_string()
    }

    pub async fn connect(&self, invitation: &str) -> Result<Connection, NetError> {
        let ticket = EndpointTicket::decode_string(invitation)
            .map_err(|e| NetError::Ticket(e.to_string()))?;
        tokio::time::timeout(
            HANDSHAKE_TIMEOUT * 2,
            self.endpoint.connect(ticket.endpoint_addr().clone(), ALPN),
        )
        .await
        .map_err(|_| NetError::Connect("handshake timed out".into()))?
        .map_err(|e| NetError::Connect(e.to_string()))
    }

    /// Accepts connections in the background, a few at a time, each within a
    /// time limit, and sends the established ones to `out`.
    pub fn listen(&self, out: mpsc::Sender<Connection>) -> tokio::task::JoinHandle<()> {
        let endpoint = self.endpoint.clone();
        let permits = Arc::new(Semaphore::new(MAX_PENDING_CONNECTIONS));
        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let Ok(permit) = permits.clone().try_acquire_owned() else {
                    incoming.refuse();
                    continue;
                };
                let out = out.clone();
                tokio::spawn(async move {
                    let connected = tokio::time::timeout(HANDSHAKE_TIMEOUT, incoming).await;
                    drop(permit);
                    if let Ok(Ok(connection)) = connected {
                        let _ = out.send(connection).await;
                    }
                });
            }
        })
    }

    pub async fn close(&self) {
        let _ = tokio::time::timeout(Duration::from_secs(1), self.endpoint.close()).await;
    }
}

/// The identity a connection proved during the handshake.
pub fn remote_key(connection: &Connection) -> NodeKey {
    let id: EndpointId = connection.remote_id();
    *id.as_bytes()
}

/// A connection with its tasks running.
pub struct Peer {
    pub key: NodeKey,
    pub stats: Arc<PeerStats>,
    connection: Connection,
    reliable: mpsc::Sender<Vec<u8>>,
}

impl Peer {
    /// Starts the readers and the writer of `connection`. The dialer opens the
    /// stream, the other side waits for it.
    pub fn start(connection: Connection, dialer: bool, inbound: mpsc::Sender<Inbound>) -> Self {
        let key = remote_key(&connection);
        let stats = Arc::new(PeerStats::default());
        let (reliable, outgoing) = mpsc::channel(OUTBOUND_CAPACITY);
        tokio::spawn(stream_task(
            connection.clone(),
            dialer,
            key,
            stats.clone(),
            inbound.clone(),
            outgoing,
        ));
        tokio::spawn(datagram_task(
            connection.clone(),
            key,
            stats.clone(),
            inbound,
        ));
        Self {
            key,
            stats,
            connection,
            reliable,
        }
    }

    /// Queues a message on the reliable stream. Returns false when the queue is
    /// full or the connection is gone.
    pub fn send_reliable(&self, frame: Vec<u8>) -> bool {
        debug_assert!(frame.len() <= MAX_FRAME);
        self.reliable.try_send(frame).is_ok()
    }

    /// Sends an unreliable datagram; losing it is acceptable.
    pub fn send_datagram(&self, payload: Vec<u8>) -> bool {
        debug_assert!(payload.len() <= MAX_DATAGRAM);
        let len = payload.len() as u64;
        let sent = self.connection.send_datagram(Bytes::from(payload)).is_ok();
        if sent {
            PeerStats::add(&self.stats.datagram_bytes_out, len);
        }
        sent
    }

    /// Bytes on the wire so far, as QUIC counts them: payload, headers, acks.
    pub fn udp_bytes(&self) -> (u64, u64) {
        let stats = self.connection.stats();
        (stats.udp_tx.bytes, stats.udp_rx.bytes)
    }

    /// QUIC's own round-trip estimate of the main path, in ms.
    pub fn quic_rtt_ms(&self) -> Option<f64> {
        self.connection
            .rtt(iroh::endpoint::PathId::ZERO)
            .map(|rtt| rtt.as_secs_f64() * 1000.0)
    }

    pub fn is_closed(&self) -> bool {
        self.connection.close_reason().is_some()
    }

    pub fn close(&self, code: u32, reason: &[u8]) {
        self.connection.close(VarInt::from_u32(code), reason);
    }

    pub fn say_goodbye(&self) {
        self.close(CLOSE_BYE, b"bye");
    }
}

/// A token bucket: `rate` messages per second, bursts of `2 * rate`.
struct Bucket {
    tokens: f64,
    rate: f64,
    last: Instant,
}

impl Bucket {
    fn new(rate: f64) -> Self {
        Self {
            tokens: rate * 2.0,
            rate,
            last: Instant::now(),
        }
    }
    fn allow(&mut self) -> bool {
        let now = Instant::now();
        let earned = now.duration_since(self.last).as_secs_f64() * self.rate;
        self.last = now;
        self.tokens = (self.tokens + earned).min(self.rate * 2.0);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

async fn stream_task(
    connection: Connection,
    dialer: bool,
    key: NodeKey,
    stats: Arc<PeerStats>,
    inbound: mpsc::Sender<Inbound>,
    outgoing: mpsc::Receiver<Vec<u8>>,
) {
    let opened = if dialer {
        connection.open_bi().await.ok()
    } else {
        tokio::time::timeout(HANDSHAKE_TIMEOUT, connection.accept_bi())
            .await
            .ok()
            .and_then(Result::ok)
    };
    let Some((send, recv)) = opened else {
        connection.close(VarInt::from_u32(CLOSE_PROTOCOL), b"no stream");
        let _ = inbound.send(Inbound::Closed(key)).await;
        return;
    };
    tokio::spawn(write_frames(send, outgoing, stats.clone()));
    read_frames(&connection, recv, key, &stats, &inbound).await;
    let _ = inbound.send(Inbound::Closed(key)).await;
}

async fn write_frames(
    mut send: SendStream,
    mut outgoing: mpsc::Receiver<Vec<u8>>,
    stats: Arc<PeerStats>,
) {
    while let Some(frame) = outgoing.recv().await {
        let Ok(len) = u16::try_from(frame.len()) else {
            continue;
        };
        if len == 0 || usize::from(len) > MAX_FRAME {
            continue;
        }
        let mut wire = Vec::with_capacity(frame.len() + 2);
        wire.extend_from_slice(&len.to_le_bytes());
        wire.extend_from_slice(&frame);
        if send.write_all(&wire).await.is_err() {
            return;
        }
        PeerStats::add(&stats.reliable_bytes_out, wire.len() as u64);
    }
    let _ = send.finish();
}

async fn read_frames(
    connection: &Connection,
    mut recv: RecvStream,
    key: NodeKey,
    stats: &PeerStats,
    inbound: &mpsc::Sender<Inbound>,
) {
    let mut bucket = Bucket::new(RELIABLE_RATE);
    let mut buffer = [0_u8; MAX_FRAME];
    loop {
        let mut header = [0_u8; 2];
        if recv.read_exact(&mut header).await.is_err() {
            return;
        }
        let len = usize::from(u16::from_le_bytes(header));
        // Checked before reading: a hostile length costs nothing.
        if len == 0 || len > MAX_FRAME {
            PeerStats::add(&stats.oversized, 1);
            connection.close(VarInt::from_u32(CLOSE_OVERSIZE), b"frame size");
            return;
        }
        if recv.read_exact(&mut buffer[..len]).await.is_err() {
            return;
        }
        PeerStats::add(&stats.reliable_bytes_in, len as u64 + 2);
        if !bucket.allow() {
            let dropped = stats.rate_limited.fetch_add(1, Ordering::Relaxed) + 1;
            if dropped > MAX_RATE_DROPS {
                connection.close(VarInt::from_u32(CLOSE_FLOOD), b"flood");
                return;
            }
            continue;
        }
        match decode(&buffer[..len]) {
            Ok(Message::State(_)) => {
                PeerStats::add(&stats.wrong_channel, 1);
            }
            Ok(message) => {
                PeerStats::add(&stats.reliable_in, 1);
                if inbound.try_send(Inbound::Reliable(key, message)).is_err() {
                    PeerStats::add(&stats.queue_full, 1);
                }
            }
            Err(_) => {
                let bad = stats.malformed.fetch_add(1, Ordering::Relaxed) + 1;
                if bad > MAX_MALFORMED {
                    connection.close(VarInt::from_u32(CLOSE_MALFORMED), b"malformed");
                    return;
                }
            }
        }
    }
}

async fn datagram_task(
    connection: Connection,
    key: NodeKey,
    stats: Arc<PeerStats>,
    inbound: mpsc::Sender<Inbound>,
) {
    let mut bucket = Bucket::new(DATAGRAM_RATE);
    while let Ok(datagram) = connection.read_datagram().await {
        PeerStats::add(&stats.datagram_bytes_in, datagram.len() as u64);
        if datagram.len() > MAX_DATAGRAM {
            PeerStats::add(&stats.oversized, 1);
            continue;
        }
        if !bucket.allow() {
            let dropped = stats.rate_limited.fetch_add(1, Ordering::Relaxed) + 1;
            if dropped > MAX_RATE_DROPS {
                connection.close(VarInt::from_u32(CLOSE_FLOOD), b"flood");
                return;
            }
            continue;
        }
        match decode(&datagram) {
            Ok(message @ Message::State(_)) => {
                PeerStats::add(&stats.datagrams_in, 1);
                if inbound.try_send(Inbound::Datagram(key, message)).is_err() {
                    PeerStats::add(&stats.queue_full, 1);
                }
            }
            Ok(_) => PeerStats::add(&stats.wrong_channel, 1),
            Err(_) => {
                let bad = stats.malformed.fetch_add(1, Ordering::Relaxed) + 1;
                if bad > MAX_MALFORMED {
                    connection.close(VarInt::from_u32(CLOSE_MALFORMED), b"malformed");
                    return;
                }
            }
        }
    }
}
