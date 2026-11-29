//! `weft.nodes.EndAssignment` (`ess/5-runtime/nodes.yaml`), in the selection precedence of its
//! contract (ess/37, the one rule):
//!
//! 1. `no-such-assignment` for an assignment without a row;
//! 2. `not-active` (wrong state) for an assignment that does not read `Active`: `ended` moves it
//!    from `Active` only, and the held state is read before the related rows;
//! 3. `stop-not-observed` when no `weft.nodes.InstanceObservation` of the assignment reads
//!    `Stopped`: an assignment ends only once its node reported the instance stopped;
//! 4. `ended` otherwise: the assignment moves to `Ended` at now on the control plane's clock, and
//!    `AssignmentEnded`, whose binding `r2-release-placement-on-end` releases its placement, so
//!    the node's capacity comes back (`story:failed-instance-releases-placement`).

use crate::behaviour::{AssignmentStorage, InstanceObservationStorage};
use weft_types::nodes::obligations::EndAssignmentBehavior;
use weft_types::nodes::{
    AssignmentEnded, AssignmentNotActive, AssignmentNotFound, AssignmentState, EndAssignment,
    EndAssignmentOutcome, ObservedInstanceState, StopNotObserved,
};
use weft_types::obligation::UnmetObligation;

use crate::context::timestamp;
use crate::Ports;

impl EndAssignmentBehavior for Ports {
    fn end_assignment(
        &mut self,
        input: EndAssignment,
    ) -> Result<EndAssignmentOutcome, UnmetObligation> {
        let Some(mut assignment) = AssignmentStorage::get(self, &input.assignment_id) else {
            return Ok(EndAssignmentOutcome::NoSuchAssignment {
                error: AssignmentNotFound,
            });
        };
        if assignment.state != AssignmentState::Active {
            return Ok(EndAssignmentOutcome::NotActive {
                error: AssignmentNotActive,
            });
        }
        let stopped = InstanceObservationStorage::list(self)
            .iter()
            .any(|observation| {
                observation.data.assignment_id == input.assignment_id
                    && observation.data.observed == ObservedInstanceState::Stopped
            });
        if !stopped {
            return Ok(EndAssignmentOutcome::StopNotObserved {
                error: StopNotObserved,
            });
        }
        assignment.state = AssignmentState::Ended;
        assignment.data.ended_at = Some(timestamp(self.now()));
        let ended = AssignmentEnded {
            assignment_id: input.assignment_id,
            instance_id: assignment.data.instance_id.clone(),
            placement_decision_id: assignment.data.placement_decision_id.clone(),
        };
        AssignmentStorage::put(self, assignment);
        Ok(EndAssignmentOutcome::Ended {
            assignment_ended: ended,
        })
    }
}
