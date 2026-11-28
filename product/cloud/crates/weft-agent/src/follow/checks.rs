//! The `ready` checks of kind `Command` of a process the agent holds (`story:slot-node-single-rules`,
//! outcome 5). Without them an instance whose process declares a `ready` check never went Ready:
//! `RecordInstanceRunning` leaves it short of Ready, and nothing on the node ran the check.
//!
//! Once a held process is seen `running`, the follower's pass starts one probe per such check on a
//! thread of its scope ([`Follower::tend`](super::Follower)): after the check's
//! `initial_delay_seconds`, every `period_seconds`, it runs the check's `command` through the
//! node's `exec` port (an exec ending after `timeout_seconds`; exit code 0 passes, any other end
//! or a refusal fails), counts equal results in a row, and records each result with
//! `weft.workloads.RecordCheckResult` as the NodeAgent (`consecutive`: the count, this one
//! included). The control host moves the instance's health by the check's thresholds (Ready at
//! the success threshold, NotReady at the failure threshold). The probe ends when its process is
//! no longer held (stopped, or handed to a new instance by a reload), checked at least every
//! [`TICK`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_client::Client;
use weft_platform::node::{Exec, Limits, Process};

use super::supervise::LONGEST;
use crate::agent::NODE_AGENT;

/// The longest a probe sleeps before it looks at its stop flag again.
const TICK: Duration = Duration::from_millis(50);

/// The command that records one result.
const RECORD: &str = "weft.workloads.RecordCheckResult";

/// One `ready` check of kind `Command` of a process (`weft.workloads.Check`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadyCommand {
    pub(super) command: Vec<String>,
    pub(super) initial_delay: Duration,
    pub(super) period: Duration,
    pub(super) timeout: Duration,
}

/// The `ready` checks of kind `Command` of the process `name` in the row `instance` of
/// `weft.workloads.Instances` (its own copy of its processes); a check without a command is left
/// out. Seconds below the contract's least (`period_seconds` and `timeout_seconds` 1) are raised
/// to it; seconds past [`LONGEST`] are not understood and take the least too.
pub(super) fn ready_commands(instance: &Value, name: &str) -> Vec<ReadyCommand> {
    let seconds = |value: &Value, least: u64| {
        let stated = value
            .as_u64()
            .filter(|seconds| *seconds <= LONGEST.as_secs());
        Duration::from_secs(stated.unwrap_or(least).max(least))
    };
    instance["processes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|process| process["name"] == name)
        .flat_map(|process| process["checks"].as_array().into_iter().flatten())
        .filter(|check| check["role"] == "Ready" && check["kind"] == "Command")
        .filter_map(|check| {
            let command: Vec<String> = check["command"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            (!command.is_empty()).then(|| ReadyCommand {
                command,
                initial_delay: seconds(&check["initial_delay_seconds"], 0),
                period: seconds(&check["period_seconds"], 1),
                timeout: seconds(&check["timeout_seconds"], 1),
            })
        })
        .collect()
}

/// What one probe runs for: the instance and process it reports on, and its stop flag.
pub(super) struct Probe {
    pub(super) instance_id: String,
    pub(super) process: String,
    pub(super) check: ReadyCommand,
    pub(super) stop: Arc<AtomicBool>,
}

/// Sleeps `length`, waking every [`TICK`]: whether the probe is to go on (its flag not set).
fn pause(stop: &AtomicBool, length: Duration) -> bool {
    let until = Instant::now() + length;
    loop {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        let now = Instant::now();
        if now >= until {
            return true;
        }
        std::thread::sleep(TICK.min(until - now));
    }
}

/// Runs `probe` on the node `node_id` until its flag is set: the check's command through `exec`,
/// each result recorded on the control host of `client` (a refusal or no answer is logged, and
/// the count goes on).
pub(super) fn run(client: &Client, node_id: &str, exec: &(dyn Exec + Sync), probe: &Probe) {
    let check = &probe.check;
    if !pause(&probe.stop, check.initial_delay) {
        return;
    }
    let mut last: Option<bool> = None;
    let mut consecutive: i64 = 0;
    loop {
        let process = Process::new(check.command.clone()).limits(Limits {
            timeout: check.timeout,
            cpu_time: check.timeout.min(Limits::default().cpu_time),
            ..Limits::default()
        });
        let passed =
            matches!(exec.run(&process, &mut |_| {}), Ok(exited) if exited.code == Some(0));
        if probe.stop.load(Ordering::SeqCst) {
            return;
        }
        consecutive = if last == Some(passed) {
            consecutive.saturating_add(1)
        } else {
            1
        };
        last = Some(passed);
        let input = json!({
            "instance_id": probe.instance_id,
            "node_id": node_id,
            "process": probe.process,
            "role": "Ready",
            "passed": passed,
            "consecutive": consecutive,
        });
        match client.command(RECORD, NODE_AGENT, json!({}), input) {
            Ok(answer) if answer.status < 300 => {}
            Ok(answer) => eprintln!(
                "weft-agent: {RECORD} {} answered {}: {}",
                probe.instance_id, answer.status, answer.body
            ),
            Err(error) => eprintln!("weft-agent: {RECORD} {}: {error}", probe.instance_id),
        }
        if !pause(&probe.stop, check.period) {
            return;
        }
    }
}
