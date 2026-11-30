//! The end of an assignment whose instance ended (`story:failed-instance-releases-placement`).
//!
//! The node agent records an instance's end itself (`weft.workloads.RecordInstanceFailed` when
//! its session opened and its place no longer runs the instance, [`Follower::resume`];
//! `weft.workloads.RecordInstanceExited` once every process of a `Never` instance exited 0). An
//! instance in `Exited` or `Failed`, the ends it records, runs nowhere on the node. Its
//! assignment still reads `Active`, and the placement decision behind it `Bound`: the decision
//! keeps its claims on the node's capacity until it is released, and every later placement on a
//! full node answered `no-capacity`.
//!
//! The specification ends an assignment once its node observed the instance stopped
//! (`ess/5-runtime/nodes.yaml`, `EndAssignment`), and releases the placement of an ended
//! assignment (`ess/components.yaml`: `r2-end-assignment-on-stopped` on
//! `InstanceObservationRecorded` of `Stopped`, then `r2-release-placement-on-end` on
//! `AssignmentEnded`). So in each pass, every instance of this node's `Active` assignments that
//! reads `Exited` or `Failed` is reported with `weft.nodes.InstanceObserved` as the NodeAgent:
//! observed `Stopped`, on the session this run opened, at now on the node's clock, with the state
//! it reads in `detail`. Its outcome is a report line ([`crate::report::Report::observed`]).
//!
//! This covers every path to such an end, the instance this run recorded and one an earlier run
//! recorded before this story (a state that holds such decisions recovers at the agent's next
//! session, without an operator's `ReleasePlacement`). An answered observation is not sent again
//! in this run: a refusal does not change by sending it again; one not answered (a transport
//! failure, a `5xx` without `committed: true`) is sent again in the next pass. A follower without
//! a session reports nothing.
//!
//! Since `story:terminal-instance-ends-assignment` the specification ends the assignment from the
//! recorded end itself (`ess/components.yaml`: `r2-end-assignment-on-failure` and
//! `r2-end-assignment-on-exit` on `InstanceFailed` and `InstanceExited`), in the request that
//! records it, so an end this agent records leaves no `Active` assignment to report here, and a
//! node that never comes back holds nothing. This report stays as the repair of a state recorded
//! before those bindings existed: the event of such an end was delivered then and is not
//! delivered again. A `Stopped` of an assignment that ended in between is refused
//! (`already-ended`) and changes nothing.

use serde_json::{json, Value};

use super::{committed, lock, Follower};
use crate::agent::NODE_AGENT;

/// The command that reports what the node observed about an instance.
const OBSERVED: &str = "weft.nodes.InstanceObserved";

/// The instance states the node agent records an end in: nothing on the node runs them.
pub(super) const ENDED: [&str; 2] = ["Exited", "Failed"];

impl Follower<'_> {
    /// Reports each instance of `ended` (an instance of this node's `Active` assignments that
    /// reads `Exited` or `Failed`, with the `assignment_id` of its assignment) observed `Stopped`,
    /// once (module docs).
    ///
    /// # Errors
    ///
    /// The report file cannot be written.
    pub(super) fn observe_stopped(&self, ended: &[Value]) -> Result<(), String> {
        let Some(session_id) = self.session_id.as_deref() else {
            return Ok(());
        };
        for instance in ended {
            let (Some(instance_id), Some(assignment_id)) = (
                instance["instance_id"].as_str(),
                instance["assignment_id"].as_str(),
            ) else {
                continue;
            };
            if lock(&self.observed).contains(assignment_id) {
                continue;
            }
            let state = instance["state"].as_str().unwrap_or_default();
            let input = json!({
                "session_id": session_id,
                "node_id": self.node_id,
                "assignment_id": assignment_id,
                "instance_id": instance_id,
                "observed": "Stopped",
                "exit_code": null,
                "detail": format!("the instance reads {state}: nothing on the node runs it"),
                "observed_at": crate::agent::now(),
            });
            let outcome = match self.client.command(OBSERVED, NODE_AGENT, json!({}), input) {
                Ok(answer) if answer.body["outcome"] == "recorded" || committed(&answer) => {
                    "recorded".to_owned()
                }
                Ok(answer) if answer.status < 500 => {
                    eprintln!(
                        "weft-agent: {OBSERVED} {instance_id} answered {}: {}",
                        answer.status, answer.body
                    );
                    answer.body["outcome"]
                        .as_str()
                        .map_or_else(|| format!("status {}", answer.status), str::to_owned)
                }
                Ok(answer) => {
                    eprintln!(
                        "weft-agent: {OBSERVED} {instance_id} answered {}, sent again in the next pass: {}",
                        answer.status, answer.body
                    );
                    continue;
                }
                Err(error) => {
                    eprintln!(
                        "weft-agent: {OBSERVED} {instance_id}, sent again in the next pass: {error}"
                    );
                    continue;
                }
            };
            lock(&self.observed).insert(assignment_id.to_owned());
            self.write(|report| report.observed(instance_id, &outcome))?;
        }
        Ok(())
    }
}
