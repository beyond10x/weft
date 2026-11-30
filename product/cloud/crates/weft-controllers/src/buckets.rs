//! The provisioner of buckets (`story:ports-cloud-objects-local`): the cluster-wide bucket's
//! provisioner of `weft.resources.Bucket` (`ess/cloud/4-resources/resources.yaml`), as
//! ControlPlane, over the port `objects` the control host serves ([`weft_impl::Ports::objects`]).
//! Without the port the step sends nothing.
//!
//! Each bucket, in the order of its identity:
//!
//! - `Provisioning`: made in the port ([`Objects::create_bucket`], keyed by `bucket_id`, so a
//!   bucket made before a restart is made again as a no-op), then
//!   `weft.resources.ReportBucketProvisioned` result `Ready` (its `object_count` reads 0). A port
//!   that refuses the bucket for good (`NameTaken`, `QuotaExceeded`, `NotServed`, `Invalid`) is
//!   reported result `Failed` with the refusal as the reason; `Unavailable` sends nothing and the
//!   bucket is tried again.
//! - `Available`: its keys counted ([`Objects::list`]) and `weft.resources.ReportBucketObjects`
//!   sent whenever the count differs from the bucket's `object_count`, so
//!   `weft.claims.DeleteBucket` reads the count it answers `not-empty` from. A bucket the port
//!   does not answer for is not reported: absence is never a count of 0.
//! - `Deleted`: removed from the port ([`Objects::delete_bucket`]). A bucket the port no longer
//!   holds is done; one that holds an object written after its last count stays in the port (the
//!   port removes no object), and the step tries again.
//!
//! A bucket whose command answered another outcome than the one sent for waits before its next
//! attempt ([`crate::waits`]), from one tick doubling up to 32.

use serde_json::json;
use weft_impl::behaviour::BucketStorage;
use weft_impl::System;
use weft_platform::cloud::{Objects, ObjectsRefusal};
use weft_types::actor::Actor;
use weft_types::resources::BucketState;

use crate::waits::Waits;
use crate::{outcome, send, Context, Sent};

/// The command that records a bucket made in the port.
pub const REPORT_BUCKET_PROVISIONED: &str = "weft.resources.ReportBucketProvisioned";

/// The command that records the objects a bucket holds.
pub const REPORT_BUCKET_OBJECTS: &str = "weft.resources.ReportBucketObjects";

/// The step's name in the table of waits.
pub const STEP: &str = "buckets";

/// What the step does with one bucket this tick.
enum Work {
    /// `ReportBucketProvisioned` with this input; it answers this outcome when it goes through.
    Report(serde_json::Value, &'static str, &'static str),
    /// Nothing to send.
    Nothing,
}

/// One pass over the buckets: the commands sent. Ports without `objects` send nothing.
pub fn tick(system: &mut System, context: &Context<'_>) -> Vec<Sent> {
    let Some(objects) = context.ports.objects() else {
        return Vec::new();
    };
    let mut buckets = BucketStorage::list(context.ports);
    buckets.retain(|bucket| {
        matches!(
            bucket.state,
            BucketState::Provisioning | BucketState::Available | BucketState::Deleted
        )
    });
    buckets.sort_by(|a, b| a.data.bucket_id.0 .0.cmp(&b.data.bucket_id.0 .0));
    let subjects: Vec<String> = buckets
        .iter()
        .filter(|bucket| bucket.state != BucketState::Deleted)
        .map(|bucket| bucket.data.bucket_id.0 .0.clone())
        .collect();
    let mut waits = Waits::load(context.ports.store(), STEP, &subjects);
    let mut sent = Vec::new();
    for bucket in &buckets {
        let id = bucket.data.bucket_id.0 .0.as_str();
        let work = match bucket.state {
            BucketState::Provisioning => provision(objects.as_ref(), id),
            BucketState::Available => count(objects.as_ref(), id, bucket.data.object_count),
            _ => {
                remove(objects.as_ref(), id);
                Work::Nothing
            }
        };
        let Work::Report(input, command, expected) = work else {
            continue;
        };
        if !waits.due(id) {
            continue;
        }
        let answer = send(system, command, Actor::ControlPlane, &input);
        if outcome(&answer).as_deref() == Some(expected) {
            waits.succeeded(id);
        } else {
            waits.failed(id);
        }
        sent.push(answer);
    }
    sent
}

/// The bucket `id` made in the port, and the report of the outcome.
fn provision(objects: &dyn Objects, id: &str) -> Work {
    match objects.create_bucket(id) {
        Ok(()) => Work::Report(
            json!({"bucket_id": id, "result": "Ready", "reason": null}),
            REPORT_BUCKET_PROVISIONED,
            "provisioned",
        ),
        Err(ObjectsRefusal::Unavailable { .. }) => Work::Nothing,
        Err(refusal) => Work::Report(
            json!({"bucket_id": id, "result": "Failed", "reason": refusal.to_string()}),
            REPORT_BUCKET_PROVISIONED,
            "failed",
        ),
    }
}

/// The report of the objects of the bucket `id`, when the port's count differs from `last`.
fn count(objects: &dyn Objects, id: &str, last: Option<i64>) -> Work {
    let Ok(keys) = objects.list(id, "") else {
        return Work::Nothing;
    };
    let Ok(count) = i64::try_from(keys.len()) else {
        return Work::Nothing;
    };
    if last == Some(count) {
        return Work::Nothing;
    }
    Work::Report(
        json!({"bucket_id": id, "object_count": count}),
        REPORT_BUCKET_OBJECTS,
        "recorded",
    )
}

/// The bucket `id` removed from the port, when the port holds it and it is empty.
fn remove(objects: &dyn Objects, id: &str) {
    if objects.is_empty(id) == Ok(true) {
        let _ = objects.delete_bucket(id);
    }
}
