//! `weft.infrastructure.CreateNodePool` (`PLAN.md` § Obligations,
//! `ess/cloud/2-infrastructure/infrastructure.yaml`), in declaration order: `negative-size`,
//! `min-above-max`, `unknown-zone` (a zone of the list no row carries), `zone-retired` (a zone of
//! the list is retired), `created` otherwise, in the named cloud with the pool's zones, form,
//! arch and taints as sent and its minimum as desired size. The blocks keep no `requested_for`:
//! a second delivery of one `ClusterNodePoolRequested` makes a second pool (OPEN at the binding
//! `cluster-create-node-pool`). Neither an unknown cloud nor a zone of another cloud is refused
//! (the OPEN beside the command).

use crate::behaviour::{NodePoolStorage, ZoneStorage};
use weft_types::infrastructure::obligations::CreateNodePoolBehavior;
use weft_types::infrastructure::{
    CreateNodePool, CreateNodePoolOutcome, InvalidPoolSize, NodePoolCreated, NodePoolData,
    NodePoolSnapshot, NodePoolState, UnknownZone, ZoneState,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::NodePoolId;

use crate::context::mint;
use crate::Ports;

impl CreateNodePoolBehavior for Ports {
    fn create_node_pool(
        &mut self,
        input: CreateNodePool,
    ) -> Result<CreateNodePoolOutcome, UnmetObligation> {
        if input.min_size < 0 {
            return Ok(CreateNodePoolOutcome::NegativeSize {
                error: InvalidPoolSize,
            });
        }
        if input.min_size > input.max_size {
            return Ok(CreateNodePoolOutcome::MinAboveMax {
                error: InvalidPoolSize,
            });
        }
        let zones: Vec<_> = input
            .zones
            .iter()
            .map(|zone| ZoneStorage::get(self, zone))
            .collect();
        if zones.iter().any(Option::is_none) {
            return Ok(CreateNodePoolOutcome::UnknownZone { error: UnknownZone });
        }
        if zones
            .iter()
            .flatten()
            .any(|zone| zone.state == ZoneState::Retired)
        {
            return Ok(CreateNodePoolOutcome::ZoneRetired { error: UnknownZone });
        }
        let node_pool_id = NodePoolId(Uuid(mint()));
        NodePoolStorage::put(
            self,
            NodePoolSnapshot {
                state: NodePoolState::Active,
                data: NodePoolData {
                    node_pool_id: node_pool_id.clone(),
                    cloud_id: input.cloud_id.clone(),
                    name: input.name.clone(),
                    label_value: input.label_value.clone(),
                    zones: input.zones.clone(),
                    autoscaled: input.autoscaled,
                    instance_families: input.instance_families.clone(),
                    arch: input.arch,
                    limits: input.limits.clone(),
                    taints: input.taints.clone(),
                    machine_type: input.machine_type.clone(),
                    image: input.image.clone(),
                    min_size: input.min_size,
                    max_size: input.max_size,
                    desired_size: input.min_size,
                    machine_failure: None,
                },
            },
        );
        Ok(CreateNodePoolOutcome::Created {
            node_pool_created: NodePoolCreated {
                node_pool_id,
                cloud_id: input.cloud_id,
                name: input.name,
                label_value: input.label_value,
                zones: input.zones,
                autoscaled: input.autoscaled,
                instance_families: input.instance_families,
                arch: input.arch,
                limits: input.limits,
                taints: input.taints,
                machine_type: input.machine_type,
                image: input.image,
                min_size: input.min_size,
                max_size: input.max_size,
            },
        })
    }
}
