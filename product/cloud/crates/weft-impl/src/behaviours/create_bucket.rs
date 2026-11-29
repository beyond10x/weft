//! `weft.resources.CreateBucket` (`ess/cloud/4-resources/resources.yaml`,
//! `story:storage-unit-deletes`), in the selection precedence of its contract:
//!
//! 1. `not-callers-scope`: the input's scope is not the one the caller acts in (a caller acting in
//!    no scope counts as another scope's);
//! 2. `name-not-admitted` (cloudspec 3f39b49): the name is empty, longer than 63 characters, or
//!    holds a character other than a lower-case ASCII letter, a digit, `-` or `.`;
//! 3. `name-taken`: a bucket of any scope holds the name and is not `Deleted` (names are unique in
//!    the cluster, so an address never names two scopes' buckets);
//! 4. the external branch, not taken: `quota-exceeded` (usage against a quota is metering's, a
//!    higher layer; weft keeps limits only);
//! 5. `created` otherwise: a `Provisioning` bucket of the scope, and `BucketCreated`. The
//!    provisioner moves it on with `ReportBucketProvisioned`.

use crate::behaviour::{BucketStorage, Context};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::resources::obligations::CreateBucketBehavior;
use weft_types::resources::{
    BucketCreated, BucketData, BucketNameNotAdmitted, BucketNameTaken, BucketSnapshot, BucketState,
    CreateBucket, CreateBucketOutcome, NotFound,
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
        if !admitted(&input.name) {
            return Ok(CreateBucketOutcome::NameNotAdmitted {
                error: BucketNameNotAdmitted,
            });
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
                    object_count: None,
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

/// A bucket name the contract admits: 1 to 63 characters, each a lower-case ASCII letter, a digit,
/// `-` or `.`. A character past ASCII makes the byte length differ from the character count,
/// which the contract refuses as well.
fn admitted(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'.'
        })
}
