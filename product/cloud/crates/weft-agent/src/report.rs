//! The report file of `weft-agent --report <path>`: one JSON line per event the tests read, each
//! written whole and flushed before the agent goes on. The lines:
//!
//! - the answer to `weft.inventory.ReportDevice` for each device the node observed, before the
//!   `hello`: `{"device": "<hardware id>", "outcome": "<outcome>"}` (`story:node-gpu-facts`,
//!   [`Report::device`]);
//! - the answer to each `hello`: `{"hello": "opened", "session_id": "..."}` or
//!   `{"hello": "refused", "status": <http status>}`;
//! - an instance an earlier run started that this run does not run, once its session opened:
//!   `{"instance_id": "...", "ended": "<why>", "outcome": "<outcome>"}`, what its place answered
//!   for it and what `RecordInstanceFailed` answered (`story:state-upgrade-and-restart`,
//!   [`Report::ended`]);
//! - an instance of an `Active` assignment that reads `Exited` or `Failed`, reported observed
//!   stopped: `{"instance_id": "...", "observed": "Stopped", "outcome": "<outcome>"}`, what
//!   `weft.nodes.InstanceObserved` answered (`story:failed-instance-releases-placement`,
//!   [`Report::observed`]);
//! - a start: `{"started": "<instance_id>", "pass": <n>}`, `n` the work-list pass that started
//!   it ([`Report::started`]);
//! - the end of a pass over the work list: `{"pass": <n>}`, `n` counting from 1
//!   ([`Report::pass`]);
//! - a finished process: `{"instance_id": "...", "exit_code": <code or null>, "stdout": "..."}`,
//!   its exit code (`null` when a signal ended it) and its output as text ([`Report::exited`]);
//! - a start of a process refused and not made again: `{"instance_id": "...", "refusal":
//!   "<code>"}`, the place's code or the exec port's, or the `workloads` port's for a process
//!   workload ([`Report::refused`]); an instance of an isolation level the agent holds no
//!   adapter of the `workloads` port for adds the field it is refused on,
//!   `{"instance_id": "...", "refusal": "not-served", "field": "isolation"}`
//!   (`story:node-workloads-by-isolation`, [`Report::refused_on`]); an artifact the `images`
//!   port refused for good and the control host recorded rejected writes `"refusal":
//!   "digest-mismatch"` or `"kind-not-served"` (`story:ports-node-images-local`);
//! - for a process workload run through the `workloads` port (`story:slot-node-process`), each
//!   with `"process": "<name>"`: a start that did not reach running, `"failed": "prestart"` with
//!   `step` and `exit_code` or `"failed": "command"` with `reason` ([`Report::process_failed`]);
//!   an exit, `exit_code` (`null` for a signal) and `kept_down` ([`Report::process_exited`]); a
//!   restart, `"restarted": <n>` ([`Report::process_restarted`]); a stop, `"stopped":
//!   "within-grace" | "killed" | "not-running"` ([`Report::process_stopped`]). A host directory that
//!   failed its check before the start (`story:slot-node-host-paths`): `"refusal": "host-path"` with
//!   `path` and `reason` ([`Report::host_path_refused`]).
//! - the ports a running process workload plans, as the node observed them
//!   (`story:slot-node-network`): `{"instance_id": "...", "ports": [{"name", "outcome",
//!   "address"}]}` ([`Report::ports_observed`]).

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use serde_json::{json, Value};
use weft_platform::node::{Exited, HostPathError, ProcessExit, StartFailure, StopEnd};

/// An open report file, appended to.
#[derive(Debug)]
pub struct Report {
    file: File,
}

