//! `weft.node.CloseAssignmentEndpointSessions` (`ess/5-runtime/node.yaml`), invoked by the
//! hand-run binding `node-close-endpoint-on-release` on `weft.nodes.AssignmentReleased`
//! (`story:release-assignment-closes-sessions`) and by the hand-run `node-close-endpoint-on-end`
//! on `weft.nodes.AssignmentEnded` (`story:failed-instance-releases-placement`). Its outcomes, in their order:
//!
//! - `none-open`: no `Open` `weft.node.LocalEndpointSession` of the assignment; refused with
//!   `weft.node.EndpointSessionClosed`, nothing changes;
//! - `closed`: each `Open` session of the assignment moves to `Closed` (`close`, which sets no
//!   field); `LocalEndpointSessionClosed` names the first in the order the storage port lists
//!   them.
//!
//! OPEN (ESS): the outcome carries one `LocalEndpointSessionClosed` (ESS 0.99.2 generates one
//! member for `each: changed`). An assignment holds at most one `Open` session in practice
//! (`OpenLocalEndpointSession` refuses a second one for the instance, `already-open`), so one
//! event is all a release has to say; a second row, were there one, closes without its own event.

use crate::behaviour::LocalEndpointSessionStorage;
use weft_types::node::obligations::CloseAssignmentEndpointSessionsBehavior;
use weft_types::node::{
    CloseAssignmentEndpointSessions, CloseAssignmentEndpointSessionsOutcome, EndpointSessionClosed,
    LocalEndpointSessionClosed, LocalEndpointSessionState,
};
use weft_types::obligation::UnmetObligation;

use crate::Ports;

impl CloseAssignmentEndpointSessionsBehavior for Ports {
    fn close_assignment_endpoint_sessions(
        &mut self,
        input: CloseAssignmentEndpointSessions,
    ) -> Result<CloseAssignmentEndpointSessionsOutcome, UnmetObligation> {
        let open: Vec<_> = LocalEndpointSessionStorage::list(self)
            .into_iter()
            .filter(|session| {
                session.data.assignment_id == input.assignment_id
                    && session.state == LocalEndpointSessionState::Open
            })
            .collect();
        let Some(first) = open.first() else {
            return Ok(CloseAssignmentEndpointSessionsOutcome::NoneOpen {
                error: EndpointSessionClosed,
            });
        };
        let closed = LocalEndpointSessionClosed {
            endpoint_session_id: first.data.endpoint_session_id.clone(),
            node_id: first.data.node_id.clone(),
            instance_id: first.data.instance_id.clone(),
        };
        for mut session in open {
            session.state = LocalEndpointSessionState::Closed;
            LocalEndpointSessionStorage::put(self, session);
        }
        Ok(CloseAssignmentEndpointSessionsOutcome::Closed {
            local_endpoint_session_closed: closed,
        })
    }
}
