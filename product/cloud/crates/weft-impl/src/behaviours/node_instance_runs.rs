//! The view `weft.workloads.NodeInstanceRuns` (`ess/4-applications/workloads.yaml`,
//! `story:slot-node-process`): every instance on the node, with its workload's package kind,
//! prestart steps, stop, restart, limits, CPU priority, upgrade and identity
//! (`story:slot-node-single-rules`), read through the instance's `workload_id` (one hop). An
//! instance whose workload is not held has those fields absent. The host user and the host
//! directories and the environment files are the instance's own, with its node's deployer written in at create
//! (`story:slot-node-host-paths`).

use weft_types::behaviour::{InstanceStorage, WorkloadStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::shared::NodeId;
use weft_types::workloads::obligations::NodeInstanceRunsQuery;
use weft_types::workloads::NodeInstanceRuns;

use crate::Ports;

impl NodeInstanceRunsQuery for Ports {
    fn node_instance_runs(
        &self,
        node_id: NodeId,
    ) -> Result<Vec<NodeInstanceRuns>, UnmetObligation> {
        Ok(InstanceStorage::list(self)
            .into_iter()
            .filter(|instance| instance.data.node_id.as_ref() == Some(&node_id))
            .map(|instance| {
                let workload =
                    WorkloadStorage::get(self, &instance.data.workload_id).map(|row| row.data);
                NodeInstanceRuns {
                    instance_id: instance.data.instance_id,
                    workload_id: instance.data.workload_id,
                    package_kind: workload.as_ref().map(|workload| workload.package_kind),
                    run_as: instance.data.run_as,
                    volumes: instance.data.volumes,
                    prestart: workload
                        .as_ref()
                        .and_then(|workload| workload.prestart.clone()),
                    stop: workload.as_ref().and_then(|workload| workload.stop.clone()),
                    restart: workload
                        .as_ref()
                        .and_then(|workload| workload.restart.clone()),
                    limits: workload
                        .as_ref()
                        .and_then(|workload| workload.limits.clone()),
                    process_priority: workload
                        .as_ref()
                        .and_then(|workload| workload.process_priority.clone()),
                    environment_files: instance.data.environment_files,
                    upgrade: workload
                        .as_ref()
                        .and_then(|workload| workload.upgrade.clone()),
                    identity: workload.map(|workload| workload.identity),
                    state: instance.state,
                }
            })
            .collect())
    }
}
