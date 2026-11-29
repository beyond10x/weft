//! The level step of component `control` (cloudspec 74a1185, `story:level-steps`;
//! `ess/components.yaml`, "Level and time steps"):
//! `weft.scheduling.ScaleRequestsOfFailedPools` -> `weft.scheduling.RecordScaleRefused` as
//! ControlPlane, `scale_id` and `reason` read from the row.
//!
//! A pool whose machine the provider could not make holds the provider's reason
//! (`weft.infrastructure.RecordNodeMachineFailed` sets `NodePool.machine_failure`,
//! `weft.infrastructure.JoinNode` clears it); each scale-up open for such a pool is refused with
//! that reason (a scale-down makes no machine and is not a row, cloudspec a910c53). A refused
//! request leaves the view. cloudspec names `every: PT5S`, the period
//! a runtime may poll at; weft runs the step on each tick of the control host, as its other level
//! steps. A row whose refusal is not `refused` (an unmet obligation, a request answered between
//! the read and the call) waits before its next attempt ([`crate::waits`]), from one tick doubling
//! up to 32.

use serde_json::json;
use weft_impl::System;
use weft_types::actor::Actor;

use crate::waits::Waits;
use crate::{outcome, send, Context, Sent};

/// The command the step sends for each row.
pub const RECORD_SCALE_REFUSED: &str = "weft.scheduling.RecordScaleRefused";

/// The step's name in the table of waits.
pub const STEP: &str = "scale-refusal";

/// One `RecordScaleRefused` per row of `ScaleRequestsOfFailedPools` that is due: the commands
/// sent. A view the system cannot read sends nothing.
pub fn tick(system: &mut System, context: &Context<'_>) -> Vec<Sent> {
    let Ok(rows) = system.weft_control.scale_requests_of_failed_pools() else {
        return Vec::new();
    };
    let subjects: Vec<String> = rows.iter().map(|row| row.scale_id.0 .0.clone()).collect();
    let mut waits = Waits::load(context.ports.store(), STEP, &subjects);
    let mut sent = Vec::new();
    for (row, subject) in rows.iter().zip(&subjects) {
        if !waits.due(subject) {
            continue;
        }
        let input = json!({"scale_id": subject, "reason": row.reason});
        let answer = send(system, RECORD_SCALE_REFUSED, Actor::ControlPlane, &input);
        if outcome(&answer).as_deref() == Some("refused") {
            waits.succeeded(subject);
        } else {
            waits.failed(subject);
        }
        sent.push(answer);
    }
    sent
}
