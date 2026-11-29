//! `node-close-endpoint-on-release` (`ess/components.yaml`): `weft.nodes.AssignmentReleased` ->
//! `weft.node.CloseAssignmentEndpointSessions`, mapping `assignment_id`, invoked through
//! `WeftControl::close_assignment_endpoint_sessions`.
//!
//! Removed from the synthesis input for ESS
//! `story:the-rust-dispatch-selects-a-binding-failure-policy-per-refusal-of-the-invoked-command-and-counts-attempts`
//! (E2) by `story:release-assignment-closes-sessions`, which gives the command its behaviour: the
//! generated delivery flattens the declared `drop: [none-open]` to `retry` and would hold the
//! release of every assignment without a session in the system's private held list, attempted
//! again at every pump. The binding reads the assignment's sessions from the ports of the attempt
//! ([`super::attempt_ports`]) and does not react to an assignment with no `Open` session: closing
//! none changes no row. Drops `none-open` (a session closed between the read and the call, or a
//! repeated delivery); retries every other refusal and an unmet obligation.
//!
//! The held form of `AssignmentReleased` is written here ([`encode_released`],
//! [`decode_released`]) from the codecs of its fields, for this entry and
//! `node-stop-processes-on-release`; it names no scope, so the invocation acts as no caller (the
//! command reads none).

use crate::behaviour::LocalEndpointSessionStorage;
use serde_json::{json, Value};
use weft_system::SystemEvent;
use weft_types::node::{
    CloseAssignmentEndpointSessions, CloseAssignmentEndpointSessionsOutcome,
    LocalEndpointSessionState,
};
use weft_types::nodes::AssignmentReleased;
use weft_types::shared::{AssignmentId, InstanceId, NodeId, PlacementDecisionId};

use super::{attempt_ports, invoke, outcome_name, Entry, Invoked};
use crate::storage::codec::{field, Codec};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "node-close-endpoint-on-release",
    drop: &["none-open"],
    invoke: deliver,
    encode: encode_released,
    decode: decode_released,
};

/// The held form of `AssignmentReleased`, for this entry and `node-stop-processes-on-release`.
pub(super) fn encode_released(event: &SystemEvent) -> Option<Value> {
    match event {
        SystemEvent::NodesAssignmentReleased(released) => Some(json!({
            "assignment_id": released.assignment_id.encode(),
            "instance_id": released.instance_id.encode(),
            "node_id": released.node_id.encode(),
            "placement_decision_id": released.placement_decision_id.encode(),
        })),
        _ => None,
    }
}

/// The `AssignmentReleased` written by [`encode_released`].
pub(super) fn decode_released(value: &Value) -> Result<SystemEvent, String> {
    Ok(SystemEvent::NodesAssignmentReleased(AssignmentReleased {
        assignment_id: field::<AssignmentId>(value, "assignment_id")?,
        instance_id: field::<InstanceId>(value, "instance_id")?,
        node_id: field::<NodeId>(value, "node_id")?,
        placement_decision_id: field::<PlacementDecisionId>(value, "placement_decision_id")?,
    }))
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::NodesAssignmentReleased(released) = event else {
        return None;
    };
    close(system, &released.assignment_id)
}

/// `CloseAssignmentEndpointSessions` of `assignment_id`, for this entry and
/// `node-close-endpoint-on-end`: `None`, invoking nothing, for an assignment with no `Open`
/// session.
pub(super) fn close(system: &mut System, assignment_id: &AssignmentId) -> Option<Invoked> {
    let ports = attempt_ports()?;
    let open = LocalEndpointSessionStorage::list(&ports)
        .into_iter()
        .any(|session| {
            &session.data.assignment_id == assignment_id
                && session.state == LocalEndpointSessionState::Open
        });
    if !open {
        return None;
    }
    let input = CloseAssignmentEndpointSessions {
        assignment_id: assignment_id.clone(),
    };
    Some(
        match invoke(system, |system| {
            system
                .weft_control
                .close_assignment_endpoint_sessions(input)
        }) {
            Ok((CloseAssignmentEndpointSessionsOutcome::Closed { .. }, published)) => {
                Invoked::Accepted(published)
            }
            Ok((outcome, _)) => Invoked::Refused(outcome_name(&outcome)),
            Err(unmet) => Invoked::Unmet(unmet),
        },
    )
}
