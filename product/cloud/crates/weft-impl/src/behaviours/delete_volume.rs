//! `weft.claims.DeleteVolume` (`ess/cloud/5-workloads/claims.yaml`, `story:storage-unit-deletes`),
//! in the selection precedence of its contract:
//!
//! 1. `not-callers-scope`: the input's scope is not the one the caller acts in (a caller acting in
//!    no scope counts as another scope's);
//! 2. `no-such-volume`: no volume of the identity;
//! 3. `volume-of-other-scope`: the volume is of a scope other than the input's, answered like a
//!    missing one before its state or use is read;
//! 4. `has-writer`: the volume is `Attached`;
//! 5. `claimed`: a claim that is not `Released` names the volume;
//! 6. `read-by-a-binding`: an `Active` binding names the volume (a read-only binding leaves it
//!    `Available`);
//! 7. `cancelled` (cloudspec 3f39b49): a `Provisioning` volume moves to `Deleted` (`cancel`), and
//!    `VolumeDeleted`; a late report of its provisioner is refused `deleted-before-report`;
//! 8. `deleted`: an `Available` or `Failed` volume moves to `Deleted` (`delete`), and
//!    `VolumeDeleted`;
//! 9. `wrong-state` otherwise: a volume already `Deleted`.

use crate::behaviour::{BindingStorage, ClaimStorage, Context, VolumeStorage};
use weft_types::claims::obligations::DeleteVolumeBehavior;
use weft_types::claims::{
    BindingState, ClaimState, DeleteVolume, DeleteVolumeOutcome, NotFound, StateConflict, UnitInUse,
};
use weft_types::obligation::UnmetObligation;
use weft_types::resources::{VolumeDeleted, VolumeState};

use crate::Ports;

impl DeleteVolumeBehavior for Ports {
    fn delete_volume(
        &mut self,
        input: DeleteVolume,
    ) -> Result<DeleteVolumeOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(DeleteVolumeOutcome::NotCallersScope { error: NotFound });
        }
        let Some(mut volume) = VolumeStorage::get(self, &input.volume_id) else {
            return Ok(DeleteVolumeOutcome::NoSuchVolume { error: NotFound });
        };
        if volume.data.scope_id != input.scope_id {
            return Ok(DeleteVolumeOutcome::VolumeOfOtherScope { error: NotFound });
        }
        if volume.state == VolumeState::Attached {
            return Ok(DeleteVolumeOutcome::HasWriter { error: UnitInUse });
        }
        let named = Some(&input.volume_id);
        if ClaimStorage::list(self).iter().any(|claim| {
            claim.data.volume_id.as_ref() == named && claim.state != ClaimState::Released
        }) {
            return Ok(DeleteVolumeOutcome::Claimed { error: UnitInUse });
        }
        if BindingStorage::list(self).iter().any(|binding| {
            binding.data.volume_id.as_ref() == named && binding.state == BindingState::Active
        }) {
            return Ok(DeleteVolumeOutcome::ReadByABinding { error: UnitInUse });
        }
        if volume.state == VolumeState::Provisioning {
            volume.state = VolumeState::Deleted;
            VolumeStorage::put(self, volume);
            return Ok(DeleteVolumeOutcome::Cancelled {
                volume_deleted: VolumeDeleted {
                    volume_id: input.volume_id,
                },
            });
        }
        if !matches!(volume.state, VolumeState::Available | VolumeState::Failed) {
            return Ok(DeleteVolumeOutcome::WrongState {
                error: StateConflict,
            });
        }
        volume.state = VolumeState::Deleted;
        VolumeStorage::put(self, volume);
        Ok(DeleteVolumeOutcome::Deleted {
            volume_deleted: VolumeDeleted {
                volume_id: input.volume_id,
            },
        })
    }
}
