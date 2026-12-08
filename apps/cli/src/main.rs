//! `simctl`: the command line of the simulator.
//!
//! It turns arguments or input lines into `sim-api` requests and prints each
//! reply as one line of JSON. Nothing is kept between invocations, so work that
//! needs several steps uses a scenario file or the `session` command.

use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand};
use serde_json::json;
use sim_api::{Api, ApiError, ErrorCode, FileAccess, Limits, Reply, Request, Response};

const EXIT_STATUS: &str = "\
Every command prints JSON, one reply per line.

Exit status: 0 success, 1 internal or input/output failure, 2 usage or malformed \
request, 3 invalid value, map or scenario, 4 not found, 5 resource limit, \
6 access denied.";

#[derive(Parser)]
#[command(
    name = "simctl",
    version,
    about = "Headless command line of the simulator",
    after_help = EXIT_STATUS
)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the implemented operations, limits and limitations.
    Capabilities,
    /// Check that this installation works, without a display or a GPU.
    Doctor,
    /// Inspect OpenDRIVE maps.
    #[command(subcommand)]
    Map(MapCommand),
    /// Run declarative scenarios.
    #[command(subcommand)]
    Scenario(ScenarioCommand),
    /// Read one JSON request per line from standard input, keeping the worlds
    /// until it closes. Each request names its operation in `op`.
    Session,
}

#[derive(Subcommand)]
enum MapCommand {
    /// Check that a map can be imported.
    Validate { file: String },
    /// Describe roads, driving lanes and spawn points.
    Info { file: String },
}

#[derive(Subcommand)]
enum ScenarioCommand {
    /// Run a scenario file and print the final state and events.
    Run {
        file: String,
        /// Pass over this many events, to page through a long run.
        #[arg(long, default_value_t = 0, value_name = "N")]
        events_from: u32,
    },
}

fn exit_status(code: ErrorCode) -> u8 {
    match code {
        ErrorCode::Internal | ErrorCode::IoError => 1,
        ErrorCode::InvalidRequest | ErrorCode::UnsupportedVersion | ErrorCode::UnknownOperation => {
            2
        }
        ErrorCode::InvalidArgument
        | ErrorCode::InvalidMap
        | ErrorCode::UnsupportedMap
        | ErrorCode::UnsupportedElevation
        | ErrorCode::InvalidSpawn
        | ErrorCode::InvalidScenario
        | ErrorCode::UnstableTimestep
        | ErrorCode::StaleInput => 3,
        ErrorCode::UnknownSession
        | ErrorCode::UnknownActor
        | ErrorCode::UnknownLane
        | ErrorCode::FileNotFound => 4,
        ErrorCode::LimitExceeded | ErrorCode::DeadlineExceeded => 5,
        ErrorCode::PathNotAllowed | ErrorCode::FileAccessDisabled => 6,
    }
}

fn status_of(reply: &Reply) -> u8 {
    reply.error.as_ref().map_or(0, |e| exit_status(e.code))
}

fn print(reply: &Reply) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, reply)?;
    stdout.write_all(b"\n")?;
    stdout.flush()
}

fn main() -> ExitCode {
    let status = match Arguments::try_parse() {
        Ok(arguments) => run(arguments.command),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            error.print().map(|()| 0)
        }
        Err(error) => {
            let message = error.to_string().trim_end().to_string();
            let error =
                ApiError::new(ErrorCode::InvalidRequest, message).with_hint("see simctl --help");
            print(&Reply::new(None, None, Err(error))).map(|()| 2)
        }
    };
    // Failing to write the reply, for instance into a closed pipe.
    ExitCode::from(status.unwrap_or(1))
}

fn run(command: Command) -> io::Result<u8> {
    let mut api = Api::new(Limits::default(), FileAccess::Unrestricted);
    let (op, arguments) = match command {
        Command::Session => return session(&mut api),
        Command::Capabilities => ("get_capabilities", json!({})),
        Command::Doctor => ("run_diagnostics", json!({})),
        Command::Map(MapCommand::Validate { file }) => {
            ("validate_map", json!({"map": {"path": file}}))
        }
        Command::Map(MapCommand::Info { file }) => ("get_map_info", json!({"map": {"path": file}})),
        Command::Scenario(ScenarioCommand::Run { file, events_from }) => (
            "run_scenario",
            json!({"scenario": {"path": file}, "events_from": events_from}),
        ),
    };
    let outcome = Request::parse(op, arguments).and_then(|request| api.execute(request));
    let unhealthy = matches!(&outcome, Ok(Response::RunDiagnostics(report)) if !report.healthy);
    let reply = Reply::new(Some(op.to_string()), None, outcome);
    print(&reply)?;
    Ok(if unhealthy { 1 } else { status_of(&reply) })
}

/// Answers requests until standard input closes. The exit status is that of
/// the first failed request.
fn session(api: &mut Api) -> io::Result<u8> {
    let max = api.limits().max_request_bytes;
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    let mut status = 0;
    loop {
        line.clear();
        // One byte beyond the limit, plus the newline.
        let read = input
            .by_ref()
            .take(max as u64 + 2)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(status);
        }
        let complete = line.pop_if(|&mut byte| byte == b'\n').is_some();
        let reply = if line.len() > max {
            if !complete {
                input.skip_until(b'\n')?;
            }
            let message = format!("the request exceeds the limit of {max} bytes");
            let error = ApiError::new(ErrorCode::LimitExceeded, message);
            Reply::new(None, None, Err(error))
        } else {
            match std::str::from_utf8(&line) {
                Ok(text) if text.trim().is_empty() => continue,
                Ok(text) => api.handle_line(text),
                Err(_) => {
                    let error = ApiError::new(ErrorCode::InvalidRequest, "the line is not UTF-8");
                    Reply::new(None, None, Err(error))
                }
            }
        };
        if status == 0 {
            status = status_of(&reply);
        }
        print(&reply)?;
    }
}
