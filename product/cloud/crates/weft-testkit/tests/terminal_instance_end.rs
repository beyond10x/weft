//! An instance that fails or exits ends its assignment without its node, so its placement is
//! released (`story:terminal-instance-ends-assignment`).
//!
//! `story:failed-instance-releases-placement` released a placement only through the node's
//! `weft.nodes.InstanceObserved` of `Stopped`: a node that recorded an instance's end and never
//! came back kept the decision `Bound`. The specification now ends the instance's `Active`
//! assignment from `weft.workloads.InstanceFailed` and `InstanceExited` themselves
//! (`ess/components.yaml`: `r2-end-assignment-on-failure`, `r2-end-assignment-on-exit` ->
//! `weft.nodes.EndInstanceAssignment`), and a `Stopped` of an assignment that already ended is
//! refused (`InstanceObserved`, `already-ended`).
//!
//! The harness is the one of `failed_instance_release`: one node of 1 cpu, a part that claims
//! 1 cpu. The node leaves with the restart of the control host: the first run's agent dials the
//! old address and reaches nothing, and no agent runs afterwards, so the node agent's repair
//! (`weft-agent` `follow/stopped.rs`) cannot end the assignment. Its session stays `Open` in the
//! records (no heartbeat timeout passes within a test), so the next instance is still placed on
//! it.

use serde_json::{json, Value};
use weft_client::{Client, Expect};
use weft_impl::context::timestamp;
use weft_testkit::steps::NODE_AGENT;
use weft_testkit::TempDir;

use crate::failed_instance_release::{decisions_of, holds_node, outcome, HOLDING};
use crate::host_paths::{workload_of, World};
use crate::substrate_restart::{state_of, wait, FirstRun};

/// The first run with its instance `Running`, after the control host restarted: the node's agent
/// reaches it no more.
struct Gone {
    _dir: TempDir,
    w: World,
    node_id: String,
    bytes: Vec<u8>,
    workload: String,
    instance: String,
}

impl Gone {
    fn start() -> Self {
        let FirstRun {
            dir,
            world,
            node,
            bytes,
            workload,
            instance,
            ..
        } = FirstRun::start(1);
        Self {
            _dir: dir,
            w: world.restart_with(&[]),
            node_id: node.node_id,
            bytes,
            workload,
            instance,
        }
    }

    fn client(&self) -> &Client {
        &self.w.client
    }

    /// Records the end `command` (`RecordInstanceFailed` or `RecordInstanceExited`) of the
    /// instance as its node's agent, with `input` beside the instance and the node.
    fn record_end(&self, command: &str, mut input: Value) {
        input["instance_id"] = json!(self.instance);
        input["node_id"] = json!(self.node_id);
        let answer = self
            .client()
            .command(command, NODE_AGENT, json!({}), input)
            .expect("the control host answers");
        // As the node agent takes it: `501` with `committed: true` took effect (a generated
        // binding of its event reached a command whose behaviour owes that case).
        assert!(
            (200..300).contains(&answer.status)
                || (answer.status == 501 && answer.body["committed"] == true),
            "{command}: {} {}",
            answer.status,
            answer.body
        );
    }

    /// Waits until no decision of the instance holds the node.
    fn released(&self, end: &str) {
        wait(
            &format!("a decision of the instance recorded {end} still holds the node it left"),
            || format!("{:?}", decisions_of(self.client(), &self.instance)),
            || (!holds_node(self.client(), &self.instance)).then_some(()),
        );
    }

    /// The assignments of the instance (`weft.nodes.AssignmentsOfInstance`).
    fn assignments(&self) -> Vec<Value> {
        rows(
            self.client(),
            "weft.nodes.AssignmentsOfInstance",
            &[("instance_id", &self.instance)],
        )
    }

