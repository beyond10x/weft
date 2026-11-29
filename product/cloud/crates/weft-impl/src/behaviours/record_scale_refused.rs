//! `weft.scheduling.RecordScaleRefused` (`PLAN.md` § Obligations,
//! `ess/cloud/6-platform/scheduling.yaml`), in the selection precedence of its contract:
//!
//! 1. `no-reason`: the input names no `reason` (cloudspec 74a1185, `story:level-steps`: the level
//!    step of the control component reads `reason` from a row of
//!    `weft.scheduling.ScaleRequestsOfFailedPools`, where a field read through a reference is
//!    Optional);
//! 2. `no-such-scale`: no scale request of the identity;
//! 3. `refused`: a `Requested` scale request moves to `Refused` (`refuse`), with `answered_at`
//!    generated and `detail` set to the reason;
//! 4. `wrong-state` otherwise: a request answered already.
//!
//! An obligation since cloudspec 74a1185 only because the branch reads the Optional input
//! `reason` as present (narrowed by `no-reason`); until then it was generated, with the same
//! answers for a request that names its reason.

use crate::behaviour::{Context, ScaleRequestStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::scheduling::obligations::RecordScaleRefusedBehavior;
use weft_types::scheduling::{
    NotFound, ReasonRequired, RecordScaleRefused, RecordScaleRefusedOutcome, ScaleRefused,
    ScaleRequestState, StateConflict,
};

use crate::Ports;

impl RecordScaleRefusedBehavior for Ports {
    fn record_scale_refused(
        &mut self,
        input: RecordScaleRefused,
    ) -> Result<RecordScaleRefusedOutcome, UnmetObligation> {
        let Some(reason) = input.reason else {
            return Ok(RecordScaleRefusedOutcome::NoReason {
                error: ReasonRequired,
            });
        };
        let Some(mut request) = ScaleRequestStorage::get(self, &input.scale_id) else {
            return Ok(RecordScaleRefusedOutcome::NoSuchScale { error: NotFound });
        };
        if request.state != ScaleRequestState::Requested {
            return Ok(RecordScaleRefusedOutcome::WrongState {
                error: StateConflict,
            });
        }
        request.state = ScaleRequestState::Refused;
        request.data.answered_at = Context::generate_optional_timestamp(self);
        request.data.detail = Some(reason.clone());
        if let Some(broken) = request.data.broken_invariant() {
            return Err(UnmetObligation {
                capability: "entity invariant",
                source: broken,
            });
        }
        ScaleRequestStorage::put(self, request);
        Ok(RecordScaleRefusedOutcome::Refused {
            scale_refused: ScaleRefused {
                scale_id: input.scale_id,
                detail: reason,
            },
        })
    }
}
