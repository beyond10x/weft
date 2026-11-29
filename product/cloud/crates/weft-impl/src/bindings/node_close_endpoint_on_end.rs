//! `node-close-endpoint-on-end` (`ess/components.yaml`): `weft.nodes.AssignmentEnded` ->
//! `weft.node.CloseAssignmentEndpointSessions`, mapping `assignment_id`, invoked through
//! `WeftControl::close_assignment_endpoint_sessions`.
//!
//! Removed from the synthesis input for ESS
//! `story:the-rust-dispatch-selects-a-binding-failure-policy-per-refusal-of-the-invoked-command-and-counts-attempts`
//! (E2) by `story:failed-instance-releases-placement`, which puts the end of an assignment on the
//! path (`weft.nodes.EndAssignment`), for the reason of `node-close-endpoint-on-release`: the
//! generated delivery would hold the end of every assignment without an `Open` session, attempted
//! again at every pump. Delivered as that entry delivers `AssignmentReleased`
//! ([`super::node_close_endpoint_on_release::close`]): nothing is invoked for an assignment with
//! no `Open` session; drops `none-open`, retries every other refusal and an unmet obligation.
//!
//! The held form of `AssignmentEnded` is written here ([`encode_ended`], [`decode_ended`]) from
//! the codecs of its fields, for this entry and `node-stop-processes-on-end`; it names no scope,
//! so the invocation acts as no caller (the command reads none).

use serde_json::{json, Value};
use weft_system::SystemEvent;
use weft_types::nodes::AssignmentEnded;
use weft_types::shared::{AssignmentId, InstanceId, PlacementDecisionId};

use super::node_close_endpoint_on_release::close;
use super::{Entry, Invoked};
use crate::storage::codec::{field, Codec};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "node-close-endpoint-on-end",
    drop: &["none-open"],
    invoke: deliver,
    encode: encode_ended,
    decode: decode_ended,
};

/// The held form of `AssignmentEnded`, for this entry and `node-stop-processes-on-end`.
pub(super) fn encode_ended(event: &SystemEvent) -> Option<Value> {
    match event {
        SystemEvent::NodesAssignmentEnded(ended) => Some(json!({
            "assignment_id": ended.assignment_id.encode(),
            "instance_id": ended.instance_id.encode(),
            "placement_decision_id": ended.placement_decision_id.encode(),
        })),
        _ => None,
    }
}

/// The `AssignmentEnded` written by [`encode_ended`].
pub(super) fn decode_ended(value: &Value) -> Result<SystemEvent, String> {
    Ok(SystemEvent::NodesAssignmentEnded(AssignmentEnded {
        assignment_id: field::<AssignmentId>(value, "assignment_id")?,
        instance_id: field::<InstanceId>(value, "instance_id")?,
        placement_decision_id: field::<PlacementDecisionId>(value, "placement_decision_id")?,
    }))
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::NodesAssignmentEnded(ended) = event else {
        return None;
    };
    close(system, &ended.assignment_id)
}