    /// The release with the node gone, then the next instance of the part placed on the node.
    fn released_and_next_placed(&self, end: &str) {
        self.released(end);
        let assignments = self.assignments();
        assert!(
            !assignments.is_empty() && assignments.iter().all(|row| row["state"] == "Ended"),
            "{assignments:?}"
        );

        let again = self.w.process.apply(self.client(), &self.bytes);
        assert_eq!(again.status, 202, "{}", again.body);
        let second = workload_of(&again.body, "daemon");
        let placed = wait(
            "no next instance of the part is placed on the node",
            || format!("{:?}", self.w.instances_of(&second)),
            || {
                self.w
                    .instances_of(&second)
                    .iter()
                    .filter_map(|row| row["instance_id"].as_str().map(str::to_owned))
                    .filter(|instance| *instance != self.instance)
                    .find(|instance| {
                        decisions_of(self.client(), instance).iter().any(|row| {
                            row["node_id"] == json!(self.node_id)
                                && HOLDING.iter().any(|state| row["state"] == *state)
                        })
                    })
            },
        );
        assert_ne!(placed, self.instance);
    }
}

/// The rows of view `view` for `params`.
fn rows(client: &Client, view: &str, params: &[(&str, &str)]) -> Vec<Value> {
    client.view(view, params).ok_body(200)["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The input of `RecordInstanceFailed` beside the instance and the node.
fn failed() -> Value {
    json!({"exit_code": null, "reason": "the node's place lost the instance"})
}

/// Acceptance 1: the node records the instance `Failed` and leaves. No decision of the instance
/// holds the node, its assignment reads `Ended`, and the next instance of the part, with the same
/// claims, is placed on the node.
#[test]
fn an_instance_recorded_failed_by_a_node_that_left_frees_the_node_for_the_next() {
    let gone = Gone::start();
    gone.record_end("weft.workloads.RecordInstanceFailed", failed());
    assert_eq!(
        state_of(&gone.w, &gone.workload, &gone.instance),
        json!("Failed")
    );
    gone.released_and_next_placed("Failed");
}

/// Outcome 1 for an exit: the node records the instance `Exited` and leaves; the same release.
#[test]
fn an_instance_recorded_exited_by_a_node_that_left_frees_the_node_for_the_next() {
    let gone = Gone::start();
    gone.record_end(
        "weft.workloads.RecordInstanceExited",
        json!({"exit_code": 0}),
    );
    assert_eq!(
        state_of(&gone.w, &gone.workload, &gone.instance),
        json!("Exited")
    );
    gone.released_and_next_placed("Exited");
}

/// Acceptance 2: after the release, the node's observation of the instance `Stopped` is refused
/// as already ended (`already-ended`) and changes nothing: no observation is recorded, and the
/// assignment and the decision stay as they were. An observation of another state of the same
/// assignment is still recorded (`ess/5-runtime/nodes.yaml`, `InstanceObservation`).
#[test]
fn a_stopped_observation_after_the_release_is_refused_as_already_ended() {
    let gone = Gone::start();
    gone.record_end("weft.workloads.RecordInstanceFailed", failed());
    gone.released("Failed");
    let assignments = gone.assignments();
    let [assignment] = assignments.as_slice() else {
        panic!("not one assignment of the instance: {assignments:?}");
    };
    let session = rows(
        gone.client(),
        "weft.nodes.NodeSessionsOfNode",
        &[("node_id", &gone.node_id)],
    )
    .into_iter()
    .find(|row| row["state"] == "Open")
    .expect("the node's session is still open in the records");
    let observations = || {
        rows(
            gone.client(),
            "weft.nodes.InstanceObservations",
            &[("instance_id", &gone.instance)],
        )
    };
    let observed = |state: &str| {
        outcome(
            gone.client(),
            "weft.nodes.InstanceObserved",
            NODE_AGENT,
            json!({
                "session_id": session["session_id"],
                "node_id": gone.node_id,
                "assignment_id": assignment["assignment_id"],
                "instance_id": gone.instance,
                "observed": state,
                "exit_code": null,
                "detail": null,
                "observed_at": timestamp(time::OffsetDateTime::now_utc()).0,
            }),
        )
    };
    let observations_before = observations();
    let decisions_before = decisions_of(gone.client(), &gone.instance);

    assert_eq!(observed("Stopped"), "already-ended");
    assert_eq!(observations(), observations_before);
    assert_eq!(gone.assignments(), assignments);
    assert_eq!(
        decisions_of(gone.client(), &gone.instance),
        decisions_before
    );

    assert_eq!(observed("Failed"), "recorded");
    assert_eq!(observations().len(), observations_before.len() + 1);
    assert_eq!(gone.assignments(), assignments);
    assert_eq!(
        decisions_of(gone.client(), &gone.instance),
        decisions_before
    );
}
