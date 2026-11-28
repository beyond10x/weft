//! `weft.workloads.RecordPortObservations` (`ess/4-applications/workloads.yaml`,
//! `story:slot-node-network`), sent by the node agent once the processes of an instance run and
//! it read which of the instance's planned ports they serve, in the selection precedence of its
//! contract:
//!
//! 1. the row the input names: `no-such-instance`;
//! 2. the present-related refusal `wrong-node` (the instance is on no node, or on another);
//! 3. `ports-ready` for a `Running` instance with health `Starting` none of whose processes
//!    declares a `Ready` check, when no observation is `PortNotObserved`: the observations are
//!    recorded, it reads health `Ready` and `ready`, and `InstancePortsObserved` and
//!    `InstanceReady` are published;
//! 4. `recorded` for a `Starting` or `Running` instance otherwise: the observations replace the
//!    ones recorded before, its health as it was, and `InstancePortsObserved`;
//! 5. `wrong-state` from any other state.

use weft_types::behaviour::InstanceStorage;
use weft_types::obligation::UnmetObligation;
use weft_types::workloads::obligations::RecordPortObservationsBehavior;
use weft_types::workloads::{
    CheckRole, InstanceHealth, InstancePortsObserved, InstanceReady, InstanceState, NotFound,
    PortObservationOutcome, RecordPortObservations, RecordPortObservationsOutcome, StateConflict,
    WrongNode,
};

use crate::Ports;

impl RecordPortObservationsBehavior for Ports {
    fn record_port_observations(
        &mut self,
        input: RecordPortObservations,
    ) -> Result<RecordPortObservationsOutcome, UnmetObligation> {
        let Some(mut instance) = InstanceStorage::get(self, &input.instance_id) else {
            return Ok(RecordPortObservationsOutcome::NoSuchInstance { error: NotFound });
        };
        if instance.data.node_id.as_ref() != Some(&input.node_id) {
            return Ok(RecordPortObservationsOutcome::WrongNode { error: WrongNode });
        }
        if !matches!(
            instance.state,
            InstanceState::Starting | InstanceState::Running
        ) {
            return Ok(RecordPortObservationsOutcome::WrongState {
                error: StateConflict,
            });
        }
        let ready_check = instance.data.processes.iter().any(|process| {
            process
                .checks
                .iter()
                .any(|check| check.role == CheckRole::Ready)
        });
        let all_observed = input
            .observations
            .iter()
            .all(|observation| observation.outcome != PortObservationOutcome::PortNotObserved);
        let ready = instance.state == InstanceState::Running
            && instance.data.health == InstanceHealth::Starting
            && !ready_check
            && all_observed;
        instance.data.port_observations = Some(input.observations.clone());
        if ready {
            instance.data.health = InstanceHealth::Ready;
            instance.data.ready = true;
        }
        let workload_id = instance.data.workload_id.clone();
        InstanceStorage::put(self, instance);
        let instance_ports_observed = InstancePortsObserved {
            instance_id: input.instance_id.clone(),
            observations: input.observations,
        };
        Ok(if ready {
            RecordPortObservationsOutcome::PortsReady {
                instance_ports_observed,
                instance_ready: InstanceReady {
                    instance_id: input.instance_id,
                    workload_id,
                },
            }
        } else {
            RecordPortObservationsOutcome::Recorded {
                instance_ports_observed,
            }
        })
    }
}
