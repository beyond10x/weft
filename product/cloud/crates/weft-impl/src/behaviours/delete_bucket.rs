//! `weft.claims.DeleteBucket` (`ess/cloud/5-workloads/claims.yaml`, `story:storage-unit-deletes`,
//! cloudspec 3f39b49 `story:groups-and-storage-gaps`), in the selection precedence of its
//! contract:
//!
//! 1. `not-callers-scope`: the input's scope is not the one the caller acts in (a caller acting in
//!    no scope counts as another scope's);
//! 2. `no-such-bucket`: no bucket of the identity;
//! 3. `bucket-of-other-scope`: the bucket is of a scope other than the input's, answered like a
//!    missing one before its use, contents or state is read;
//! 4. `claimed`: a claim that is not `Released` names the bucket;
//! 5. `held-by-a-binding`: an `Active` binding holds the bucket (`BindClaim` copies it from the
//!    claim), whatever the state of its claim;
//! 6. `not-empty`: the bucket's last reported object count (`ReportBucketProvisioned` sets 0,
//!    `ReportBucketObjects` the count) is above 0;
//! 7. `count-unknown`: an `Available` bucket with no count (one stored before the field); a
//!    `Provisioning` bucket holds no object and a `Failed` one was never made;
//! 8. `cancelled`: a `Provisioning` bucket moves to `Deleted` (`cancel`), and `BucketDeleted`; a
//!    late report of its provisioner is refused `deleted-before-report`;
//! 9. `deleted`: an `Available` or `Failed` bucket moves to `Deleted` (`delete`), and
//!    `BucketDeleted`;
//! 10. `wrong-state` otherwise: a bucket already `Deleted`.

use crate::behaviour::{BindingStorage, BucketStorage, ClaimStorage, Context};
use weft_types::claims::obligations::DeleteBucketBehavior;
use weft_types::claims::{
    BindingState, BucketCountUnknown, BucketNotEmpty, ClaimState, DeleteBucket,
    DeleteBucketOutcome, NotFound, StateConflict, UnitInUse,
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
        if BindingStorage::list(self).iter().any(|binding| {
            binding.data.bucket_id.as_ref() == named && binding.state == BindingState::Active
        }) {
            return Ok(DeleteBucketOutcome::HeldByABinding { error: UnitInUse });
        }
        match bucket.data.object_count {
            Some(count) if count > 0 => {
                return Ok(DeleteBucketOutcome::NotEmpty {
                    error: BucketNotEmpty,
                })
            }
            None if bucket.state == BucketState::Available => {
                return Ok(DeleteBucketOutcome::CountUnknown {
                    error: BucketCountUnknown,
                })
            }
            _ => {}
        }
        let cancelled = match bucket.state {
            BucketState::Provisioning => true,
            BucketState::Available | BucketState::Failed => false,
            _ => {
                return Ok(DeleteBucketOutcome::WrongState {
                    error: StateConflict,
                })
            }
        };
        bucket.state = BucketState::Deleted;
        BucketStorage::put(self, bucket);
        let bucket_deleted = BucketDeleted {
            bucket_id: input.bucket_id,
        };
        Ok(if cancelled {
            DeleteBucketOutcome::Cancelled { bucket_deleted }
        } else {
            DeleteBucketOutcome::Deleted { bucket_deleted }
        })
    }
}
