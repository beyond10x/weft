//! An instance that fails or ends unknown releases its placement, so the node's capacity comes
//! back (`story:failed-instance-releases-placement`).
//!
//! Found on a local weft: after a restart of the control host and its node, the node agent
//! recorded the instances it no longer ran `Failed` (`ended: unknown-workload`), and their
//! placement decisions stayed `Bound`, holding the node's capacity: every later
//! `weft.scheduling.PlaceInstance` on the node answered `no-capacity`. The specification releases
//! a placement on `weft.nodes.AssignmentEnded` (`ess/components.yaml`,
//! `r2-release-placement-on-end`), which follows the node's observation of the instance
//! `Stopped` (`weft.nodes.InstanceObserved`, `r2-end-assignment-on-stopped`).
//!
//! The node of these tests reports 1 cpu, and the part claims 1 cpu: a second instance is placed
//! on it only once the first one's decision no longer holds the node. The harness is the one of
//! `substrate_restart`: the control host's controller loop places, the node agent runs in this
//! test process with the in-memory `workloads` stub of weft-platform as its place.

use serde_json::{json, Value};
use weft_client::{Client, Expect};
use weft_impl::behaviour::{AssignmentStorage, PlacementDecisionStorage};
use weft_impl::context::{mint, timestamp};
use weft_impl::Row;
use weft_platform::local::stub::StubWorkloads;
use weft_testkit::steps::NODE_AGENT;
use weft_testkit::ControlHost;
use weft_types::nodes::{
    AssignmentData, AssignmentSnapshot, AssignmentState, DesiredState, NodeSessionData,
    NodeSessionSnapshot, NodeSessionState,
};
use weft_types::primitives::Uuid;
use weft_types::scheduling::PlacementDecisionState;
use weft_types::shared::{
    AssignmentId, InstanceId, IsolationLevel, NodeId, NodeSessionId, PlacementDecisionId,
};

use crate::host_paths::lines;
use crate::substrate_restart::{agent, running, state_of, wait, FirstRun};

/// The states of a decision that holds its node (`weft.scheduling.PlaceInstance`, `no-capacity`).
pub(crate) const HOLDING: [&str; 3] = ["Reserved", "Bound", "Evicting"];

