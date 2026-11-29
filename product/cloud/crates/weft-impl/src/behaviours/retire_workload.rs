//! `weft.workloads.RetireWorkload` (`PLAN.md` § Obligations, `ess/cloud/5-workloads/workloads.yaml`),
//! in the selection precedence of its contract:
//!
//! 1. `no-such-workload`: no workload of the identity;
//! 2. `not-callers-scope`: the workload's scope is not the one the caller acts in (a caller acting
//!    in no scope counts as another scope's), answered like a missing one before its state is read;
//! 3. `retired`: a `Defined` workload moves to `Retired` (`retire`), and with it, as the outcome's
//!    `affects` says, every `weft.workloads.Service` of the workload that is not `Retired` (each
//!    of its states is a `from` of the service's `retire`);
//! 4. `wrong-state` otherwise: a workload already `Retired`.
//!
//! `story:define-workload-duplicate`: the apply route retires the workloads of the release it
//! replaces with this command.

use crate::behaviour::{Context, ServiceStorage, WorkloadStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::workloads::obligations::RetireWorkloadBehavior;
use weft_types::workloads::{
    NotFound, RetireWorkload, RetireWorkloadOutcome, ServiceState, StateConflict, WorkloadRetired,
    WorkloadState,
};

use crate::Ports;

impl RetireWorkloadBehavior for Ports {
    fn retire_workload(
        &mut self,
        input: RetireWorkload,
    ) -> Result<RetireWorkloadOutcome, UnmetObligation> {
        let Some(mut workload) = WorkloadStorage::get(self, &input.workload_id) else {
            return Ok(RetireWorkloadOutcome::NoSuchWorkload { error: NotFound });
        };
        if Context::caller_scope_id(self).as_ref() != Some(&workload.data.scope_id) {
            return Ok(RetireWorkloadOutcome::NotCallersScope { error: NotFound });
        }
        if workload.state != WorkloadState::Defined {
            return Ok(RetireWorkloadOutcome::WrongState {
                error: StateConflict,
            });
        }
        workload.state = WorkloadState::Retired;
        WorkloadStorage::put(self, workload);
        for mut service in ServiceStorage::list(self).into_iter().filter(|service| {
            service.data.workload_id == input.workload_id && service.state != ServiceState::Retired
        }) {
            service.state = ServiceState::Retired;
            ServiceStorage::put(self, service);
        }
        Ok(RetireWorkloadOutcome::Retired {
            workload_retired: WorkloadRetired {
                workload_id: input.workload_id,
            },
        })
    }
}
