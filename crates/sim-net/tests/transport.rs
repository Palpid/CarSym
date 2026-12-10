//! Transport and hostile-peer tests. Everything stays on 127.0.0.1 with relays
//! and lookups disabled; nothing here reaches a public service.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use iroh::endpoint::Connection;
use sim_net::protocol::{MAX_DATAGRAM, Message, VehicleState, encode};
use sim_net::transport::{INBOUND_CAPACITY, Inbound, Peer, Transport};
use tokio::sync::mpsc;
use tokio::time::timeout;

const LOCAL: &str = "127.0.0.1:0";

fn state(seq: u32) -> VehicleState {
    VehicleState {
        seq,
        tick: u64::from(seq),
        position: [1.0, 2.0, 0.5],
        orientation: [0.0, 0.0, 0.0, 1.0],
        linear: [3.0, 0.0, 0.0],
        angular: [0.0; 3],
        throttle: 1.0,
        brake: 0.0,
        steer: 0.0,
        gear: 1,
    }
}

fn frame(message: &Message) -> Vec<u8> {
    let body = encode(message);
    let mut out = (body.len() as u16).to_le_bytes().to_vec();
    out.extend(body);
    out
}

/// A victim endpoint with a peer running on the first connection it accepts,
/// and the dialer's raw connection.
struct Pair {
    victim: Peer,
    inbound: mpsc::Receiver<Inbound>,
    attacker: Connection,
    _transports: (Transport, Transport),
}

async fn pair() -> Pair {
    let local: SocketAddr = LOCAL.parse().unwrap();
    let host = Transport::bind(local).await.expect("bind host");
    let guest = Transport::bind(local).await.expect("bind guest");
    let (connections, mut accepted) = mpsc::channel(4);
    host.listen(connections);
    let attacker = guest.connect(&host.invitation()).await.expect("connect");
    let connection = timeout(Duration::from_secs(5), accepted.recv())
        .await
        .expect("accept in time")
        .expect("a connection");
    let (tx, inbound) = mpsc::channel(INBOUND_CAPACITY);
    let victim = Peer::start(connection, false, tx);
    Pair {
        victim,
        inbound,
        attacker,
        _transports: (host, guest),
    }
}

async fn next(inbound: &mut mpsc::Receiver<Inbound>) -> Inbound {
    timeout(Duration::from_secs(5), inbound.recv())
        .await
        .expect("an event in time")
        .expect("the channel is open")
}

#[tokio::test]
async fn two_endpoints_exchange_reliable_messages_and_datagrams() {
    let local: SocketAddr = LOCAL.parse().unwrap();
    let host = Transport::bind(local).await.unwrap();
    let guest = Transport::bind(local).await.unwrap();
    let (connections, mut accepted) = mpsc::channel(4);
    host.listen(connections);
    let dialed = guest.connect(&host.invitation()).await.unwrap();
    let (host_tx, mut host_in) = mpsc::channel(INBOUND_CAPACITY);
    let (guest_tx, mut guest_in) = mpsc::channel(INBOUND_CAPACITY);
    let guest_peer = Peer::start(dialed, true, guest_tx);
    let host_peer = Peer::start(accepted.recv().await.unwrap(), false, host_tx);
    // The identity is the public key the handshake proved.
    assert_eq!(host_peer.key, guest.node_key());
    assert_eq!(guest_peer.key, host.node_key());

    let hello = Message::Hello {
        node: guest.node_key(),
    };
    assert!(guest_peer.send_reliable(encode(&hello)));
    match next(&mut host_in).await {
        Inbound::Reliable(from, message) => {
            assert_eq!(from, guest.node_key());
            assert_eq!(message, hello);
        }
        other => panic!("{other:?}"),
    }
    assert!(host_peer.send_reliable(encode(&Message::Bye)));
    assert!(matches!(
        next(&mut guest_in).await,
        Inbound::Reliable(_, Message::Bye)
    ));
    assert!(host_peer.send_datagram(encode(&Message::State(state(1)))));
    match next(&mut guest_in).await {
        Inbound::Datagram(_, Message::State(s)) => assert_eq!(s.seq, 1),
        other => panic!("{other:?}"),
    }
    let (tx, rx) = host_peer.udp_bytes();
    assert!(tx > 0 && rx > 0);
}

#[tokio::test]
async fn an_invitation_that_is_not_a_ticket_is_refused() {
    let local: SocketAddr = LOCAL.parse().unwrap();
    let node = Transport::bind(local).await.unwrap();
    for bad in ["", "hello", "endpoint", &"a".repeat(10_000)] {
        assert!(node.connect(bad).await.is_err(), "{bad:.20}");
    }
}

