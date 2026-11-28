//! `telemetry-close-log-streams-on-eviction` (`ess/components.yaml`):
//! `weft.workloads.InstanceEvicted` -> `weft.observability.CloseInstanceLogStreams`, mapping
//! `instance_id`.
//!
//! Removed from the synthesis input by `story:release-assignment-closes-sessions`, which puts
//! the first `InstanceEvicted` on the path (`ReleaseAssignment` -> `r3-evict-on-lease-end`), for
//! the reason of `telemetry-close-log-streams-on-exit`: the outcome `closed` carries one
//! `LogStreamClosed` (ESS 0.99.2 generates one member for `each: changed`), so the command
//! answers an instance with no open stream as an unmet obligation. The binding invokes nothing
//! for such an instance ([`super::telemetry_close_log_streams_on_exit::close_streams`]). Retries
//! every refusal and an unmet obligation, as declared.
//!
//! The held form of `InstanceEvicted` is written here ([`encode_evicted`], [`decode_evicted`])
//! from the codecs of its fields, for this entry and `telemetry-retire-series-on-eviction`; it
//! names no scope, so the invocation acts as no caller (the command reads none).

use serde_json::{json, Value};
use weft_system::SystemEvent;
use weft_types::shared::{InstanceId, ServiceId, WorkloadId};
use weft_types::workloads::{EvictionReason, InstanceEvicted};

use super::telemetry_close_log_streams_on_exit::close_streams;
use super::{Entry, Invoked};
use crate::storage::codec::{at, member, Codec};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "telemetry-close-log-streams-on-eviction",
    drop: &[],
    invoke: deliver,
    encode: encode_evicted,
    decode: decode_evicted,
};

/// The held form of `InstanceEvicted`, for this entry and `telemetry-retire-series-on-eviction`.
pub(super) fn encode_evicted(event: &SystemEvent) -> Option<Value> {
    match event {
        SystemEvent::WorkloadsInstanceEvicted(evicted) => Some(json!({
            "instance_id": evicted.instance_id.encode(),
            "reason": evicted.reason.encode(),
            "workload_id": evicted.workload_id.encode(),
            "service_id": evicted.service_id.encode(),
            "replica_index": evicted.replica_index.encode(),
        })),
        _ => None,
    }
}

fn field<T: Codec>(value: &Value, name: &str) -> Result<T, String> {
    T::decode(member(value, name)?).map_err(|error| at(name, error))
}

/// The `InstanceEvicted` written by [`encode_evicted`].
pub(super) fn decode_evicted(value: &Value) -> Result<SystemEvent, String> {
    Ok(SystemEvent::WorkloadsInstanceEvicted(InstanceEvicted {
        instance_id: field::<InstanceId>(value, "instance_id")?,
        reason: field::<EvictionReason>(value, "reason")?,
        workload_id: field::<WorkloadId>(value, "workload_id")?,
        service_id: field::<Option<ServiceId>>(value, "service_id")?,
        replica_index: field::<Option<i64>>(value, "replica_index")?,
    }))
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::WorkloadsInstanceEvicted(evicted) = event else {
        return None;
    };
    close_streams(system, &evicted.instance_id)
}
