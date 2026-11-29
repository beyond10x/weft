//! `weft.node.StopAssignmentProcesses` (`ess/5-runtime/node.yaml`), invoked by the hand-run
//! binding `node-stop-processes-on-release` on `weft.nodes.AssignmentReleased`
//! (`story:release-assignment-closes-sessions`) and by the hand-run `node-stop-processes-on-end`
//! on `weft.nodes.AssignmentEnded` (`story:failed-instance-releases-placement`). Its outcomes, in their order:
//!
//! - `none-running`: no `weft.node.LocalProcess` of the assignment outside `Stopped`; refused with
//!   `weft.node.ProcessNotRunning`, nothing changes;
//! - `stopped`: each such process moves to `Stopped` (`stop`, which sets no field);
//!   `LocalProcessStopped` names the first in the order the storage port lists them.
//!
//! The node agent stops the process itself when it sees the release, and its own
//! `weft.node.StopProcess` then answers `already-stopped`, which it takes as done.
//!
//! OPEN (ESS): the outcome carries one `LocalProcessStopped` (ESS 0.99.2 generates one member for
//! `each: changed`), so an assignment with several processes stops them all and names the first.

use crate::behaviour::LocalProcessStorage;
use weft_types::node::obligations::StopAssignmentProcessesBehavior;
use weft_types::node::{
    LocalProcessState, LocalProcessStopped, ProcessNotRunning, StopAssignmentProcesses,
    StopAssignmentProcessesOutcome,
};
use weft_types::obligation::UnmetObligation;

use crate::Ports;

impl StopAssignmentProcessesBehavior for Ports {
    fn stop_assignment_processes(
        &mut self,
        input: StopAssignmentProcesses,
    ) -> Result<StopAssignmentProcessesOutcome, UnmetObligation> {
        let running: Vec<_> = LocalProcessStorage::list(self)
            .into_iter()
            .filter(|process| {
                process.data.assignment_id == input.assignment_id
                    && process.state != LocalProcessState::Stopped
            })
            .collect();
        let Some(first) = running.first() else {
            return Ok(StopAssignmentProcessesOutcome::NoneRunning {
                error: ProcessNotRunning,
            });
        };
        let stopped = LocalProcessStopped {
            local_process_id: first.data.local_process_id.clone(),
            node_id: first.data.node_id.clone(),
            instance_id: first.data.instance_id.clone(),
            process: first.data.process.clone(),
        };
        for mut process in running {
            process.state = LocalProcessState::Stopped;
            LocalProcessStorage::put(self, process);
        }
        Ok(StopAssignmentProcessesOutcome::Stopped {
            local_process_stopped: stopped,
        })
    }
}
