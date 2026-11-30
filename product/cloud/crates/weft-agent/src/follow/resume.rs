//! What the node agent reports once its session opened (`story:state-upgrade-and-restart`): the
//! instances an earlier run of the agent started that this run does not run.
//!
//! `protocols/node-channel.yaml` has a welcomed node report what it observed first
//! (`session-welcomed`, `resume-report`), and the specification makes the node agent the one
//! source of an instance's end (`ess/5-runtime/nodes.yaml`, § 14 line 607: it calls
//! `RecordInstanceExited` and `RecordInstanceFailed` itself). A run of the agent holds only what it
//! started: after a restart of the node's place (the substrate daemon ended, and every process
//! with it) the instances of the node read `Running` and nothing runs them, so a later apply
//! counted them as running and started nothing.
//!
//! [`Follower::resume`] reads, before the first pass, the `Starting`, `Running` and `Paused`
//! instances of this node's `Active` assignments and asks the place about each:
//!
//! - an instance whose processes the `workloads` port runs (a process workload, an image workload,
//!   a `Service` replica): [`Workloads::observe`] of each process's key, through the adapter of
//!   the instance's isolation level (`story:node-workloads-by-isolation`; without one, `not-held`).
//!   A key the place holds no workload under is `unknown-workload`, a workload that does not run (`exited`, `failed`, `stopped`,
//!   `unknown`) is `workload-<state>`; one that runs (`starting`, `running`, `restarting`) leaves
//!   the instance as it is, and so does a place that does not answer (nothing is reported that
//!   was not observed);
//! - any other instance with a process ran through the `exec` port, whose run answers once the
//!   process ended and only to the run that started it: no later run holds it (`not-held`);
//! - an instance with no process is left as it is: there is nothing a place could have lost.
//!
//! Each instance not run is sent `weft.workloads.RecordInstanceFailed` as the NodeAgent, exit code
//! none, with what the place answered in its reason, and written to the report file
//! ([`crate::report::Report::ended`]). The instance leaves `Running` (`failed`, or `failed-restart`
//! when its restart policy restarts it). Its assignment ends in the first pass after
//! (`super::stopped`: the instance is reported observed `Stopped`, and the control host ends the
//! assignment and releases its placement, `story:failed-instance-releases-placement`). A read or
//! a command that is not answered is said on standard error and the run goes on.

use serde_json::{json, Value};
use weft_platform::node::{WorkloadError, WorkloadKey, WorkloadState, Workloads};

use super::{committed, process_rows, rows, supervise, Follower, INSTANCES, WORK_LIST};
use crate::agent::NODE_AGENT;

/// The command that records an instance failed.
const FAILED: &str = "weft.workloads.RecordInstanceFailed";

