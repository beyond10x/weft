//! `weft.nodes.InstanceObserved` (`ess/5-runtime/nodes.yaml`), sent by the node agent, in the
//! selection precedence of its contract (ess/37, the one rule):
//!
//! 1. `identity-refused`, decided externally before any row is read: "the client certificate of
//!    the connection names another node than node_id". The node agent's identity is its
//!    mutual-TLS certificate, a later story (decision A5); until then a request carries no
//!    certificate to compare, so this outcome is never taken here (as at
//!    `weft.infrastructure.RecordNodeObservation`);
//! 2. the related rows that must exist, in declaration order: `no-such-session`,
//!    `no-such-assignment`;
//! 3. the present-related refusals, in declaration order: `session-of-other-node`,
//!    `session-not-open`, `assignment-of-other-node`, `instance-not-assigned`, then
//!    `already-ended`: a `Stopped` of an assignment that reads `Ended` (its instance's recorded
//!    end ended it, `weft.nodes.EndInstanceAssignment`, or an earlier `Stopped` did) is no second
//!    end and records nothing (`story:terminal-instance-ends-assignment`);
//! 4. `recorded` otherwise: a new `weft.nodes.InstanceObservation` with what the node observed,
//!    recorded now on the control plane's clock, and `InstanceObservationRecorded`, whose binding
//!    `r2-end-assignment-on-stopped` ends the assignment of an instance observed `Stopped`
//!    (`story:failed-instance-releases-placement`).

use crate::behaviour::{AssignmentStorage, InstanceObservationStorage, NodeSessionStorage};
use weft_types::nodes::obligations::InstanceObservedBehavior;
use weft_types::nodes::{
    AssignmentAlreadyEnded, AssignmentNotFound, AssignmentState, InstanceNotAssigned,
    InstanceObservationData, InstanceObservationRecorded, InstanceObservationSnapshot,
    InstanceObservationState, InstanceObserved, InstanceObservedOutcome, NodeSessionState,
    NotOwnNode, ObservedInstanceState, SessionNotFound, SessionNotOpen,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::InstanceObservationId;

use crate::context::{mint, timestamp};
use crate::Ports;

impl InstanceObservedBehavior for Ports {
    fn instance_observed(
        &mut self,
        input: InstanceObserved,
    ) -> Result<InstanceObservedOutcome, UnmetObligation> {
        let Some(session) = NodeSessionStorage::get(self, &input.session_id) else {
            return Ok(InstanceObservedOutcome::NoSuchSession {
                error: SessionNotFound,
            });
        };
        let Some(assignment) = AssignmentStorage::get(self, &input.assignment_id) else {
            return Ok(InstanceObservedOutcome::NoSuchAssignment {
                error: AssignmentNotFound,
            });
        };
        if session.data.node_id != input.node_id {
            return Ok(InstanceObservedOutcome::SessionOfOtherNode { error: NotOwnNode });
        }
        if session.state != NodeSessionState::Open {
            return Ok(InstanceObservedOutcome::SessionNotOpen {
                error: SessionNotOpen,
            });
        }
        if assignment.data.node_id != input.node_id {
            return Ok(InstanceObservedOutcome::AssignmentOfOtherNode { error: NotOwnNode });
        }
        if assignment.data.instance_id != input.instance_id {
            return Ok(InstanceObservedOutcome::InstanceNotAssigned {
                error: InstanceNotAssigned,
            });
        }
        if input.observed == ObservedInstanceState::Stopped
            && assignment.state == AssignmentState::Ended
        {
            return Ok(InstanceObservedOutcome::AlreadyEnded {
                error: AssignmentAlreadyEnded,
            });
        }
        let observation_id = InstanceObservationId(Uuid(mint()));
        InstanceObservationStorage::put(
            self,
            InstanceObservationSnapshot {
                state: InstanceObservationState::Recorded,
                data: InstanceObservationData {
                    observation_id: observation_id.clone(),
                    session_id: input.session_id,
                    node_id: input.node_id.clone(),
                    assignment_id: input.assignment_id.clone(),
                    instance_id: input.instance_id.clone(),
                    observed: input.observed,
                    exit_code: input.exit_code,
                    detail: input.detail.clone(),
                    observed_at: input.observed_at.clone(),
                    recorded_at: timestamp(self.now()),
                },
            },
        );
        Ok(InstanceObservedOutcome::Recorded {
            instance_observation_recorded: InstanceObservationRecorded {
                observation_id,
                node_id: input.node_id,
                assignment_id: input.assignment_id,
                instance_id: input.instance_id,
                observed: input.observed,
                exit_code: input.exit_code,
                detail: input.detail,
                observed_at: input.observed_at,
            },
        })
    }
}
