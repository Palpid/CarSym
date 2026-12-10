//! `p2p-demo`: the headless two-node prototype.
//!
//! `host` creates a session and prints an invitation code, `join` enters one,
//! and `bench` runs both as separate processes on this machine and prints the
//! measurements. Each line of standard output is one JSON object, as in
//! `simctl`. Nothing here contacts a relay, a DNS server or any other service:
//! the nodes bind one local address and reach each other through it.
//!
//! Exit status: 0 success, 1 failure, 2 usage.

use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use clap::{Args, Parser, Subcommand};
use serde_json::{Value, json};
use sim_net::impair::Impairment;
use sim_net::node::{NodeConfig, NodeError, Role, Script, run};
use sim_net::report::{Report, compare};

#[derive(Parser)]
#[command(
    name = "p2p-demo",
    version,
    about = "Two-node P2P prototype (localhost only)"
)]
struct Arguments {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a session and wait for one guest.
    Host(NodeArgs),
    /// Join a session with the invitation code a host printed.
    Join {
        /// The invitation code.
        invitation: String,
        #[command(flatten)]
        node: NodeArgs,
    },
    /// Run a host and a guest as two processes and print what was measured.
    Bench(BenchArgs),
}

#[derive(Args, Clone)]
struct NodeArgs {
    /// Address to bind. Use a LAN address to reach another machine on the same network.
    #[arg(long, default_value = "127.0.0.1:0")]
    bind: SocketAddr,
    /// idle, cruise, circle, approach or ram.
    #[arg(long, default_value = "cruise")]
    script: String,
    /// Seconds of driving after the start tick.
    #[arg(long, default_value_t = 10.0)]
    run_seconds: f64,
    #[command(flatten)]
    link: LinkArgs,
    /// Seed of the simulated link.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Make this node's clock run fast (positive) or slow, in parts per million.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    skew_ppm: f64,
    /// Do not follow the coordinator's clock after the first exchange.
    #[arg(long)]
    no_sync: bool,
    /// Seconds the host waits for a guest.
    #[arg(long, default_value_t = 30.0)]
    join_timeout: f64,
    /// Print the full report, with the sampled trajectories.
    #[arg(long)]
    full: bool,
}

#[derive(Args, Clone, Copy)]
struct LinkArgs {
    /// Simulated one-way delay added to what this node receives, in ms.
    #[arg(long, default_value_t = 0)]
    delay_ms: u32,
    /// Simulated extra delay, uniform in 0..=jitter, in ms.
    #[arg(long, default_value_t = 0)]
    jitter_ms: u32,
    /// Simulated loss of datagrams, in [0, 1].
    #[arg(long, default_value_t = 0.0)]
    loss: f64,
}

#[derive(Args)]
struct BenchArgs {
    #[arg(long, default_value = "cruise")]
    script: String,
    #[arg(long, default_value_t = 10.0)]
    run_seconds: f64,
    #[command(flatten)]
    link: LinkArgs,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Clock skew of the guest, in parts per million.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    skew_ppm: f64,
    #[arg(long)]
    no_sync: bool,
    /// Kill the host process this many seconds after the start tick.
    #[arg(long)]
    kill_host_after: Option<f64>,
    #[arg(long)]
    full: bool,
}

fn emit(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn config(node: &NodeArgs, role: Role) -> Result<NodeConfig, String> {
    let script = Script::parse(&node.script)
        .ok_or("script must be idle, cruise, circle, approach or ram")?;
    if !(0.0..=1.0).contains(&node.link.loss)
        || !node.run_seconds.is_finite()
        || node.run_seconds <= 0.0
    {
        return Err("loss must be in [0, 1] and run-seconds positive".into());
    }
    Ok(NodeConfig {
        role,
        bind: node.bind,
        impairment: Impairment {
            delay_ms: node.link.delay_ms,
            jitter_ms: node.link.jitter_ms,
            loss: node.link.loss,
        },
        seed: node.seed,
        clock_skew_ppm: node.skew_ppm,
        sync_enabled: !node.no_sync,
        script,
        run_seconds: node.run_seconds,
        join_timeout_seconds: node.join_timeout,
        ..NodeConfig::default()
    })
}

fn report_value(report: &Report, full: bool) -> Value {
    let mut value = serde_json::to_value(report).unwrap_or(Value::Null);
    if !full && let Some(map) = value.as_object_mut() {
        map.remove("own");
        map.remove("ghost_view");
    }
    value
}

fn run_node(config: NodeConfig, full: bool) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            emit(&json!({"event": "error", "message": error.to_string()}));
            return ExitCode::from(1);
        }
    };
    let result = runtime.block_on(run(config, |invitation| {
        emit(&json!({"event": "invitation", "invitation": invitation}));
    }));
    match result {
        Ok(report) => {
            emit(&json!({"event": "report", "report": report_value(&report, full)}));
            ExitCode::SUCCESS
        }
        Err(error @ NodeError::Config(_)) => {
            emit(&json!({"event": "error", "message": error.to_string()}));
            ExitCode::from(2)
        }
        Err(error) => {
            emit(&json!({"event": "error", "message": error.to_string()}));
            ExitCode::from(1)
        }
    }
}

