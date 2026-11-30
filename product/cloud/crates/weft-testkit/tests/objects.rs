//! The port `objects` behind the control host (`story:ports-cloud-objects-local`): with
//! `--objects <dir>` the `local` adapter keeps the buckets in a directory of their own, and the
//! provisioner, a step of every tick, makes each `Provisioning` bucket there and reports it
//! (`weft.resources.ReportBucketProvisioned`), reports the objects a bucket holds whenever the
//! count differs from the last one (`weft.resources.ReportBucketObjects`), and removes a `Deleted`
//! bucket from the directory. `weft.claims.DeleteBucket` reads that count (`not-empty`).
//!
//! The control host is the test build; the test reaches the directory through an adapter of its
//! own on the same path, as an operator's tool would. No network beyond loopback.

use serde_json::{json, Value};
use weft_impl::context::mint;
use weft_platform::cloud::{Objects, ObjectsRefusal, Put};
use weft_platform::local::objects::LocalObjects;
use weft_testkit::steps::DEPLOYER;
use weft_testkit::ControlHost;

use crate::host_paths::wait_until;

const CREATE_BUCKET: &str = "weft.resources.CreateBucket";
const DELETE_BUCKET: &str = "weft.claims.DeleteBucket";
const BUCKETS: &str = "weft.resources.Buckets";

/// The control host, its scope and the caller acting in it.
struct World {
    host: ControlHost,
    scope: String,
    caller: Value,
}

impl World {
    /// `command` as Deployer acting in the world's scope: the body, which answers `outcome`.
    fn answers(&self, command: &str, input: &Value, outcome: &str) -> Value {
        let answer = self
            .host
            .client()
            .command(command, DEPLOYER, self.caller.clone(), input.clone())
            .expect("the control host answers");
        assert_eq!(
            answer.body["outcome"],
            json!(outcome),
            "{command} {input}: {} {}",
            answer.status,
            answer.body
        );
        answer.body
    }

    /// A bucket named `name` made by `CreateBucket`: its identity.
    fn create_bucket(&self, name: &str) -> String {
        let body = self.answers(
            CREATE_BUCKET,
            &json!({"scope_id": self.scope, "name": name}),
            "created",
        );
        body["published"][0]["payload"]["bucket_id"]
            .as_str()
            .unwrap_or_else(|| panic!("no bucket_id in {body}"))
            .to_owned()
    }

    /// The row of the bucket `id` in the view `Buckets` of the world's scope.
    fn bucket(&self, id: &str) -> Value {
        let answer = self
            .host
            .client()
            .view(BUCKETS, &[("scope_id", &self.scope)])
            .expect("the control host answers");
        assert_eq!(answer.status, 200, "{}", answer.body);
        answer.body["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["bucket_id"] == json!(id))
            .cloned()
            .unwrap_or_else(|| panic!("no bucket {id} in {}", answer.body))
    }

    /// Waits until the bucket `id` reads `state` with the object count `count`.
    fn wait_for(&self, id: &str, state: &str, count: Value) {
        wait_until(
            &format!("bucket {id} does not read {state} with object_count {count}"),
            || self.bucket(id).to_string(),
            || {
                let row = self.bucket(id);
                row["state"] == json!(state) && row["object_count"] == count
            },
        );
    }
}

/// Acceptance 1: two buckets made by `CreateBucket` are made in the port and read `Available`;
/// an object put into the first through the port is counted, so `DeleteBucket` of the first
/// answers `not-empty` and it stays `Available`, while the second is deleted and then removed from
/// the port (`is_empty` answers `NotFound`); once the first's object is gone from the port's
/// directory its count reads 0.
#[test]
fn delete_bucket_refuses_a_bucket_holding_an_object() {
    let host = ControlHost::start_with(&["--objects", "{dir}/objects"]);
    let scope = mint();
    let caller = json!({"tenant_id": mint(), "principal_id": mint(), "scope_id": scope});
    let w = World {
        host,
        scope,
        caller,
    };
    let port = LocalObjects::open(&w.host.dir().join("objects")).expect("the adapter opens");

    let first = w.create_bucket("photos");
    let second = w.create_bucket("scratch");
    w.wait_for(&first, "Available", json!(0));
    w.wait_for(&second, "Available", json!(0));
    assert_eq!(port.is_empty(&first), Ok(true));
    assert_eq!(port.is_empty(&second), Ok(true));

    let key = "2026/11/beach.jpg";
    assert_eq!(port.put(&first, key, b"not a photo"), Ok(Put::Stored));
    w.wait_for(&first, "Available", json!(1));

    let refused = w.answers(
        DELETE_BUCKET,
        &json!({"bucket_id": first, "scope_id": w.scope}),
        "not-empty",
    );
    assert_eq!(
        refused["error"],
        json!("weft.claims.BucketNotEmpty"),
        "{refused}"
    );
    assert_eq!(w.bucket(&first)["state"], json!("Available"));

    let deleted = w.answers(
        DELETE_BUCKET,
        &json!({"bucket_id": second, "scope_id": w.scope}),
        "deleted",
    );
    assert_eq!(
        deleted["published"][0]["event"],
        json!("weft.resources.BucketDeleted"),
        "{deleted}"
    );
    assert_eq!(w.bucket(&second)["state"], json!("Deleted"));
    wait_until(
        "the deleted bucket is still in the port",
        || format!("{:?}", port.is_empty(&second)),
        || port.is_empty(&second) == Err(ObjectsRefusal::NotFound),
    );
    assert_eq!(port.is_empty(&first), Ok(false));

    let path = port
        .object_path(&first, key)
        .expect("a key the adapter holds");
    std::fs::remove_file(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    w.wait_for(&first, "Available", json!(0));
}
