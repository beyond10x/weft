//! `weft.inventory.ReportDevice` (`ess/cloud/2-infrastructure/inventory.yaml`,
//! `story:node-gpu-facts`: the node agent reports the host's GPUs), in the selection precedence of
//! its contract:
//!
//! 1. the missing references, in the declaration order of their `exists: false` branches:
//!    `unknown-class` (no `ResourceClass` of `class_name`), `parent-missing` and
//!    `interconnect-missing` (no `Device` of the identity given). An absent `parent_device_id` or
//!    `interconnect_id` names no row and refuses nothing;
//! 2. the predicate refusals, in declaration order: `known` (a device of this node with this
//!    hardware id that is not `Removed`), `class-retired`, `parent-not-sliced` (the parent is not
//!    `Sliced` or is on another node), `interconnect-elsewhere` (the interconnect is on another
//!    node);
//! 3. `reported` otherwise: a new device in `Wiping`, the state a new device starts in, and
//!    `DeviceReported`.

use weft_types::behaviour::{DeviceStorage, ResourceClassStorage};
use weft_types::inventory::obligations::ReportDeviceBehavior;
use weft_types::inventory::{
    ClassRetired, DeviceData, DeviceKnown, DeviceReported, DeviceSnapshot, DeviceState,
    ParentNotSliced, ReportDevice, ReportDeviceOutcome, ResourceClassState, UnknownClass,
    UnknownInterconnect,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::DeviceId;

use crate::context::mint;
use crate::Ports;

impl ReportDeviceBehavior for Ports {
    fn report_device(
        &mut self,
        input: ReportDevice,
    ) -> Result<ReportDeviceOutcome, UnmetObligation> {
        let Some(class) = ResourceClassStorage::get(self, &input.class_name) else {
            return Ok(ReportDeviceOutcome::UnknownClass {
                error: UnknownClass,
            });
        };
        let parent = match &input.parent_device_id {
            Some(id) => match DeviceStorage::get(self, id) {
                Some(parent) => Some(parent),
                None => {
                    return Ok(ReportDeviceOutcome::ParentMissing {
                        error: ParentNotSliced,
                    })
                }
            },
            None => None,
        };
        let interconnect = match &input.interconnect_id {
            Some(id) => match DeviceStorage::get(self, id) {
                Some(interconnect) => Some(interconnect),
                None => {
                    return Ok(ReportDeviceOutcome::InterconnectMissing {
                        error: UnknownInterconnect,
                    })
                }
            },
            None => None,
        };
        if DeviceStorage::list(self).iter().any(|row| {
            row.data.node_id == input.node_id
                && row.data.hardware_id == input.hardware_id
                && row.state != DeviceState::Removed
        }) {
            return Ok(ReportDeviceOutcome::Known { error: DeviceKnown });
        }
        if class.state == ResourceClassState::Retired {
            return Ok(ReportDeviceOutcome::ClassRetired {
                error: ClassRetired,
            });
        }
        if parent.is_some_and(|parent| {
            parent.state != DeviceState::Sliced || parent.data.node_id != input.node_id
        }) {
            return Ok(ReportDeviceOutcome::ParentNotSliced {
                error: ParentNotSliced,
            });
        }
        if interconnect.is_some_and(|interconnect| interconnect.data.node_id != input.node_id) {
            return Ok(ReportDeviceOutcome::InterconnectElsewhere {
                error: UnknownInterconnect,
            });
        }
        let device_id = DeviceId(Uuid(mint()));
        DeviceStorage::put(
            self,
            DeviceSnapshot {
                state: DeviceState::Wiping,
                data: DeviceData {
                    device_id: device_id.clone(),
                    node_id: input.node_id.clone(),
                    class_name: input.class_name.clone(),
                    hardware_id: input.hardware_id.clone(),
                    vendor: input.vendor.clone(),
                    model: input.model.clone(),
                    memory_bytes: input.memory_bytes,
                    driver_version: input.driver_version,
                    parent_device_id: input.parent_device_id,
                    interconnect_id: input.interconnect_id,
                },
            },
        );
        Ok(ReportDeviceOutcome::Reported {
            device_reported: DeviceReported {
                device_id,
                node_id: input.node_id,
                class_name: input.class_name,
                hardware_id: input.hardware_id,
                vendor: input.vendor,
                model: input.model,
            },
        })
    }
}
