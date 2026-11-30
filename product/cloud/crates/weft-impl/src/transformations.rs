//! The binding transformations the generated system owes (`weft_system::obligations`), written
//! by hand: each maps its event to the command input as the binding's `mapping:` in
//! `ess/components.yaml` declares, and fills the one member that crosses a declared conversion
//! ([`crate::conversions`]).
//!
//! - `account-opens-scope` and `sub-account-opens-scope`: the scope an account opens is named by
//!   the account's identity (`weft.shared.AccountId -> String`); the mapping names no
//!   `placement`, so the scope has none.
//! - `cluster-create-node-pool`: the infrastructure pool made for a cluster pool is named by the
//!   cluster pool's identity (`weft.shared.ClusterNodePoolId -> String`), in the event's cloud;
//!   a fixed pool (cloudspec 00cddb2) of the event's machine type, image and sizes, in the one
//!   zone of the event (`weft.shared.ZoneName -> List<weft.shared.ZoneName>`), arch `Amd64` (the
//!   OPEN at the binding), no label value, limits, instance families or taints (both empty
//!   lists cross from a text: `String -> List<String>`, `String -> List<weft.infrastructure.Taint>`).

use weft_system::obligations::{
    AccountOpensScopeTransformation, ClusterCreateNodePoolTransformation,
    SubAccountOpensScopeTransformation,
};
use weft_types::accounts::{AccountCreated, SubAccountCreated};
use weft_types::cluster::ClusterNodePoolRequested;
use weft_types::infrastructure::CreateNodePool;
use weft_types::obligation::{
    StringToListStringConversion, StringToListWeftInfrastructureTaintConversion, UnmetObligation,
    WeftSharedAccountIdToStringConversion, WeftSharedClusterNodePoolIdToStringConversion,
    WeftSharedZoneNameToListWeftSharedZoneNameConversion,
};
use weft_types::scope::OpenScope;
use weft_types::shared::CpuArch;

use crate::conversions::Conversions;

/// The binding transformations weft implements.
#[derive(Debug, Clone, Copy, Default)]
pub struct Transformations;

impl AccountOpensScopeTransformation for Transformations {
    fn account_opens_scope_input(
        &self,
        event: &AccountCreated,
    ) -> Result<OpenScope, UnmetObligation> {
        Ok(OpenScope {
            name: WeftSharedAccountIdToStringConversion::convert(
                &Conversions,
                event.account_id.clone(),
            )?,
            placement: None,
            // An account's scope is never the platform's (cloudspec 7cc0c24,
            // story:platform-scope-marker; the binding maps the literal false).
            platform: false,
            tolerations: None,
        })
    }
}

impl SubAccountOpensScopeTransformation for Transformations {
    fn sub_account_opens_scope_input(
        &self,
        event: &SubAccountCreated,
    ) -> Result<OpenScope, UnmetObligation> {
        Ok(OpenScope {
            name: WeftSharedAccountIdToStringConversion::convert(
                &Conversions,
                event.account_id.clone(),
            )?,
            placement: None,
            // An account's scope is never the platform's (cloudspec 7cc0c24,
            // story:platform-scope-marker; the binding maps the literal false).
            platform: false,
            tolerations: None,
        })
    }
}

impl ClusterCreateNodePoolTransformation for Transformations {
    fn cluster_create_node_pool_input(
        &self,
        event: &ClusterNodePoolRequested,
    ) -> Result<CreateNodePool, UnmetObligation> {
        Ok(CreateNodePool {
            name: WeftSharedClusterNodePoolIdToStringConversion::convert(
                &Conversions,
                event.cluster_node_pool_id.clone(),
            )?,
            label_value: None,
            cloud_id: event.cloud_id.clone(),
            zones: WeftSharedZoneNameToListWeftSharedZoneNameConversion::convert(
                &Conversions,
                event.zone.clone(),
            )?,
            autoscaled: false,
            instance_families: StringToListStringConversion::convert(
                &Conversions,
                event.machine_type.clone(),
            )?,
            arch: CpuArch::Amd64,
            limits: None,
            taints: StringToListWeftInfrastructureTaintConversion::convert(
                &Conversions,
                event.name.clone(),
            )?,
            machine_type: Some(event.machine_type.clone()),
            image: event.image.clone(),
            min_size: event.min_size,
            max_size: event.max_size,
        })
    }
}