impl Follower<'_> {
    /// Once, when the session opened and before the first pass: each instance of this node that
    /// an earlier run started and this run does not run is recorded failed (module docs).
    ///
    /// # Errors
    ///
    /// The report file cannot be written.
    pub fn resume(&self) -> Result<(), String> {
        let held = match self.held_before() {
            Ok(held) => held,
            Err(error) => {
                eprintln!("weft-agent: resume: {error}");
                return Ok(());
            }
        };
        if held.is_empty() {
            return Ok(());
        }
        let runs = match self.runs() {
            Ok(runs) => runs,
            Err(error) => {
                eprintln!("weft-agent: resume: {error}");
                return Ok(());
            }
        };
        for instance in held {
            let Some(instance_id) = instance["instance_id"].as_str() else {
                continue;
            };
            let run = runs.get(instance_id).cloned().unwrap_or(Value::Null);
            let Some(why) = self.not_run(&instance, &run) else {
                continue;
            };
            let outcome = self.record_failed(instance_id, &why);
            self.write(|report| report.ended(instance_id, &why, &outcome))?;
        }
        Ok(())
    }

    /// The `Starting`, `Running` and `Paused` instances of this node's `Active` assignments, each
    /// with the `assignment_id` of its assignment.
    fn held_before(&self) -> Result<Vec<Value>, String> {
        let assigned = rows(
            self.client
                .view(WORK_LIST, &[("node_id", self.node_id)])
                .map_err(|error| format!("{WORK_LIST}: {error}"))?,
            WORK_LIST,
        )?;
        let active: Vec<(Value, Value)> = assigned
            .into_iter()
            .filter(|row| row["state"] == "Active" && row["node_id"] == self.node_id)
            .map(|row| (row["instance_id"].clone(), row["assignment_id"].clone()))
            .collect();
        if active.is_empty() {
            return Ok(Vec::new());
        }
        let instances = rows(
            self.client
                .view(INSTANCES, &[])
                .map_err(|error| format!("{INSTANCES}: {error}"))?,
            INSTANCES,
        )?;
        Ok(instances
            .into_iter()
            .filter(|row| {
                matches!(
                    row["state"].as_str(),
                    Some("Starting" | "Running" | "Paused")
                )
            })
            .filter_map(|mut row| {
                let (_, assignment_id) = active.iter().find(|(id, _)| *id == row["instance_id"])?;
                row["assignment_id"] = assignment_id.clone();
                Some(row)
            })
            .collect())
    }

    /// Why this run does not run `instance` (whose workload runs as `run`), or `None` when it may
    /// run or the place could not tell.
    fn not_run(&self, instance: &Value, run: &Value) -> Option<String> {
        let processes = process_rows(instance);
        if processes.is_empty() {
            return None;
        }
        let through_workloads =
            supervise::is_process(run) || super::is_image(run) || !instance["service_id"].is_null();
        // story:node-workloads-by-isolation: the adapter of its level, the one that started it.
        let Some(workloads) = self
            .adapter(super::level_of(instance))
            .filter(|_| through_workloads)
        else {
            return Some("not-held".to_owned());
        };
        let assignment = instance["assignment_id"].as_str().unwrap_or_default();
        for process in processes {
            let key = WorkloadKey::new(assignment, process["name"].as_str().unwrap_or_default());
            if let Some(why) = observed_not_running(workloads, &key)? {
                return Some(why);
            }
        }
        None
    }

    /// Sends `RecordInstanceFailed` for `instance_id` with `why` in its reason: the outcome it
    /// answered, `committed` for a `501` that took effect, or `no-answer`.
    fn record_failed(&self, instance_id: &str, why: &str) -> String {
        let input = json!({
            "instance_id": instance_id,
            "node_id": self.node_id,
            "exit_code": null,
            "reason": format!("not run by its node since the node agent restarted ({why})"),
        });
        match self.client.command(FAILED, NODE_AGENT, json!({}), input) {
            Ok(answer) => {
                let outcome = answer.body["outcome"].as_str().map(str::to_owned);
                if committed(&answer) {
                    return outcome.unwrap_or_else(|| "committed".to_owned());
                }
                let outcome = outcome.unwrap_or_else(|| format!("status {}", answer.status));
                if !matches!(outcome.as_str(), "failed" | "failed-restart") {
                    eprintln!(
                        "weft-agent: resume: {FAILED} {instance_id} answered {}: {}",
                        answer.status, answer.body
                    );
                }
                outcome
            }
            Err(error) => {
                eprintln!("weft-agent: resume: {FAILED} {instance_id}: {error}");
                "no-answer".to_owned()
            }
        }
    }
}

/// What the place answers for `key`: `Some(Some(why))` when it does not run it, `Some(None)` when
/// it does, `None` when it did not answer.
fn observed_not_running(
    workloads: &(dyn Workloads + Sync),
    key: &WorkloadKey,
) -> Option<Option<String>> {
    match workloads.observe(key) {
        Ok(observation) => match observation.state {
            WorkloadState::Starting | WorkloadState::Running | WorkloadState::Restarting => {
                Some(None)
            }
            state => Some(Some(format!("workload-{state:?}").to_lowercase())),
        },
        Err(WorkloadError::UnknownWorkload(_)) => Some(Some("unknown-workload".to_owned())),
        Err(error) => {
            eprintln!("weft-agent: resume: the place did not answer for {key}: {error}");
            None
        }
    }
}
