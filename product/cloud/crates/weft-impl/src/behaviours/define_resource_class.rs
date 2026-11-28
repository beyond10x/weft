//! `weft.inventory.DefineResourceClass` (`ess/cloud/2-infrastructure/inventory.yaml`,
//! `story:slot-node-network`: the class `egress` an egress claim of an applied architecture is of),
//! in the selection precedence of its contract:
//!
//! 1. the input refusal `no-sharing-mode` (an empty `sharing`);
//! 2. the row-set guard `exists` (a class of that name, in any state);
//! 3. `defined` otherwise: an `Active` class, and `ResourceClassDefined`.

use weft_types::behaviour::ResourceClassStorage;
use weft_types::inventory::obligations::DefineResourceClassBehavior;
use weft_types::inventory::{
    ClassExists, DefineResourceClass, DefineResourceClassOutcome, NoSharingMode, ResourceClassData,
    ResourceClassDefined, ResourceClassSnapshot, ResourceClassState,
};
use weft_types::obligation::UnmetObligation;

use crate::Ports;

impl DefineResourceClassBehavior for Ports {
    fn define_resource_class(
        &mut self,
        input: DefineResourceClass,
    ) -> Result<DefineResourceClassOutcome, UnmetObligation> {
        if input.sharing.is_empty() {
            return Ok(DefineResourceClassOutcome::NoSharingMode {
                error: NoSharingMode,
            });
        }
        if ResourceClassStorage::get(self, &input.class_name).is_some() {
            return Ok(DefineResourceClassOutcome::Exists { error: ClassExists });
        }
        ResourceClassStorage::put(
            self,
            ResourceClassSnapshot {
                state: ResourceClassState::Active,
                data: ResourceClassData {
                    class_name: input.class_name.clone(),
                    category: input.category,
                    unit: input.unit,
                    divisible: input.divisible,
                    sharing: input.sharing.clone(),
                    scope: input.scope,
                    lifetime: input.lifetime,
                },
            },
        );
        Ok(DefineResourceClassOutcome::Defined {
            resource_class_defined: ResourceClassDefined {
                class_name: input.class_name,
                category: input.category,
                unit: input.unit,
                divisible: input.divisible,
                sharing: input.sharing,
                scope: input.scope,
                lifetime: input.lifetime,
            },
        })
    }
}
