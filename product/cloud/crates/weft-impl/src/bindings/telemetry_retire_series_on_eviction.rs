//! `telemetry-retire-series-on-eviction` (`ess/components.yaml`):
//! `weft.workloads.InstanceEvicted` -> `weft.observability.RetireInstanceMetricSeries`, mapping
//! `instance_id`.
//!
//! Removed from the synthesis input by `story:release-assignment-closes-sessions`, which puts
//! the first `InstanceEvicted` on the path, for the reason of `telemetry-retire-series-on-exit`:
//! the outcome `retired` carries one `MetricSeriesRetired` (ESS 0.99.2 generates one member for
//! `each: changed`), so the command answers an instance with no active series as an unmet
//! obligation. The binding invokes nothing for such an instance
//! ([`super::telemetry_retire_series_on_exit::retire_series`]). Retries every refusal and an unmet
//! obligation, as declared. The held form of `InstanceEvicted` is the one of
//! `telemetry-close-log-streams-on-eviction`.

use serde_json::Value;
use weft_system::SystemEvent;

use super::telemetry_close_log_streams_on_eviction::{decode_evicted, encode_evicted};
use super::telemetry_retire_series_on_exit::retire_series;
use super::{Entry, Invoked};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "telemetry-retire-series-on-eviction",
    drop: &[],
    invoke: deliver,
    encode,
    decode,
};

fn encode(event: &SystemEvent) -> Option<Value> {
    encode_evicted(event)
}

fn decode(value: &Value) -> Result<SystemEvent, String> {
    decode_evicted(value)
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::WorkloadsInstanceEvicted(evicted) = event else {
        return None;
    };
    retire_series(system, &evicted.instance_id)
}
