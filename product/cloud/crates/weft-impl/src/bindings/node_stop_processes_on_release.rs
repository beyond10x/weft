//! `node-stop-processes-on-release` (`ess/components.yaml`): `weft.nodes.AssignmentReleased` ->
//! `weft.node.StopAssignmentProcesses`, mapping `assignment_id`, invoked through
//! `WeftControl::stop_assignment_processes`.
//!
//! Removed from the synthesis input for ESS
//! `story:the-rust-dispatch-selects-a-binding-failure-policy-per-refusal-of-the-invoked-command-and-counts-attempts`
//! (E2) by `story:release-assignment-closes-sessions`, which gives the command its behaviour, for
//! the reason of `node-close-endpoint-on-release`: the generated delivery would hold the release
//! of every assignment without a running process. The binding reads the assignment's processes
//! from the ports of the attempt ([`super::attempt_ports`]) and does not react to an assignment
//! with none outside `Stopped`: stopping none changes no row. Drops `none-running` (the node agent
//! recorded the stop between the read and the call, or a repeated delivery); retries every other
//! refusal and an unmet obligation. The held form of `AssignmentReleased` is the one of
//! `node-close-endpoint-on-release`.

use crate::behaviour::LocalProcessStorage;
use serde_json::Value;
use weft_system::SystemEvent;
use weft_types::node::{
    LocalProcessState, StopAssignmentProcesses, StopAssignmentProcessesOutcome,
};
use weft_types::shared::AssignmentId;

use super::node_close_endpoint_on_release::{decode_released, encode_released};
use super::{attempt_ports, invoke, outcome_name, Entry, Invoked};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "node-stop-processes-on-release",
    drop: &["none-running"],
    invoke: deliver,
    encode,
    decode,
};

fn encode(event: &SystemEvent) -> Option<Value> {
    encode_released(event)
}

fn decode(value: &Value) -> Result<SystemEvent, String> {
    decode_released(value)
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::NodesAssignmentReleased(released) = event else {
        return None;
    };
    stop(system, &released.assignment_id)
}

/// `StopAssignmentProcesses` of `assignment_id`, for this entry and `node-stop-processes-on-end`:
/// `None`, invoking nothing, for an assignment with no process outside `Stopped`.
pub(super) fn stop(system: &mut System, assignment_id: &AssignmentId) -> Option<Invoked> {
    let ports = attempt_ports()?;
    let running = LocalProcessStorage::list(&ports)
        .into_iter()
        .any(|process| {
            &process.data.assignment_id == assignment_id
                && process.state != LocalProcessState::Stopped
        });
    if !running {
        return None;
    }
    let input = StopAssignmentProcesses {
        assignment_id: assignment_id.clone(),
    };
    Some(
        match invoke(system, |system| {
            system.weft_control.stop_assignment_processes(input)
        }) {
            Ok((StopAssignmentProcessesOutcome::Stopped { .. }, published)) => {
                Invoked::Accepted(published)
            }
            Ok((outcome, _)) => Invoked::Refused(outcome_name(&outcome)),
            Err(unmet) => Invoked::Unmet(unmet),
        },
    )
}