fn spawn_node(args: &[String]) -> std::io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

/// Reads JSON lines from a child until one with `event` shows up.
fn wait_for_event(child: &mut Child, event: &str, limit: Duration) -> Option<Value> {
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(value) = serde_json::from_str::<Value>(&line)
                && tx.send(value).is_err()
            {
                break;
            }
        }
    });
    let deadline = Instant::now() + limit;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(value) if value["event"] == event => return Some(value),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    None
}

fn bench(args: BenchArgs) -> ExitCode {
    let common = |extra: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = vec![
            "--script".into(),
            args.script.clone(),
            "--run-seconds".into(),
            args.run_seconds.to_string(),
            "--delay-ms".into(),
            args.link.delay_ms.to_string(),
            "--jitter-ms".into(),
            args.link.jitter_ms.to_string(),
            "--loss".into(),
            args.link.loss.to_string(),
            "--full".into(),
        ];
        v.extend(extra.iter().map(|s| s.to_string()));
        v
    };
    let mut host_args = vec!["host".to_string()];
    host_args.extend(common(&["--seed", &args.seed.to_string()]));
    let Ok(mut host) = spawn_node(&host_args) else {
        emit(&json!({"event": "error", "message": "cannot start the host process"}));
        return ExitCode::from(1);
    };
    let (invitation_tx, invitation_rx) = std::sync::mpsc::channel::<Value>();
    let (report_tx, report_rx) = std::sync::mpsc::channel::<Value>();
    if let Some(stdout) = host.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let _ = if value["event"] == "invitation" {
                    invitation_tx.send(value)
                } else {
                    report_tx.send(value)
                };
            }
        });
    }
    let Ok(invitation) = invitation_rx.recv_timeout(Duration::from_secs(15)) else {
        let _ = host.kill();
        emit(&json!({"event": "error", "message": "the host printed no invitation"}));
        return ExitCode::from(1);
    };
    let code = invitation["invitation"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mut join_args = vec!["join".to_string(), code];
    let mut extra = vec![
        "--seed".to_string(),
        (args.seed + 1).to_string(),
        "--skew-ppm".to_string(),
        args.skew_ppm.to_string(),
    ];
    if args.no_sync {
        extra.push("--no-sync".into());
    }
    let extra_refs: Vec<&str> = extra.iter().map(String::as_str).collect();
    join_args.extend(common(&extra_refs));
    let Ok(mut guest) = spawn_node(&join_args) else {
        let _ = host.kill();
        emit(&json!({"event": "error", "message": "cannot start the guest process"}));
        return ExitCode::from(1);
    };
    let started = Instant::now();
    let limit = Duration::from_secs_f64(args.run_seconds + 40.0);
    if let Some(after) = args.kill_host_after {
        // The start tick is two seconds after the guest joins.
        std::thread::sleep(Duration::from_secs_f64(2.0 + after + 0.5));
        let _ = host.kill();
    }
    let guest_report = wait_for_event(&mut guest, "report", limit);
    let host_report = report_rx
        .recv_timeout(
            limit
                .saturating_sub(started.elapsed())
                .max(Duration::from_secs(1)),
        )
        .ok();
    let _ = host.kill();
    let _ = host.wait();
    let _ = guest.kill();
    let _ = guest.wait();

    let parse = |value: Option<Value>| -> Option<Report> {
        serde_json::from_value(value?.get("report")?.clone()).ok()
    };
    let (host_r, guest_r) = (parse(host_report), parse(guest_report));
    let Some(guest_r) = guest_r else {
        emit(&json!({"event": "error", "message": "the guest produced no report"}));
        return ExitCode::from(1);
    };
    let comparison = host_r.as_ref().map(|h| compare(h, &guest_r));
    emit(&json!({
        "event": "bench",
        "script": args.script,
        "run_seconds": args.run_seconds,
        "delay_ms": args.link.delay_ms,
        "jitter_ms": args.link.jitter_ms,
        "loss": args.link.loss,
        "skew_ppm": args.skew_ppm,
        "sync": !args.no_sync,
        "host_killed_after_s": args.kill_host_after,
        "host": host_r.as_ref().map(|r| report_value(r, args.full)),
        "guest": report_value(&guest_r, args.full),
        "comparison": comparison,
    }));
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let arguments = match Arguments::try_parse() {
        Ok(arguments) => arguments,
        Err(error) => {
            let code = if error.use_stderr() { 2 } else { 0 };
            let _ = error.print();
            return ExitCode::from(code);
        }
    };
    match arguments.command {
        Cmd::Host(node) => match config(&node, Role::Host) {
            Ok(config) => run_node(config, node.full),
            Err(message) => {
                emit(&json!({"event": "error", "message": message}));
                ExitCode::from(2)
            }
        },
        Cmd::Join { invitation, node } => match config(&node, Role::Join { invitation }) {
            Ok(config) => run_node(config, node.full),
            Err(message) => {
                emit(&json!({"event": "error", "message": message}));
                ExitCode::from(2)
            }
        },
        Cmd::Bench(args) => bench(args),
    }
}