impl Report {
    /// Opens the report file at `path` for appending, creating it when absent.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            file: OpenOptions::new().create(true).append(true).open(path)?,
        })
    }

    /// Writes `line` as one line.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn line(&mut self, line: &Value) -> io::Result<()> {
        let mut text = line.to_string();
        text.push('\n');
        self.file.write_all(text.as_bytes())?;
        self.file.flush()
    }

    /// `weft.inventory.ReportDevice` of the device `hardware_id` answered `outcome` (or
    /// `status <code>` for an answer without one; `story:node-gpu-facts`).
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn device(&mut self, hardware_id: &str, outcome: &str) -> io::Result<()> {
        self.line(&json!({"device": hardware_id, "outcome": outcome}))
    }

    /// The agent started the processes of `instance_id` in pass `pass`.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn started(&mut self, instance_id: &str, pass: u64) -> io::Result<()> {
        self.line(&json!({"started": instance_id, "pass": pass}))
    }

    /// The agent finished pass `pass` over its work list.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn pass(&mut self, pass: u64) -> io::Result<()> {
        self.line(&json!({"pass": pass}))
    }

    /// A process of `instance_id` ended as `exited`.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn exited(&mut self, instance_id: &str, exited: &Exited) -> io::Result<()> {
        self.line(&json!({
            "instance_id": instance_id,
            "exit_code": exited.code,
            "stdout": String::from_utf8_lossy(&exited.stdout),
        }))
    }

    /// `instance_id`, which an earlier run of the agent started, is not run by this one: its
    /// place answered `why` for it when the session opened, and `outcome` is what
    /// `RecordInstanceFailed` answered ([`crate::follow::Follower::resume`]).
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn ended(&mut self, instance_id: &str, why: &str, outcome: &str) -> io::Result<()> {
        self.line(&json!({"instance_id": instance_id, "ended": why, "outcome": outcome}))
    }

    /// `instance_id`, which reads `Exited` or `Failed` on an `Active` assignment of this node, was
    /// reported observed `Stopped`, and `outcome` is what `weft.nodes.InstanceObserved` answered
    /// (`story:failed-instance-releases-placement`, `crate::follow`).
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn observed(&mut self, instance_id: &str, outcome: &str) -> io::Result<()> {
        self.line(&json!({"instance_id": instance_id, "observed": "Stopped", "outcome": outcome}))
    }

    /// The exec port refused a start of a process of `instance_id` with `code`, and the agent
    /// does not start it again.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn refused(&mut self, instance_id: &str, code: &str) -> io::Result<()> {
        self.line(&json!({"instance_id": instance_id, "refusal": code}))
    }

    /// As [`Report::refused`], with the field the refusal names: `field` beside `refusal`. The
    /// agent writes it for an instance of an isolation level it holds no adapter of the
    /// `workloads` port for, `not-served` on the field `isolation`
    /// (`story:node-workloads-by-isolation`); every other refusal line keeps its two members.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn refused_on(&mut self, instance_id: &str, code: &str, field: &str) -> io::Result<()> {
        self.line(&json!({"instance_id": instance_id, "refusal": code, "field": field}))
    }

    /// `process` of `instance_id` was not started: its host directory failed its check, as
    /// `error` names it (`story:slot-node-host-paths`).
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn host_path_refused(
        &mut self,
        instance_id: &str,
        process: &str,
        error: &HostPathError,
    ) -> io::Result<()> {
        self.line(&json!({
            "instance_id": instance_id,
            "process": process,
            "refusal": "host-path",
            "path": error.path.to_string_lossy(),
            "reason": error.reason,
        }))
    }

    /// The ports `instance_id` plans, as its node observed them (`story:slot-node-network`), each
    /// with its name, its outcome and its address or path.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn ports_observed(&mut self, instance_id: &str, ports: &[Value]) -> io::Result<()> {
        self.line(&json!({"instance_id": instance_id, "ports": ports}))
    }

    /// The start of `process` of `instance_id` through the `workloads` port did not reach
    /// `running`: a prestart step ended other than with code 0, or the command did not start.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn process_failed(
        &mut self,
        instance_id: &str,
        process: &str,
        failure: &StartFailure,
    ) -> io::Result<()> {
        self.line(&match failure {
            StartFailure::Prestart { step, exit } => json!({
                "instance_id": instance_id,
                "process": process,
                "failed": "prestart",
                "step": step,
                "exit_code": code(*exit),
            }),
            StartFailure::Command { reason } => json!({
                "instance_id": instance_id,
                "process": process,
                "failed": "command",
                "reason": reason,
            }),
        })
    }

    /// `process` of `instance_id` ended on its own with `exit`; `kept_down`: it is not started
    /// again (the restart policy, or a code in `keep_down_on_exit`).
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn process_exited(
        &mut self,
        instance_id: &str,
        process: &str,
        exit: ProcessExit,
        kept_down: bool,
    ) -> io::Result<()> {
        self.line(&json!({
            "instance_id": instance_id,
            "process": process,
            "exit_code": code(exit),
            "kept_down": kept_down,
        }))
    }

    /// The agent started `process` of `instance_id` again, its `restarts`-th restart.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn process_restarted(
        &mut self,
        instance_id: &str,
        process: &str,
        restarts: u32,
    ) -> io::Result<()> {
        self.line(&json!({"instance_id": instance_id, "process": process, "restarted": restarts}))
    }

    /// The running `process` of the instance `from` was sent `signal` for a new version of its
    /// workload, and now runs for `instance_id`; nothing was started
    /// (`story:slot-node-single-rules`).
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn process_reloaded(
        &mut self,
        instance_id: &str,
        process: &str,
        signal: &str,
        from: &str,
    ) -> io::Result<()> {
        self.line(&json!({
            "instance_id": instance_id,
            "process": process,
            "reloaded": signal,
            "from": from,
        }))
    }

    /// `process` of `instance_id` was not started: its environment files could not be read, as
    /// `error` names the file (`story:slot-node-single-rules`); a start that fails as a failed
    /// prestart step does.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn environment_file_failed(
        &mut self,
        instance_id: &str,
        process: &str,
        error: &crate::env_files::EnvFileError,
    ) -> io::Result<()> {
        self.line(&json!({
            "instance_id": instance_id,
            "process": process,
            "failed": "environment-file",
            "path": error.path.to_string_lossy(),
            "reason": error.reason,
        }))
    }

    /// The node's records (`weft.node`) refused `record` (`StartProcess`, `RestartProcess`,
    /// `StopProcess`) of `process` of `instance_id`, or could not be reached, as `refusal` says;
    /// the process runs either way.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn record_refused(
        &mut self,
        instance_id: &str,
        process: &str,
        record: &str,
        refusal: &str,
    ) -> io::Result<()> {
        self.line(&json!({
            "instance_id": instance_id,
            "process": process,
            "record": record,
            "refused": refusal,
        }))
    }

    /// The agent stopped `process` of `instance_id`, which ended as `end` says.
    ///
    /// # Errors
    ///
    /// What the file system refuses.
    pub fn process_stopped(
        &mut self,
        instance_id: &str,
        process: &str,
        end: Option<StopEnd>,
    ) -> io::Result<()> {
        let end = end.map(|end| match end {
            StopEnd::WithinGrace => "within-grace",
            StopEnd::Killed(_) => "killed",
            StopEnd::NotRunning => "not-running",
        });
        self.line(&json!({"instance_id": instance_id, "process": process, "stopped": end}))
    }
}

/// The exit code of `exit`; `None` when a signal ended the process.
fn code(exit: ProcessExit) -> Option<u8> {
    match exit {
        ProcessExit::Code(code) => Some(code),
        ProcessExit::Signal => None,
    }
}
