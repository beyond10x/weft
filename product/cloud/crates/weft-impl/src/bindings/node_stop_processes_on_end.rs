//! `node-stop-processes-on-end` (`ess/components.yaml`): `weft.nodes.AssignmentEnded` ->
//! `weft.node.StopAssignmentProcesses`, mapping `assignment_id`, invoked through
//! `WeftControl::stop_assignment_processes`.
//!
//! Removed from the synthesis input for ESS
//! `story:the-rust-dispatch-selects-a-binding-failure-policy-per-refusal-of-the-invoked-command-and-counts-attempts`
//! (E2) by `story:failed-instance-releases-placement`, for the reason of
//! `node-close-endpoint-on-end`: the generated delivery would hold the end of every assignment
//! without a running process. Delivered as `node-stop-processes-on-release` delivers
//! `AssignmentReleased` ([`super::node_stop_processes_on_release::stop`]): nothing is invoked for
//! an assignment with no process outside `Stopped`; drops `none-running`, retries every other
//! refusal and an unmet obligation. The held form of `AssignmentEnded` is the one of
//! `node-close-endpoint-on-end`.

use serde_json::Value;
use weft_system::SystemEvent;

use super::node_close_endpoint_on_end::{decode_ended, encode_ended};
use super::node_stop_processes_on_release::stop;
use super::{Entry, Invoked};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "node-stop-processes-on-end",
    drop: &["none-running"],
    invoke: deliver,
    encode,
    decode,
};

fn encode(event: &SystemEvent) -> Option<Value> {
    encode_ended(event)
}

fn decode(value: &Value) -> Result<SystemEvent, String> {
    decode_ended(value)
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::NodesAssignmentEnded(ended) = event else {
        return None;
    };
    stop(system, &ended.assignment_id)
}
