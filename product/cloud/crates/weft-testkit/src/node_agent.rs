//! `weft-agent` as a child process beside a [`crate::ControlHost`]: started with the control
//! host's address, a node id and its join token, the substrate socket of the test run and a
//! report file in a temporary directory of its own; stopped on drop.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::{profile_dir, ControlHost, TempDir};

/// The variable that names the substrate-daemon socket of the test run (root
/// `.cargo/config.toml`, `tools/test-setup.d/20-substrate.sh`).
pub const SOCKET_VARIABLE: &str = "WEFT_SUBSTRATE_SOCKET";

/// The `weft-agent` binary of the test build: `WEFT_AGENT` when set, else `weft-agent` in the
/// test binary's profile directory, which a workspace test build makes (`weft-agent` has
/// integration tests, so cargo builds its binaries).
pub fn node_agent_binary() -> PathBuf {
    if let Some(path) = std::env::var_os("WEFT_AGENT") {
        return PathBuf::from(path);
    }
    let path = profile_dir().join("weft-agent");
    assert!(
        path.is_file(),
        "no node agent binary at {}: build the workspace tests first (cargo nextest run --workspace --no-run)",
        path.display()
    );
    path
}

/// The substrate-daemon socket of the test run: the target of the link the variable names. The
/// setup hook binds the socket under a short directory outside the checkout, since a Unix socket
/// path holds at most 107 bytes; a path that does not resolve is passed on as it is.
pub fn substrate_socket() -> PathBuf {
    let path = std::env::var_os(SOCKET_VARIABLE).unwrap_or_else(|| {
        panic!("{SOCKET_VARIABLE} is unset: the setup hook tools/test-setup.d/20-substrate.sh starts the daemon")
    });
    let path = PathBuf::from(path);
    std::fs::canonicalize(&path).unwrap_or(path)
}

/// The time between two passes of every `weft-agent` of the tests, in milliseconds
/// (`weft_agent::agent::PASS_VARIABLE`; the product's is 500): a step that waits on the agent's
/// pass waits half a pass on average, as one on the control host's tick does
/// ([`crate::TICK_MS`]).
pub const PASS_MS: u64 = crate::TICK_MS;

/// The redial delay of every `weft-agent` of the tests, in milliseconds
/// (`weft_agent::agent::REDIAL_VARIABLE`; the product's is the protocol model's 3000).
pub const REDIAL_MS: u64 = 300;

/// The variable that gives a test build of `weft-agent` its pass, [`PASS_MS`]; the same name as
/// `weft_agent::agent::PASS_VARIABLE` (the case
/// `join_adversary::the_test_timers_replace_the_pass_and_the_redial_delay_only_when_named` of
/// weft-agent holds the two together).
pub const PASS_VARIABLE: &str = "WEFT_AGENT_TEST_PASS_MS";

/// The variable that gives a test build of `weft-agent` its redial delay, [`REDIAL_MS`]; the same
/// name as `weft_agent::agent::REDIAL_VARIABLE`.
pub const REDIAL_VARIABLE: &str = "WEFT_AGENT_TEST_REDIAL_MS";

/// A running `weft-agent`.
#[derive(Debug)]
pub struct NodeAgent {
    child: Child,
    report: PathBuf,
    _dir: TempDir,
}

impl NodeAgent {
    /// Starts `weft-agent` for the node `node_id` with `join_token`, dialing `host`.
    pub fn start(host: &ControlHost, node_id: &str, join_token: &str) -> Self {
        Self::start_at(host.address(), node_id, join_token)
    }

    /// Starts `weft-agent` for the node `node_id` with `join_token`, dialing the control host
    /// (or a stand-in of a test) at `control`.
    pub fn start_at(control: SocketAddr, node_id: &str, join_token: &str) -> Self {
        let dir = TempDir::new();
        let report = dir.path().join("report.jsonl");
        let binary = node_agent_binary();
        let child = Command::new(&binary)
            .arg("--control")
            .arg(format!("http://{control}"))
            .arg("--node-id")
            .arg(node_id)
            .arg("--join-token")
            .arg(join_token)
            .arg("--substrate")
            .arg(substrate_socket())
            .arg("--report")
            .arg(&report)
            .env(PASS_VARIABLE, PASS_MS.to_string())
            .env(REDIAL_VARIABLE, REDIAL_MS.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap_or_else(|error| panic!("cannot start {}: {error}", binary.display()));
        Self {
            child,
            report,
            _dir: dir,
        }
    }

    /// The lines of the report file so far, each a JSON value; a line still being written is
    /// left out.
    pub fn report(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(&self.report).unwrap_or_default();
        let complete = text.rfind('\n').map_or("", |end| &text[..end]);
        complete
            .lines()
            .map(|line| {
                serde_json::from_str(line)
                    .unwrap_or_else(|error| panic!("not a report line ({error}): {line}"))
            })
            .collect()
    }

    /// Waits until the report lines satisfy `done`, at most `limit`: the lines then. Panics when
    /// the limit passes or the agent ends first.
    pub fn wait_for(&mut self, limit: Duration, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let start = Instant::now();
        loop {
            let lines = self.report();
            if done(&lines) {
                return lines;
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                // The last line may have been written between the read and the exit.
                let lines = self.report();
                if done(&lines) {
                    return lines;
                }
                panic!("weft-agent ended ({status}) before its report was complete: {lines:?}");
            }
            assert!(
                start.elapsed() < limit,
                "weft-agent's report is not complete after {limit:?}: {lines:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits until the agent ends, at most `limit`: its exit status. Panics when the limit passes.
    pub fn wait_exit(&mut self, limit: Duration) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().expect("the agent's status reads") {
                return status;
            }
            assert!(
                start.elapsed() < limit,
                "weft-agent still runs after {limit:?}: {:?}",
                self.report()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for NodeAgent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