#[tokio::test]
async fn an_oversized_length_prefix_closes_the_connection_without_allocating() {
    let mut pair = pair().await;
    let (mut send, _recv) = pair.attacker.open_bi().await.unwrap();
    send.write_all(&[0xFF, 0xFF, 1, 2, 3]).await.unwrap();
    assert!(matches!(next(&mut pair.inbound).await, Inbound::Closed(_)));
    assert_eq!(pair.victim.stats.oversized.load(Ordering::Relaxed), 1);
    assert!(pair.victim.is_closed());
}

#[tokio::test]
async fn a_zero_length_frame_is_hostile_too() {
    let mut pair = pair().await;
    let (mut send, _recv) = pair.attacker.open_bi().await.unwrap();
    send.write_all(&[0, 0]).await.unwrap();
    assert!(matches!(next(&mut pair.inbound).await, Inbound::Closed(_)));
}

#[tokio::test]
async fn a_peer_that_keeps_sending_garbage_is_disconnected() {
    let mut pair = pair().await;
    let (mut send, _recv) = pair.attacker.open_bi().await.unwrap();
    let garbage = [3_u8, 0, 9, 9, 9];
    for _ in 0..40 {
        if send.write_all(&garbage).await.is_err() {
            break;
        }
    }
    assert!(matches!(next(&mut pair.inbound).await, Inbound::Closed(_)));
    let bad = pair.victim.stats.malformed.load(Ordering::Relaxed);
    assert!((9..=40).contains(&bad), "{bad}");
}

#[tokio::test]
async fn a_message_flood_is_rate_limited_and_the_queue_stays_bounded() {
    let mut pair = pair().await;
    let (mut send, _recv) = pair.attacker.open_bi().await.unwrap();
    let ping = frame(&Message::Ping { id: 1, sent_us: 1 });
    let mut burst = Vec::new();
    for _ in 0..3_000 {
        burst.extend_from_slice(&ping);
    }
    send.write_all(&burst).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut delivered = 0;
    while let Ok(Inbound::Reliable(..)) = pair.inbound.try_recv() {
        delivered += 1;
    }
    let limited = pair.victim.stats.rate_limited.load(Ordering::Relaxed);
    assert!(limited > 2_000, "rate limited {limited}");
    assert!(delivered <= 300, "delivered {delivered} of 3000");
    assert!(delivered <= INBOUND_CAPACITY);
}

#[tokio::test]
async fn datagram_abuse_is_counted_and_never_delivered() {
    let mut pair = pair().await;
    // Too big for the protocol, whatever the transport allows.
    let max = pair.attacker.max_datagram_size().expect("datagrams on");
    assert!(max > MAX_DATAGRAM);
    pair.attacker
        .send_datagram(vec![7_u8; MAX_DATAGRAM + 1].into())
        .unwrap();
    // Garbage and a control message on the datagram channel.
    pair.attacker.send_datagram(vec![1_u8; 20].into()).unwrap();
    pair.attacker
        .send_datagram(encode(&Message::Bye).into())
        .unwrap();
    // A good one after the bad ones still gets through.
    pair.attacker
        .send_datagram(encode(&Message::State(state(9))).into())
        .unwrap();
    match next(&mut pair.inbound).await {
        Inbound::Datagram(_, Message::State(s)) => assert_eq!(s.seq, 9),
        other => panic!("{other:?}"),
    }
    let stats = &pair.victim.stats;
    assert_eq!(stats.oversized.load(Ordering::Relaxed), 1);
    assert_eq!(stats.malformed.load(Ordering::Relaxed), 1);
    assert_eq!(stats.wrong_channel.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_second_stream_and_a_unidirectional_stream_are_refused_by_the_transport() {
    let pair = pair().await;
    let (mut first, _r) = pair.attacker.open_bi().await.unwrap();
    first.write_all(&[1]).await.unwrap();
    // The limits are 1 bidirectional and 0 unidirectional streams: opening
    // another either fails or waits for credit that never comes.
    let uni = timeout(Duration::from_millis(500), pair.attacker.open_uni()).await;
    assert!(uni.is_err() || uni.unwrap().is_err());
    let bi = timeout(Duration::from_millis(500), pair.attacker.open_bi()).await;
    assert!(bi.is_err() || bi.unwrap().is_err());
}
