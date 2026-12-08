//! Drivers for tests that cross the interfaces by running the real binaries.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn fixtures() -> PathBuf {
    workspace().join("tests/fixtures")
}

/// Builds the interface binaries in the profile of this test and returns the
/// path of the one named `name`.
pub fn binary(name: &str) -> PathBuf {
    static BINARIES: OnceLock<BTreeMap<String, PathBuf>> = OnceLock::new();
    let binaries = BINARIES.get_or_init(|| {
        let mut build = Command::new(env!("CARGO"));
        build
            .args(["build", "--locked", "--message-format=json"])
            .args(["-p", "simctl", "-p", "mcp-server"])
            .current_dir(workspace())
            .stderr(Stdio::inherit());
        if !cfg!(debug_assertions) {
            build.arg("--release");
        }
        let output = build.output().expect("cargo build");
        assert!(output.status.success(), "building the binaries failed");
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter_map(|message| {
                let name = message["target"]["name"].as_str()?.to_string();
                let path = message["executable"].as_str()?;
                Some((name, PathBuf::from(path)))
            })
            .collect()
    });
    binaries[name].clone()
}

/// Runs `res://tests/replay.gd` inside Godot with `args` and the extra
/// environment, and returns what it wrote to the file `output`.
pub fn godot(output: &Path, args: &[&str], environment: &[(&str, &Path)]) -> String {
    let _ = std::fs::remove_file(output);
    let program = std::env::var_os("GODOT").unwrap_or_else(|| "godot".into());
    let run = Command::new(program)
        .args(["--headless", "--path"])
        .arg(workspace().join("apps/godot-project"))
        .args(["--script", "res://tests/replay.gd", "--"])
        .args(args)
        .arg(output)
        .envs(environment.iter().copied())
        .output()
        .expect("godot");
    let log = [run.stdout, run.stderr].concat();
    let log = String::from_utf8_lossy(&log);
    assert!(
        run.status.success() && !log.contains("SCRIPT ERROR"),
        "{log}"
    );
    std::fs::read_to_string(output).unwrap()
}

/// Runs `simctl` in the fixtures directory and returns its replies.
pub fn simctl(args: &[&str], requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(binary("simctl"))
        .args(args)
        .current_dir(fixtures())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let writer = std::thread::spawn(move || pipe.write_all(input.as_bytes()));
    let output = child.wait_with_output().unwrap();
    let _ = writer.join().unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// A minimal MCP client speaking newline-delimited JSON-RPC to the real server.
pub struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl Mcp {
    /// Starts the server with `args` without performing the handshake.
    pub fn start(args: &[&str]) -> Self {
        Self::start_with(args, &[])
    }

    /// Like [`Self::start`], with extra environment variables.
    pub fn start_with(args: &[&str], environment: &[(&str, &Path)]) -> Self {
        let mut child = Command::new(binary("sim-mcp-server"))
            .args(args)
            .envs(environment.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (sender, lines) = channel();
        std::thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            stdin: child.stdin.take(),
            child,
            lines,
            next_id: 0,
        }
    }

    /// A server rooted at the fixtures, after the handshake.
    pub fn connected() -> Self {
        let mut mcp = Self::start(&["--root", fixtures().to_str().unwrap()]);
        mcp.initialize();
        mcp
    }

    pub fn initialize(&mut self) -> Value {
        let params = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "integration-tests", "version": "0"},
        });
        let result = self.request("initialize", params)["result"].clone();
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        result
    }

    pub fn send_line(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
    }

    pub fn send(&mut self, message: &Value) {
        self.send_line(&message.to_string());
    }

    /// Sends a request and returns its id without waiting.
    pub fn post(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// The next message, which must be JSON-RPC: stdout carries nothing else.
    pub fn receive(&mut self) -> Value {
        let line = self
            .lines
            .recv_timeout(Duration::from_secs(120))
            .expect("the server did not answer");
        let message: Value = serde_json::from_str(&line)
            .unwrap_or_else(|error| panic!("not JSON on stdout: {error}: {line}"));
        assert_eq!(message["jsonrpc"], "2.0", "{line}");
        message
    }

    pub fn response(&mut self, id: u64) -> Value {
        loop {
            let message = self.receive();
            if message["id"] == id {
                return message;
            }
        }
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.post(method, params);
        self.response(id)
    }

    /// Calls a tool and returns its structured result, or the error code.
    pub fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let response = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        let result = &response["result"];
        assert!(result.is_object(), "{tool}: {response}");
        if result["isError"] == true {
            let text = result["content"][0]["text"].as_str().unwrap();
            let error: Value = serde_json::from_str(text).unwrap();
            Err(error["code"].as_str().unwrap().to_string())
        } else {
            Ok(result["structuredContent"].clone())
        }
    }

    pub fn tool(&mut self, tool: &str, arguments: Value) -> Value {
        self.call(tool, arguments)
            .unwrap_or_else(|code| panic!("{tool}: {code}"))
    }

    pub fn tools(&mut self) -> Vec<Value> {
        let response = self.request("tools/list", json!({}));
        response["result"]["tools"].as_array().unwrap().clone()
    }

    /// Closes stdin and returns whether the server exited successfully.
    pub fn close(mut self) -> bool {
        self.stdin = None;
        self.child.wait().unwrap().success()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
