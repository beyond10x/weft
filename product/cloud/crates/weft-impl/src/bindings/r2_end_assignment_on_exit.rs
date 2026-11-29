//! `r2-end-assignment-on-exit` (`ess/components.yaml`): `weft.workloads.InstanceExited` ->
//! `weft.nodes.EndInstanceAssignment`, mapping `instance_id`, invoked through
//! `WeftControl::end_instance_assignment` (`story:terminal-instance-ends-assignment`).
//!
//! Removed from the synthesis input for the reason of `r2-end-assignment-on-failure`
//! ([`super::r2_end_assignment_on_failure::end`]): drops `not-active`, retries every other refusal
//! and an unmet obligation. The held form of `InstanceExited` is the one of
//! `job-task-succeeded-on-exit`.

use serde_json::Value;
use weft_system::SystemEvent;

use super::job_task_succeeded_on_exit::{decode_exited, encode_exited};
use super::r2_end_assignment_on_failure::end;
use super::{Entry, Invoked};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "r2-end-assignment-on-exit",
    drop: &["not-active"],
    invoke: deliver,
    encode,
    decode,
};

fn encode(event: &SystemEvent) -> Option<Value> {
    encode_exited(event)
}

fn decode(value: &Value) -> Result<SystemEvent, String> {
    decode_exited(value)
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::WorkloadsInstanceExited(exited) = event else {
        return None;
    };
    Some(end(system, &exited.instance_id))
}
