//! Two real processes on 127.0.0.1, each with its own physics, plus hostile
//! peers. No relay, DNS or public service is involved: the binary binds one local
//! address and the invitation carries only that address.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::Value;
use sim_net::protocol::{Message, encode};
use sim_net::report::{Report, compare};
use sim_net::transport::Transport;

const BIN: &str = env!("CARGO_BIN_EXE_p2p-demo");

struct Proc {
    child: Child,
    events: Receiver<Value>,
}

impl Proc {
    fn start(args: &[&str]) -> Self {
        let mut child = Command::new(BIN)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the binary starts");
        let stdout = child.stdout.take().expect("piped");
        let (tx, events) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(value) = serde_json::from_str::<Value>(&line) {
                    let _ = tx.send(value);
                }
            }
        });
        Self { child, events }
    }

    fn event(&self, name: &str, limit: Duration) -> Option<Value> {
        let deadline = Instant::now() + limit;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.events.recv_timeout(left) {
                Ok(value) if value["event"] == name => return Some(value),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    }

    fn report(&self, limit: Duration) -> Report {
        let value = self.event("report", limit).expect("a report arrives");
        serde_json::from_value(value["report"].clone()).expect("a well-formed report")
    }

    fn invitation(&self) -> String {
        let value = self
            .event("invitation", Duration::from_secs(15))
            .expect("the host prints an invitation");
        value["invitation"].as_str().expect("a string").to_string()
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const WAIT: Duration = Duration::from_secs(60);

fn pair(
    run_seconds: &str,
    script: &str,
    host_extra: &[&str],
    guest_extra: &[&str],
) -> (Proc, Proc) {
    let mut host_args = vec![
        "host",
        "--script",
        script,
        "--run-seconds",
        run_seconds,
        "--full",
    ];
    host_args.extend_from_slice(host_extra);
    let host = Proc::start(&host_args);
    let invitation = host.invitation();
    let mut guest_args = vec![
        "join",
        &invitation,
        "--script",
        script,
        "--run-seconds",
        run_seconds,
        "--full",
    ];
    guest_args.extend_from_slice(guest_extra);
    let guest = Proc::start(&guest_args);
    (host, guest)
}

#[test]
fn two_processes_connect_with_a_code_and_see_each_other_move() {
    let (host, guest) = pair("5", "cruise", &[], &[]);
    let (host, guest) = (host.report(WAIT), guest.report(WAIT));
    assert!(host.joined && guest.joined);
    assert!(host.coordinator_at_end && !guest.coordinator_at_end);
    for (name, report) in [("host", &host), ("guest", &guest)] {
        assert!(
            report.traffic.state_received >= 60,
            "{name}: {}",
            report.traffic.state_received
        );
        assert!(
            report.ran_ticks >= 290,
            "{name} ran {} ticks",
            report.ran_ticks
        );
        // The other vehicle moved in this node's physics.
        let (first, last) = (&report.ghost_view[0], report.ghost_view.last().unwrap());
        assert!(
            last.x - first.x > 3.0,
            "{name}: the replica moved {} m",
            last.x - first.x
        );
        assert!(report.ghost.error_m_before_impact.max < 1.5, "{name}");
        assert_eq!(
            report.rejected.malformed + report.rejected.oversized + report.rejected.spoofed,
            0
        );
    }
    let both = compare(&host, &guest);
    assert!(both.misalignment_ms.count >= 8);
    assert!(
        both.misalignment_ms.max < 50.0,
        "{:?}",
        both.misalignment_ms
    );
    assert!(both.replica_error_m_before_impact.max < 1.5);
}

#[test]
fn a_contact_between_vehicles_of_different_nodes_is_seen_by_both() {
    let (host, guest) = pair("9", "approach", &[], &[]);
    let (host, guest) = (host.report(WAIT), guest.report(WAIT));
    for (name, report) in [("host", &host), ("guest", &guest)] {
        assert_eq!(report.impacts.len(), 1, "{name} saw {:?}", report.impacts);
        assert_eq!(report.remote_impacts.len(), 1, "{name}");
    }
    let both = compare(&host, &guest);
    // Symmetric and with no added latency, the two physics agree to the tick.
    assert!(both.first_impact_tick_delta.unwrap().abs() <= 2, "{both:?}");
    let (a, b) = (
        both.first_impact_speed_host.unwrap(),
        both.first_impact_speed_join.unwrap(),
    );
    assert!((a - b).abs() < 0.5, "{a} vs {b}");
}

#[test]
fn simulated_delay_and_loss_shift_the_contact_but_do_not_break_the_session() {
    let link = ["--delay-ms", "100", "--jitter-ms", "20", "--loss", "0.05"];
    let (host, guest) = pair("9", "ram", &link, &link);
    let (host, guest) = (host.report(WAIT), guest.report(WAIT));
    assert!(host.rtt_ms.min >= 195.0, "{:?}", host.rtt_ms);
    assert!(host.rejected.simulated_loss + guest.rejected.simulated_loss > 0);
    assert!(host.ran_ticks >= 500 && guest.ran_ticks >= 500);
    // The owner of the moving car sees the contact first; the other later.
    let delta = compare(&host, &guest)
        .first_impact_tick_delta
        .expect("both saw it");
    assert!((3..=40).contains(&delta), "{delta}");
}

#[test]
fn when_the_coordinator_dies_the_other_node_takes_over_and_continues() {
    let (mut host, guest) = pair("9", "cruise", &[], &[]);
    // Two seconds to the start tick, then a few seconds of driving.
    sleep(Duration::from_millis(5_500));
    host.child.kill().expect("kill the host");
    let _ = host.child.wait();
    let guest = guest.report(WAIT);
    let failover = guest.failover.expect("the survivor took over");
    assert!(
        ["silence", "closed"].contains(&failover.cause.as_str()),
        "{failover:?}"
    );
    assert_eq!(failover.new_epoch, 1);
    assert!(guest.coordinator_at_end && guest.peer_lost);
    // It kept simulating to the end of the run.
    assert!(guest.ran_ticks >= 9 * 60 - 10, "{} ticks", guest.ran_ticks);
    assert!(failover.ticks_after_takeover >= 60);
}

#[test]
fn hostile_peers_are_rejected_and_the_host_serves_the_real_guest() {
    let host = Proc::start(&["host", "--script", "cruise", "--run-seconds", "5", "--full"]);
    let invitation = host.invitation();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let local = "127.0.0.1:0".parse().unwrap();
        let attacker = Transport::bind(local).await.expect("bind");
        let pause = || tokio::time::sleep(Duration::from_millis(300));
        // Oversized length prefix.
        let connection = attacker.connect(&invitation).await.expect("connect");
        let (mut send, _recv) = connection.open_bi().await.unwrap();
        send.write_all(&[0xFF, 0xFF, 0, 0]).await.unwrap();
        pause().await;
        drop((send, connection));
        // A flood of valid pings, then datagram garbage on a fresh connection.
        let connection = attacker.connect(&invitation).await.expect("connect");
        let (mut send, _recv) = connection.open_bi().await.unwrap();
        let ping = encode(&Message::Ping { id: 1, sent_us: 1 });
        let mut burst = Vec::new();
        for _ in 0..2_000 {
            burst.extend_from_slice(&(ping.len() as u16).to_le_bytes());
            burst.extend_from_slice(&ping);
        }
        send.write_all(&burst).await.unwrap();
        for size in [1_usize, 20, 127, 128, 129, 1_000] {
            let _ = connection.send_datagram(vec![0xAB; size].into());
        }
        pause().await;
        drop((send, connection));
        // A Hello that claims somebody else's identity.
        let connection = attacker.connect(&invitation).await.expect("connect");
        let (mut send, _recv) = connection.open_bi().await.unwrap();
        let hello = encode(&Message::Hello { node: [7; 32] });
        let mut frame = (hello.len() as u16).to_le_bytes().to_vec();
        frame.extend(hello);
        send.write_all(&frame).await.unwrap();
        pause().await;
        drop((send, connection));
        attacker.close().await;
    });
    // The honest guest still gets in.
    let guest = Proc::start(&[
        "join",
        &invitation,
        "--script",
        "cruise",
        "--run-seconds",
        "5",
        "--full",
    ]);
    let (host, guest) = (host.report(WAIT), guest.report(WAIT));
    assert!(host.joined && guest.joined);
    assert!(host.ran_ticks >= 290 && guest.ran_ticks >= 290);
    assert!(host.rejected.oversized >= 1, "{:?}", host.rejected);
    assert!(host.rejected.rate_limited > 500, "{:?}", host.rejected);
    assert!(host.rejected.spoofed >= 1, "{:?}", host.rejected);
    assert!(guest.traffic.state_received >= 40);
}

#[test]
fn a_bad_invitation_is_an_error_not_a_panic() {
    let output = Command::new(BIN)
        .args(["join", "not-an-invitation", "--run-seconds", "2"])
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"event\":\"error\""), "{stdout}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
}

#[test]
fn a_bad_option_is_a_usage_error() {
    let output = Command::new(BIN)
        .args(["host", "--script", "nonsense"])
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(2));
}
