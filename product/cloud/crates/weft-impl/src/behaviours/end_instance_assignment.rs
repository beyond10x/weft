//! `weft.nodes.EndInstanceAssignment` (`ess/5-runtime/nodes.yaml`), run by the hand-run bindings
//! `r2-end-assignment-on-failure` and `r2-end-assignment-on-exit` on the recorded end of an
//! instance (`story:terminal-instance-ends-assignment`), in the selection precedence of its
//! contract (ess/37, the one rule):
//!
//! 1. `not-active` when no `weft.nodes.Assignment` of the instance reads `Active` (never assigned,
//!    already ended or released); its bindings drop it;
//! 2. `ended` otherwise: every `Active` assignment of the instance moves to `Ended` (`end`) at now
//!    on the control plane's clock, and `AssignmentEnded` names it, whose binding
//!    `r2-release-placement-on-end` releases its placement, so the node's capacity comes back
//!    without the node's `Stopped` observation.
//!
//! The outcome carries one `AssignmentEnded` (ESS 0.99.18 generates one member for `each:
//! changed`). `weft.nodes.Assign` refuses a second `Active` assignment of one instance
//! (`already-assigned`), so `ended` changes exactly one row; a state that holds more answers an
//! unmet obligation and changes nothing, rather than end a row whose event is not published.

use crate::behaviour::AssignmentStorage;
use weft_types::nodes::obligations::EndInstanceAssignmentBehavior;
use weft_types::nodes::{
    AssignmentEnded, AssignmentNotActive, AssignmentState, EndInstanceAssignment,
    EndInstanceAssignmentOutcome,
};
use weft_types::obligation::UnmetObligation;

use crate::context::timestamp;
use crate::Ports;

impl EndInstanceAssignmentBehavior for Ports {
    fn end_instance_assignment(
        &mut self,
        input: EndInstanceAssignment,
    ) -> Result<EndInstanceAssignmentOutcome, UnmetObligation> {
        let mut active: Vec<_> = AssignmentStorage::list(self)
            .into_iter()
            .filter(|assignment| {
                assignment.data.instance_id == input.instance_id
                    && assignment.state == AssignmentState::Active
            })
            .collect();
        let Some(mut assignment) = active.pop() else {
            return Ok(EndInstanceAssignmentOutcome::NotActive {
                error: AssignmentNotActive,
            });
        };
        if !active.is_empty() {
            return Err(UnmetObligation {
                capability: "each: changed over more than one row",
                source: "EndInstanceAssignment found several Active assignments of one instance: its outcome carries one AssignmentEnded",
            });
        }
        assignment.state = AssignmentState::Ended;
        assignment.data.ended_at = Some(timestamp(self.now()));
        let ended = AssignmentEnded {
            assignment_id: assignment.data.assignment_id.clone(),
            instance_id: assignment.data.instance_id.clone(),
            placement_decision_id: assignment.data.placement_decision_id.clone(),
        };
        AssignmentStorage::put(self, assignment);
        Ok(EndInstanceAssignmentOutcome::Ended {
            assignment_ended: ended,
        })
    }
}
