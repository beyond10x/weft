//! `weft.claims.DeleteBucket` (`ess/cloud/5-workloads/claims.yaml`, `story:storage-unit-deletes`),
//! in the selection precedence of its contract:
//!
//! 1. `not-callers-scope`: the input's scope is not the one the caller acts in (a caller acting in
//!    no scope counts as another scope's);
//! 2. `no-such-bucket`: no bucket of the identity;
//! 3. `bucket-of-other-scope`: the bucket is of a scope other than the input's, answered like a
//!    missing one before its use, contents or state is read;
//! 4. `claimed`: a claim that is not `Released` names the bucket;
//! 5. the external branch, not taken: `not-empty` (the objects are data of an object store, which
//!    weft does not model as rows and no port of this system reports yet);
//! 6. `deleted`: an `Available` or `Failed` bucket moves to `Deleted` (`delete`), and
//!    `BucketDeleted`;
//! 7. `wrong-state` otherwise: a bucket `Provisioning` or already `Deleted`.

use crate::behaviour::{BucketStorage, ClaimStorage, Context};
use weft_types::claims::obligations::DeleteBucketBehavior;
use weft_types::claims::{
    ClaimState, DeleteBucket, DeleteBucketOutcome, NotFound, StateConflict, UnitInUse,
};
use weft_types::obligation::UnmetObligation;
use weft_types::resources::{BucketDeleted, BucketState};

use crate::Ports;

impl DeleteBucketBehavior for Ports {
    fn delete_bucket(
        &mut self,
        input: DeleteBucket,
    ) -> Result<DeleteBucketOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(DeleteBucketOutcome::NotCallersScope { error: NotFound });
        }
        let Some(mut bucket) = BucketStorage::get(self, &input.bucket_id) else {
            return Ok(DeleteBucketOutcome::NoSuchBucket { error: NotFound });
        };
        if bucket.data.scope_id != input.scope_id {
            return Ok(DeleteBucketOutcome::BucketOfOtherScope { error: NotFound });
        }
        let named = Some(&input.bucket_id);
        if ClaimStorage::list(self).iter().any(|claim| {
            claim.data.bucket_id.as_ref() == named && claim.state != ClaimState::Released
        }) {
            return Ok(DeleteBucketOutcome::Claimed { error: UnitInUse });
        }
        if !matches!(bucket.state, BucketState::Available | BucketState::Failed) {
            return Ok(DeleteBucketOutcome::WrongState {
                error: StateConflict,
            });
        }
        bucket.state = BucketState::Deleted;
        BucketStorage::put(self, bucket);
        Ok(DeleteBucketOutcome::Deleted {
            bucket_deleted: BucketDeleted {
                bucket_id: input.bucket_id,
            },
        })
    }
}
