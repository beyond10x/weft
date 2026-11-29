//! `weft.resources.CreateBucket` (`ess/cloud/4-resources/resources.yaml`,
//! `story:storage-unit-deletes`), in the selection precedence of its contract:
//!
//! 1. `not-callers-scope`: the input's scope is not the one the caller acts in (a caller acting in
//!    no scope counts as another scope's);
//! 2. `name-taken`: a bucket of any scope holds the name and is not `Deleted` (names are unique in
//!    the cluster, so an address never names two scopes' buckets);
//! 3. the external branch, not taken: `quota-exceeded` (usage against a quota is metering's, a
//!    higher layer; weft keeps limits only);
//! 4. `created` otherwise: a `Provisioning` bucket of the scope, and `BucketCreated`. The
//!    provisioner moves it on with `ReportBucketProvisioned`.

use crate::behaviour::{BucketStorage, Context};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::resources::obligations::CreateBucketBehavior;
use weft_types::resources::{
    BucketCreated, BucketData, BucketNameTaken, BucketSnapshot, BucketState, CreateBucket,
    CreateBucketOutcome, NotFound,
};
use weft_types::shared::BucketId;

use crate::context::mint;
use crate::Ports;

impl CreateBucketBehavior for Ports {
    fn create_bucket(
        &mut self,
        input: CreateBucket,
    ) -> Result<CreateBucketOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(CreateBucketOutcome::NotCallersScope { error: NotFound });
        }
        if BucketStorage::list(self)
            .iter()
            .any(|row| row.data.name == input.name && row.state != BucketState::Deleted)
        {
            return Ok(CreateBucketOutcome::NameTaken {
                error: BucketNameTaken,
            });
        }
        let bucket_id = BucketId(Uuid(mint()));
        BucketStorage::put(
            self,
            BucketSnapshot {
                state: BucketState::Provisioning,
                data: BucketData {
                    bucket_id: bucket_id.clone(),
                    scope_id: input.scope_id.clone(),
                    name: input.name.clone(),
                },
            },
        );
        Ok(CreateBucketOutcome::Created {
            bucket_created: BucketCreated {
                bucket_id,
                scope_id: input.scope_id,
                name: input.name,
            },
        })
    }
}
