//! `r2-end-assignment-on-failure` (`ess/components.yaml`): `weft.workloads.InstanceFailed` ->
//! `weft.nodes.EndInstanceAssignment`, mapping `instance_id`, invoked through
//! `WeftControl::end_instance_assignment` (`story:terminal-instance-ends-assignment`).
//!
//! Removed from the synthesis input for ESS
//! `story:the-rust-dispatch-selects-a-binding-failure-policy-per-refusal-of-the-invoked-command-and-counts-attempts`
//! (E2): it drops `not-active` (the instance has no `Active` assignment: its node observed it
//! stopped first, a repeated delivery ended it, or no node took it), which the generated delivery
//! would hold and attempt at every pump. Retries every other refusal and an unmet obligation. The
//! held form of `InstanceFailed` is written here ([`encode_failed`], [`decode_failed`]) from the
//! codecs of its fields; it names no scope, so the invocation acts as no caller
//! (`EndInstanceAssignment` reads none).

use serde_json::{json, Value};
use weft_system::SystemEvent;
use weft_types::nodes::{EndInstanceAssignment, EndInstanceAssignmentOutcome};
use weft_types::shared::{InstanceId, ServiceId, WorkloadId};
use weft_types::workloads::InstanceFailed;

use super::{invoke, outcome_name, Entry, Invoked};
use crate::storage::codec::{field, Codec};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "r2-end-assignment-on-failure",
    drop: &["not-active"],
    invoke: deliver,
    encode: encode_failed,
    decode: decode_failed,
};

/// The held form of `InstanceFailed`.
fn encode_failed(event: &SystemEvent) -> Option<Value> {
    match event {
        SystemEvent::WorkloadsInstanceFailed(failed) => Some(json!({
            "instance_id": failed.instance_id.encode(),
            "reason": failed.reason.encode(),
            "workload_id": failed.workload_id.encode(),
            "service_id": failed.service_id.encode(),
            "replica_index": failed.replica_index.encode(),
            "restart": failed.restart.encode(),
        })),
        _ => None,
    }
}

/// The `InstanceFailed` written by [`encode_failed`].
fn decode_failed(value: &Value) -> Result<SystemEvent, String> {
    Ok(SystemEvent::WorkloadsInstanceFailed(InstanceFailed {
        instance_id: field::<InstanceId>(value, "instance_id")?,
        reason: field::<String>(value, "reason")?,
        workload_id: field::<WorkloadId>(value, "workload_id")?,
        service_id: field::<Option<ServiceId>>(value, "service_id")?,
        replica_index: field::<Option<i64>>(value, "replica_index")?,
        restart: field::<bool>(value, "restart")?,
    }))
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::WorkloadsInstanceFailed(failed) = event else {
        return None;
    };
    Some(end(system, &failed.instance_id))
}

/// `EndInstanceAssignment` for `instance_id`: what it answered; for this entry and
/// `r2-end-assignment-on-exit`.
pub(super) fn end(system: &mut System, instance_id: &InstanceId) -> Invoked {
    let input = EndInstanceAssignment {
        instance_id: instance_id.clone(),
    };
    match invoke(system, |system| {
        system.weft_control.end_instance_assignment(input)
    }) {
        Ok((EndInstanceAssignmentOutcome::Ended { .. }, published)) => Invoked::Accepted(published),
        Ok((outcome, _)) => Invoked::Refused(outcome_name(&outcome)),
        Err(unmet) => Invoked::Unmet(unmet),
    }
}
