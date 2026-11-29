//! `weft.claims.DeleteFilesystem` (`ess/cloud/5-workloads/claims.yaml`,
//! `story:storage-unit-deletes`), in the selection precedence of its contract:
//!
//! 1. `not-callers-scope`: the input's scope is not the one the caller acts in (a caller acting in
//!    no scope counts as another scope's);
//! 2. `no-such-filesystem`: no filesystem of the identity;
//! 3. `filesystem-of-other-scope`: the filesystem is of a scope other than the input's, answered
//!    like a missing one before its use or state is read;
//! 4. `claimed`: a claim that is not `Released` names the filesystem;
//! 5. `deleted`: an `Available` or `Failed` filesystem moves to `Deleted` (`delete`), and
//!    `FilesystemDeleted`;
//! 6. `wrong-state` otherwise: a filesystem `Provisioning` or already `Deleted`.

use crate::behaviour::{ClaimStorage, Context, FilesystemStorage};
use weft_types::claims::obligations::DeleteFilesystemBehavior;
use weft_types::claims::{
    ClaimState, DeleteFilesystem, DeleteFilesystemOutcome, NotFound, StateConflict, UnitInUse,
};
use weft_types::obligation::UnmetObligation;
use weft_types::resources::{FilesystemDeleted, FilesystemState};

use crate::Ports;

impl DeleteFilesystemBehavior for Ports {
    fn delete_filesystem(
        &mut self,
        input: DeleteFilesystem,
    ) -> Result<DeleteFilesystemOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(DeleteFilesystemOutcome::NotCallersScope { error: NotFound });
        }
        let Some(mut filesystem) = FilesystemStorage::get(self, &input.filesystem_id) else {
            return Ok(DeleteFilesystemOutcome::NoSuchFilesystem { error: NotFound });
        };
        if filesystem.data.scope_id != input.scope_id {
            return Ok(DeleteFilesystemOutcome::FilesystemOfOtherScope { error: NotFound });
        }
        let named = Some(&input.filesystem_id);
        if ClaimStorage::list(self).iter().any(|claim| {
            claim.data.filesystem_id.as_ref() == named && claim.state != ClaimState::Released
        }) {
            return Ok(DeleteFilesystemOutcome::Claimed { error: UnitInUse });
        }
        if !matches!(
            filesystem.state,
            FilesystemState::Available | FilesystemState::Failed
        ) {
            return Ok(DeleteFilesystemOutcome::WrongState {
                error: StateConflict,
            });
        }
        filesystem.state = FilesystemState::Deleted;
        FilesystemStorage::put(self, filesystem);
        Ok(DeleteFilesystemOutcome::Deleted {
            filesystem_deleted: FilesystemDeleted {
                filesystem_id: input.filesystem_id,
            },
        })
    }
}
