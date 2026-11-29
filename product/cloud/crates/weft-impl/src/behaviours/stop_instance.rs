//! `weft.workloads.StopInstance` (`PLAN.md` § Obligations, `ess/4-applications/workloads.yaml`),
//! in the selection precedence of its contract:
//!
//! 1. `no-such-instance`: no instance of the identity;
//! 2. `withdrawn`: a `Pending` instance, which no node holds, moves to `Exited` (`withdraw`) with
//!    `desired: Stop`, and `InstanceWithdrawn` names its workload, service and replica index;
//! 3. `stop-asked`: a `Scheduled`, `Starting`, `Running` or `Paused` instance keeps its state and
//!    gets `desired: Stop` (the node reports its end);
//! 4. `ended` otherwise: an instance that already ended (`Exited`, `Failed`, `Evicted`).
//!
//! `story:define-workload-duplicate`: the apply route stops the instances of the workloads of the
//! release it replaces with this command.

use crate::behaviour::InstanceStorage;
use weft_types::obligation::UnmetObligation;
use weft_types::workloads::obligations::StopInstanceBehavior;
use weft_types::workloads::{
    DesiredRun, InstanceDesiredSet, InstanceState, InstanceWithdrawn, NotFound, StateConflict,
    StopInstance, StopInstanceOutcome,
};

use crate::Ports;

impl StopInstanceBehavior for Ports {
    fn stop_instance(
        &mut self,
        input: StopInstance,
    ) -> Result<StopInstanceOutcome, UnmetObligation> {
        let Some(mut instance) = InstanceStorage::get(self, &input.instance_id) else {
            return Ok(StopInstanceOutcome::NoSuchInstance { error: NotFound });
        };
        match instance.state {
            InstanceState::Pending => {
                let withdrawn = InstanceWithdrawn {
                    instance_id: input.instance_id,
                    workload_id: instance.data.workload_id.clone(),
                    service_id: instance.data.service_id.clone(),
                    replica_index: instance.data.replica_index,
                };
                instance.state = InstanceState::Exited;
                instance.data.desired = DesiredRun::Stop;
                InstanceStorage::put(self, instance);
                Ok(StopInstanceOutcome::Withdrawn {
                    instance_withdrawn: withdrawn,
                })
            }
            InstanceState::Scheduled
            | InstanceState::Starting
            | InstanceState::Running
            | InstanceState::Paused => {
                instance.data.desired = DesiredRun::Stop;
                InstanceStorage::put(self, instance);
                Ok(StopInstanceOutcome::StopAsked {
                    instance_desired_set: InstanceDesiredSet {
                        instance_id: input.instance_id,
                        desired: DesiredRun::Stop,
                    },
                })
            }
            InstanceState::Exited | InstanceState::Failed | InstanceState::Evicted => {
                Ok(StopInstanceOutcome::Ended {
                    error: StateConflict,
                })
            }
        }
    }
}
