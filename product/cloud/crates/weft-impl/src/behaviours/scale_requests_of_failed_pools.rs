//! The view `weft.scheduling.ScaleRequestsOfFailedPools` (`ess/cloud/6-platform/scheduling.yaml`,
//! cloudspec 74a1185, `story:level-steps`): every `Requested` scale request whose pool holds a
//! `machine_failure` (set by `weft.infrastructure.RecordNodeMachineFailed`, cleared by
//! `weft.infrastructure.JoinNode`), with that reason, read through the request's `node_pool_id`
//! (one hop). A request whose pool is not held is not a row. Rows in `scale_id` order.
//!
//! The gap view of the level step of component `control`, which weft runs in `weft-controllers`
//! (`scale_refusal`).

use crate::behaviour::{NodePoolStorage, ScaleRequestStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::scheduling::obligations::ScaleRequestsOfFailedPoolsQuery;
use weft_types::scheduling::{ScaleRequestState, ScaleRequestsOfFailedPools};

use crate::Ports;

impl ScaleRequestsOfFailedPoolsQuery for Ports {
    fn scale_requests_of_failed_pools(
        &self,
    ) -> Result<Vec<ScaleRequestsOfFailedPools>, UnmetObligation> {
        let mut rows: Vec<_> = ScaleRequestStorage::list(self)
            .into_iter()
            .filter(|request| request.state == ScaleRequestState::Requested)
            .filter_map(|request| {
                let reason = NodePoolStorage::get(self, &request.data.node_pool_id)?
                    .data
                    .machine_failure?;
                Some(ScaleRequestsOfFailedPools {
                    scale_id: request.data.scale_id,
                    node_pool_id: request.data.node_pool_id,
                    reason: Some(reason),
                })
            })
            .collect();
        rows.sort_by(|a, b| a.scale_id.0 .0.cmp(&b.scale_id.0 .0));
        Ok(rows)
    }
}
