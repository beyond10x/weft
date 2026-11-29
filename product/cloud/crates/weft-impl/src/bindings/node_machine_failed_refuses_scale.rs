//! `node-machine-failed-refuses-scale`: `weft.infrastructure.NodeMachineFailed` ->
//! `weft.scheduling.RecordScaleRefused` for each `Requested` scale-up of the failed node's pool,
//! `detail` from the event's `reason`, invoked through `WeftControl::record_scale_refused`.
//!
//! Not a binding of `ess/components.yaml`: cloudspec 00cddb2 wants it
//! (`story:infra-machine-failed-placement`) and leaves it OPEN, because a binding invokes its
//! command once per event with a mapping that reads the event alone, and `RecordScaleRefused` is
//! addressed by the scale request, which the event does not name (expressible from ess 0.99.18).
//! Until then weft refuses the scale request itself, so a pool whose machine could not be made
//! answers the scale request that asked for it instead of holding it open. The binding reads the
//! node's pool and the pool's open scale-ups from the ports of the attempt
//! ([`super::attempt_ports`]) and does not react to a node of no pool, or a pool with no open
//! scale-up. A request answered or gone between the read and the call (`wrong-state`,
//! `no-such-scale`, or a repeated delivery) is passed over; an unmet obligation is retried. When
//! cloudspec binds the two, this file and its entry go, and the binding is declared in
//! `ess/components.yaml`.

use serde_json::{json, Value};
use weft_system::SystemEvent;
use weft_types::behaviour::{NodeStorage, ScaleRequestStorage};
use weft_types::infrastructure::NodeMachineFailed;
use weft_types::scheduling::{
    RecordScaleRefused, RecordScaleRefusedOutcome, ScaleDirection, ScaleRequestState,
};
use weft_types::shared::NodeId;

use super::{attempt_ports, invoke, Entry, Invoked};
use crate::storage::codec::{at, member, Codec};
use crate::System;

/// The entry of the runner.
pub const ENTRY: Entry = Entry {
    id: "node-machine-failed-refuses-scale",
    drop: &[],
    invoke: deliver,
    encode,
    decode,
};

fn encode(event: &SystemEvent) -> Option<Value> {
    match event {
        SystemEvent::InfrastructureNodeMachineFailed(failed) => Some(json!({
            "node_id": failed.node_id.encode(),
            "reason": failed.reason,
        })),
        _ => None,
    }
}

fn decode(value: &Value) -> Result<SystemEvent, String> {
    let node_id =
        NodeId::decode(member(value, "node_id")?).map_err(|error| at("node_id", error))?;
    let reason = String::decode(member(value, "reason")?).map_err(|error| at("reason", error))?;
    Ok(SystemEvent::InfrastructureNodeMachineFailed(
        NodeMachineFailed { node_id, reason },
    ))
}

fn deliver(system: &mut System, event: &SystemEvent) -> Option<Invoked> {
    let SystemEvent::InfrastructureNodeMachineFailed(failed) = event else {
        return None;
    };
    let ports = attempt_ports()?;
    let pool = NodeStorage::get(&ports, &failed.node_id)?
        .data
        .node_pool_id?;
    let open: Vec<_> = ScaleRequestStorage::list(&ports)
        .into_iter()
        .filter(|request| {
            request.data.node_pool_id == pool
                && request.data.direction == ScaleDirection::Up
                && request.state == ScaleRequestState::Requested
        })
        .map(|request| request.data.scale_id)
        .collect();
    if open.is_empty() {
        return None;
    }
    let mut published = Vec::new();
    for scale_id in open {
        let input = RecordScaleRefused {
            scale_id,
            detail: failed.reason.clone(),
        };
        match invoke(system, |system| {
            system.weft_control.record_scale_refused(input)
        }) {
            Ok((RecordScaleRefusedOutcome::Refused { .. }, events)) => published.extend(events),
            // Answered or gone between the read and the call: nothing left to refuse.
            Ok((
                RecordScaleRefusedOutcome::WrongState { .. }
                | RecordScaleRefusedOutcome::NoSuchScale { .. },
                _,
            )) => {}
            Err(unmet) => return Some(Invoked::Unmet(unmet)),
        }
    }
    Some(Invoked::Accepted(published))
}