/// The rows of `weft.scheduling.PlacementDecisions` of `instance_id`.
pub(crate) fn decisions_of(client: &Client, instance_id: &str) -> Vec<Value> {
    client
        .view("weft.scheduling.PlacementDecisions", &[])
        .ok_body(200)["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| row["instance_id"] == json!(instance_id))
        .collect()
}

/// Whether a decision of `instance_id` holds its node.
pub(crate) fn holds_node(client: &Client, instance_id: &str) -> bool {
    decisions_of(client, instance_id)
        .iter()
        .any(|row| HOLDING.iter().any(|state| row["state"] == *state))
}

/// Acceptance 1: the part's instance runs on the node; the node's place and the control host
/// restart, and the agent's next run records the instance `Failed` (`unknown-workload`: the new
/// place holds no workload under its key). Its decision then holds the node no longer, and the
/// same apply places a second instance of the part, with the same claims, on the same node.
#[test]
fn an_instance_ended_unknown_workload_leaves_no_bound_decision_and_its_node_takes_the_next() {
    let first = FirstRun::start(1);
    let w = first.world.restart_with(&[]);
    let place: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = first.dir.path().join("second.jsonl");
    agent(&w, &first.node, first.node_facts, place, &report);
    wait(
        "the agent's next run did not end the instance unknown-workload",
        || format!("{:?}", lines(&report)),
        || {
            lines(&report)
                .iter()
                .any(|line| {
                    line["instance_id"] == json!(first.instance)
                        && line["ended"] == "unknown-workload"
                })
                .then_some(())
        },
    );
    assert_eq!(
        state_of(&w, &first.workload, &first.instance),
        json!("Failed")
    );
    wait(
        "a decision of the instance ended unknown-workload still holds the node",
        || format!("{:?}", decisions_of(&w.client, &first.instance)),
        || (!holds_node(&w.client, &first.instance)).then_some(()),
    );

    let again = w.process.apply(&w.client, &first.bytes);
    assert_eq!(again.status, 202, "{}", again.body);
    let second = crate::host_paths::workload_of(&again.body, "daemon");
    let placed = wait(
        "no second instance of the part runs on the node",
        || format!("{:?} {:?}", w.instances_of(&second), place.events()),
        || running(&w, &second, &first.node.node_id),
    );
    assert_ne!(placed, first.instance);
}

/// Puts the state of `instance_id` back to what it was before
/// `story:terminal-instance-ends-assignment` ended an assignment from the recorded end: each of
/// its `Ended` assignments `Active` again, each of its `Released` decisions `Bound` again. The
/// control host is stopped for the write; the caller restarts it.
fn as_before_the_end_bindings(host: &mut ControlHost, instance_id: &str) {
    host.stop();
    let mut ports = weft_impl::Ports::open(&host.state_path()).expect("the state file opens");
    for mut assignment in AssignmentStorage::list(&ports) {
        if assignment.data.instance_id.0 .0 == instance_id
            && assignment.state == AssignmentState::Ended
        {
            assignment.state = AssignmentState::Active;
            assignment.data.ended_at = None;
            AssignmentStorage::put(&mut ports, assignment);
        }
    }
    for mut decision in PlacementDecisionStorage::list(&ports) {
        if decision.data.instance_id.0 .0 == instance_id
            && decision.state == PlacementDecisionState::Released
        {
            decision.state = PlacementDecisionState::Bound;
            decision.data.released_at = None;
            PlacementDecisionStorage::put(&mut ports, decision);
        }
    }
}

/// Acceptance 2: a state that already holds the `Bound` decision of a `Failed` instance (the
/// instance recorded failed as the node agent did before this story, its assignment left
/// `Active`) places a new instance after a restart of the control host and the node agent, with
/// no operator's `weft.scheduling.ReleasePlacement`. Since
/// `story:terminal-instance-ends-assignment` the record of the failure ends the assignment
/// itself, so such a state is written back through the storage port
/// ([`as_before_the_end_bindings`]): the node agent's report stays its repair.
#[test]
fn a_bound_decision_of_a_failed_instance_frees_its_node_after_a_restart() {
    let first = FirstRun::start(1);
    // The first run's control address is gone with the restart: its agent reaches nothing.
    let mut w = first.world.restart_with(&[]);
    let failed = w
        .client
        .command(
            "weft.workloads.RecordInstanceFailed",
            NODE_AGENT,
            json!({}),
            json!({
                "instance_id": first.instance,
                "node_id": first.node.node_id,
                "exit_code": null,
                "reason": "not run by its node since the node agent restarted (unknown-workload)",
            }),
        )
        .expect("the control host answers");
    // As the node agent takes it: `501` with `committed: true` took effect (a generated binding
    // of its event reached a command no behaviour implements).
    assert!(
        matches!(
            failed.body["outcome"].as_str(),
            Some("failed" | "failed-restart")
        ) || (failed.status == 501 && failed.body["committed"] == true),
        "{} {}",
        failed.status,
        failed.body
    );
    assert_eq!(
        state_of(&w, &first.workload, &first.instance),
        json!("Failed")
    );
    as_before_the_end_bindings(&mut w.host, &first.instance);
    let w = w.restart_with(&[]);
    assert!(
        holds_node(&w.client, &first.instance),
        "the state holds no decision of the failed instance: {:?}",
        decisions_of(&w.client, &first.instance)
    );

    let place: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = first.dir.path().join("second.jsonl");
    agent(&w, &first.node, first.node_facts, place, &report);
    let again = w.process.apply(&w.client, &first.bytes);
    assert_eq!(again.status, 202, "{}", again.body);
    let second = crate::host_paths::workload_of(&again.body, "daemon");
    let placed = wait(
        "no new instance of the part runs on the node",
        || {
            format!(
                "{:?} {:?} {:?}",
                w.instances_of(&second),
                decisions_of(&w.client, &first.instance),
                lines(&report)
            )
        },
        || running(&w, &second, &first.node.node_id),
    );
    assert_ne!(placed, first.instance);
    assert!(
        !holds_node(&w.client, &first.instance),
        "{:?}",
        decisions_of(&w.client, &first.instance)
    );
}

/// An `Open` session of `node_id` with `session_id`, in state `state`.
fn session_row(session_id: &str, node_id: &str, state: NodeSessionState) -> Row {
    let now = timestamp(time::OffsetDateTime::now_utc());
    Row::NodeSession(NodeSessionSnapshot {
        state,
        data: NodeSessionData {
            session_id: NodeSessionId(Uuid(session_id.to_owned())),
            node_id: NodeId(Uuid(node_id.to_owned())),
            agent_version: "test".to_owned(),
            opened_at: now.clone(),
            last_seen_at: now,
            ended_at: None,
            end_reason: None,
            deployer: None,
            facts: None,
        },
    })
}

/// An `Active` assignment `assignment_id` of `instance_id` to `node_id` on `session_id`.
fn assignment_row(assignment_id: &str, instance_id: &str, node_id: &str, session_id: &str) -> Row {
    let now = timestamp(time::OffsetDateTime::now_utc());
    Row::Assignment(AssignmentSnapshot {
        state: AssignmentState::Active,
        data: AssignmentData {
            assignment_id: AssignmentId(Uuid(assignment_id.to_owned())),
            instance_id: InstanceId(Uuid(instance_id.to_owned())),
            node_id: NodeId(Uuid(node_id.to_owned())),
            session_id: NodeSessionId(Uuid(session_id.to_owned())),
            placement_decision_id: PlacementDecisionId(Uuid(mint())),
            min_isolation: IsolationLevel::None,
            desired: DesiredState::Run,
            snapshot_id: None,
            assigned_at: now.clone(),
            lease_renewed_at: now,
            ended_at: None,
        },
    })
}

/// The outcome `command` answered as `actor` for `input`.
pub(crate) fn outcome(client: &Client, command: &str, actor: &str, input: Value) -> String {
    let answer = client
        .command(command, actor, json!({}), input)
        .expect("the control host answers");
    answer.body["outcome"]
        .as_str()
        .unwrap_or_else(|| panic!("{command} answered {} {}", answer.status, answer.body))
        .to_owned()
}

/// `weft.nodes.InstanceObserved` and `weft.nodes.EndAssignment`, the two commands of the end of
/// an assignment that had no behaviour before this story, answer each refusal of their contract
/// in its precedence; an observation of `Stopped` ends the assignment through
/// `r2-end-assignment-on-stopped`, and one of any other state ends nothing.
#[test]
fn instance_observed_and_end_assignment_answer_their_guards_in_order() {
    let (node, other_node) = (mint(), mint());
    let (open, closed, foreign) = (mint(), mint(), mint());
    let (assignment, foreign_assignment, instance) = (mint(), mint(), mint());
    let host = ControlHost::start_seeded(vec![
        session_row(&open, &node, NodeSessionState::Open),
        session_row(&closed, &node, NodeSessionState::Closed),
        session_row(&foreign, &other_node, NodeSessionState::Open),
        assignment_row(&assignment, &instance, &node, &open),
        assignment_row(&foreign_assignment, &mint(), &other_node, &foreign),
    ]);
    let client = host.client();
    let observed = |session: &str, assignment: &str, instance: &str, state: &str| {
        outcome(
            &client,
            "weft.nodes.InstanceObserved",
            NODE_AGENT,
            json!({
                "session_id": session,
                "node_id": node,
                "assignment_id": assignment,
                "instance_id": instance,
                "observed": state,
                "exit_code": null,
                "detail": null,
                "observed_at": timestamp(time::OffsetDateTime::now_utc()).0,
            }),
        )
    };
    let end = || {
        outcome(
            &client,
            "weft.nodes.EndAssignment",
            "weft.actors.Scheduler",
            json!({"assignment_id": assignment}),
        )
    };
    let (unknown, other_instance) = (mint(), mint());

    assert_eq!(
        observed(&unknown, &unknown, &instance, "Stopped"),
        "no-such-session"
    );
    assert_eq!(
        observed(&open, &unknown, &instance, "Stopped"),
        "no-such-assignment"
    );
    assert_eq!(
        observed(&foreign, &assignment, &instance, "Stopped"),
        "session-of-other-node"
    );
    assert_eq!(
        observed(&closed, &assignment, &instance, "Stopped"),
        "session-not-open"
    );
    assert_eq!(
        observed(&open, &foreign_assignment, &instance, "Stopped"),
        "assignment-of-other-node"
    );
    assert_eq!(
        observed(&open, &assignment, &other_instance, "Stopped"),
        "instance-not-assigned"
    );

    assert_eq!(
        outcome(
            &client,
            "weft.nodes.EndAssignment",
            "weft.actors.Scheduler",
            json!({"assignment_id": unknown}),
        ),
        "no-such-assignment"
    );
    assert_eq!(end(), "stop-not-observed");
    assert_eq!(
        observed(&open, &assignment, &instance, "Failed"),
        "recorded"
    );
    assert_eq!(end(), "stop-not-observed");
    assert_eq!(
        observed(&open, &assignment, &instance, "Stopped"),
        "recorded"
    );
    // The binding ended it in the request of the observation.
    assert_eq!(end(), "not-active");
    // A second Stopped is no second end (`story:terminal-instance-ends-assignment`); another
    // state of the ended assignment is still recorded.
    assert_eq!(
        observed(&open, &assignment, &instance, "Stopped"),
        "already-ended"
    );
    assert_eq!(
        observed(&open, &assignment, &instance, "Failed"),
        "recorded"
    );
}
