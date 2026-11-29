//! Volumes, filesystems and buckets are deleted when nothing claims them, and buckets are created
//! (`story:storage-unit-deletes`): `weft.resources.CreateBucket`
//! (`ess/cloud/4-resources/resources.yaml`) and `weft.claims.DeleteVolume`, `DeleteFilesystem`
//! and `DeleteBucket` (`ess/cloud/5-workloads/claims.yaml`), sent as Deployer to a control host
//! in this process.
//!
//! No command of this system creates a volume or a filesystem yet, and none releases a claim or
//! reports a unit provisioned: those rows and states are written through the storage port, as
//! `release_steps.rs` seeds its plan. Every refusal writes no row and publishes nothing.

use serde_json::{json, Value};
use weft_impl::behaviour::{
    BindingStorage, BucketStorage, ClaimStorage, FilesystemStorage, VolumeStorage,
};
use weft_impl::context::mint;
use weft_impl::{Ports, Row};
use weft_testkit::steps::DEPLOYER;
use weft_testkit::InProcess;
use weft_types::claims::{
    BindingData, BindingSnapshot, BindingState, ClaimData, ClaimHolder, ClaimSnapshot, ClaimState,
    InstanceHolder,
};
use weft_types::primitives::Uuid;
use weft_types::resources::{
    BucketData, BucketSnapshot, BucketState, FilesystemData, FilesystemSnapshot, FilesystemState,
    VolumeData, VolumeEntitySnapshot, VolumeState,
};
use weft_types::shared::{
    BindingId, BucketId, ClaimId, FilesystemId, InstanceId, ResourceClassName, ScopeId, Sharing,
    VolumeId, ZoneName,
};

const CREATE_BUCKET: &str = "weft.resources.CreateBucket";
const DELETE_VOLUME: &str = "weft.claims.DeleteVolume";
const DELETE_FILESYSTEM: &str = "weft.claims.DeleteFilesystem";
const DELETE_BUCKET: &str = "weft.claims.DeleteBucket";

/// The unit a seeded claim names.
#[derive(Clone, Copy)]
enum Unit<'a> {
    Volume(&'a str),
    Filesystem(&'a str),
    Bucket(&'a str),
}

/// A control host with no rows, and the scope its caller acts in.
struct World {
    host: InProcess,
    scope: String,
}

impl World {
    fn new() -> Self {
        Self {
            host: InProcess::start(),
            scope: mint(),
        }
    }

    fn ports(&self) -> Ports {
        self.host.ports()
    }

    /// `command` as Deployer acting in the world's scope: the body, which answers `outcome`.
    fn answers(&self, command: &str, input: &Value, outcome: &str) -> Value {
        answers(&self.host, &caller(&self.scope), command, input, outcome)
    }

    /// `command` as Deployer with `caller` is refused with `outcome` and `error`, and no volume,
    /// filesystem, bucket, claim or binding row changes, and no event is logged.
    fn refuses_as(&self, caller: &Value, command: &str, input: &Value, outcome: &str, error: &str) {
        let before = rows(&self.ports());
        let seq = self.host.last_seq();
        let body = answers(&self.host, caller, command, input, outcome);
        assert_eq!(body["error"], json!(error), "{command} {input}: {body}");
        assert_eq!(rows(&self.ports()), before, "{command} {input} wrote a row");
        assert_eq!(
            events_after(&self.host, seq),
            Vec::<String>::new(),
            "{command} {input} published"
        );
    }

    fn refuses(&self, command: &str, input: &Value, outcome: &str, error: &str) {
        self.refuses_as(&caller(&self.scope), command, input, outcome, error);
    }

    /// `command` answers `deleted`, logs exactly `event` and publishes it with `payload`.
    fn deletes(&self, command: &str, input: &Value, event: &str, payload: &Value) {
        let seq = self.host.last_seq();
        let body = self.answers(command, input, "deleted");
        assert_eq!(events_after(&self.host, seq), vec![event.to_owned()]);
        assert_eq!(body["published"][0]["event"], json!(event), "{body}");
        assert_eq!(body["published"][0]["payload"], *payload, "{body}");
    }

    /// A volume of `scope` in `state`, written through the storage port: its identity.
    fn volume(&self, scope: &str, state: VolumeState) -> String {
        let id = mint();
        self.ports().put_row(Row::Volume(VolumeEntitySnapshot {
            state,
            data: VolumeData {
                volume_id: VolumeId(Uuid(id.clone())),
                scope_id: ScopeId(Uuid(scope.to_owned())),
                size_bytes: 1 << 30,
                zone: ZoneName("zone-a".to_owned()),
                node_id: None,
                source_snapshot_id: None,
            },
        }));
        id
    }

    /// A filesystem of `scope` in `state`, written through the storage port: its identity.
    fn filesystem(&self, scope: &str, state: FilesystemState) -> String {
        let id = mint();
        self.ports().put_row(Row::Filesystem(FilesystemSnapshot {
            state,
            data: FilesystemData {
                filesystem_id: FilesystemId(Uuid(id.clone())),
                scope_id: ScopeId(Uuid(scope.to_owned())),
                size_bytes: 1 << 30,
                zone: ZoneName("zone-a".to_owned()),
            },
        }));
        id
    }

    /// A bucket of `scope` named `name` in `state`, written through the storage port: its
    /// identity.
    fn bucket(&self, scope: &str, name: &str, state: BucketState) -> String {
        let id = mint();
        self.ports().put_row(Row::Bucket(BucketSnapshot {
            state,
            data: BucketData {
                bucket_id: BucketId(Uuid(id.clone())),
                scope_id: ScopeId(Uuid(scope.to_owned())),
                name: name.to_owned(),
            },
        }));
        id
    }

    /// The bucket `id` moved to `state` through the storage port: the provisioner's report,
    /// `ReportBucketProvisioned`, has no behaviour yet.
    fn set_bucket_state(&self, id: &str, state: BucketState) {
        let mut row = bucket_row(&self.ports(), id);
        row.state = state;
        self.ports().put_row(Row::Bucket(row));
    }

    /// A claim of the world's scope in `state` naming `unit`, written through the storage port:
    /// its identity.
    fn claim(&self, unit: Unit<'_>, state: ClaimState) -> String {
        let id = mint();
        let (volume_id, filesystem_id, bucket_id) = match unit {
            Unit::Volume(of) => (Some(VolumeId(Uuid(of.to_owned()))), None, None),
            Unit::Filesystem(of) => (None, Some(FilesystemId(Uuid(of.to_owned()))), None),
            Unit::Bucket(of) => (None, None, Some(BucketId(Uuid(of.to_owned())))),
        };
        self.ports().put_row(Row::Claim(ClaimSnapshot {
            state,
            data: ClaimData {
                claim_id: ClaimId(Uuid(id.clone())),
                scope_id: ScopeId(Uuid(self.scope.clone())),
                holder: ClaimHolder::Instance(InstanceHolder {
                    instance_id: InstanceId(Uuid(mint())),
                }),
                class_name: ResourceClassName("storage".to_owned()),
                amount: 1,
                sharing: Sharing::Exclusive,
                device_model: None,
                volume_id,
                filesystem_id,
                bucket_id,
                domain_name: None,
                egress_allow: Vec::new(),
                binding_id: None,
            },
        }));
        id
    }

    /// The claim `id` moved to `state` through the storage port: `ReleaseClaim` has no
    /// behaviour yet.
    fn set_claim_state(&self, id: &str, state: ClaimState) {
        let ports = self.ports();
        let mut row = ClaimStorage::get(&ports, &ClaimId(Uuid(id.to_owned()))).expect("the claim");
        row.state = state;
        self.ports().put_row(Row::Claim(row));
    }

    /// A binding of `claim` in `state` naming the volume `volume`: its identity.
    fn binding(&self, claim: &str, volume: &str, state: BindingState) -> String {
        let id = mint();
        self.ports().put_row(Row::Binding(BindingSnapshot {
            state,
            data: BindingData {
                binding_id: BindingId(Uuid(id.clone())),
                claim_id: ClaimId(Uuid(claim.to_owned())),
                node_id: None,
                zone: None,
                device_ids: Vec::new(),
                volume_id: Some(VolumeId(Uuid(volume.to_owned()))),
                address: None,
            },
        }));
        id
    }

    /// The binding `id` moved to `state` through the storage port.
    fn set_binding_state(&self, id: &str, state: BindingState) {
        let ports = self.ports();
        let mut row =
            BindingStorage::get(&ports, &BindingId(Uuid(id.to_owned()))).expect("the binding");
        row.state = state;
        self.ports().put_row(Row::Binding(row));
    }

    /// `CreateBucket` of `name` in the world's scope: its identity.
    fn create_bucket(&self, name: &str) -> String {
        let body = self.answers(CREATE_BUCKET, &create_bucket(&self.scope, name), "created");
        body["published"][0]["payload"]["bucket_id"]
            .as_str()
            .unwrap_or_else(|| panic!("no bucket_id in {body}"))
            .to_owned()
    }
}

/// A caller acting in `scope_id` with a principal of its own.
fn caller(scope_id: &str) -> Value {
    json!({"tenant_id": mint(), "principal_id": mint(), "scope_id": scope_id})
}

/// `command` sent as Deployer with `caller`: the body, which answers `outcome`.
fn answers(host: &InProcess, caller: &Value, command: &str, input: &Value, outcome: &str) -> Value {
    let answer = host
        .client()
        .command(command, DEPLOYER, caller.clone(), input.clone())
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

fn create_bucket(scope: &str, name: &str) -> Value {
    json!({"scope_id": scope, "name": name})
}

fn delete_volume(volume: &str, scope: &str) -> Value {
    json!({"volume_id": volume, "scope_id": scope})
}

fn delete_filesystem(filesystem: &str, scope: &str) -> Value {
    json!({"filesystem_id": filesystem, "scope_id": scope})
}

fn delete_bucket(bucket: &str, scope: &str) -> Value {
    json!({"bucket_id": bucket, "scope_id": scope})
}

/// Every volume, filesystem, bucket, claim and binding row, as text: a refusal leaves it as it
/// was.
fn rows(ports: &Ports) -> String {
    format!(
        "{:?} {:?} {:?} {:?} {:?}",
        VolumeStorage::list(ports),
        FilesystemStorage::list(ports),
        BucketStorage::list(ports),
        ClaimStorage::list(ports),
        BindingStorage::list(ports)
    )
}

/// The names of the event lines of the log after `seq`.
fn events_after(host: &InProcess, seq: u64) -> Vec<String> {
    host.log_after(seq)
        .into_iter()
        .filter(|line| line["kind"] == "event")
        .filter_map(|line| line["name"].as_str().map(str::to_owned))
        .collect()
}

fn volume_state(ports: &Ports, id: &str) -> VolumeState {
    VolumeStorage::get(ports, &VolumeId(Uuid(id.to_owned())))
        .expect("the volume")
        .state
}

fn filesystem_state(ports: &Ports, id: &str) -> FilesystemState {
    FilesystemStorage::get(ports, &FilesystemId(Uuid(id.to_owned())))
        .expect("the filesystem")
        .state
}

fn bucket_row(ports: &Ports, id: &str) -> BucketSnapshot {
    BucketStorage::get(ports, &BucketId(Uuid(id.to_owned()))).expect("the bucket")
}

/// Acceptance 1 and Outcome 1: `CreateBucket` creates a `Provisioning` bucket of the caller's
/// scope and publishes `BucketCreated`; a second create of the same name, from this scope or
/// another, answers `name-taken`; the bucket, once provisioned, is deleted and `BucketDeleted`
/// read; a `Deleted` bucket holds its name no more.
#[test]
fn a_bucket_is_created_its_name_is_taken_and_it_is_deleted() {
    let w = World::new();
    let name = "logs";

    w.refuses(
        CREATE_BUCKET,
        &create_bucket(&mint(), name),
        "not-callers-scope",
        "weft.resources.NotFound",
    );

    let seq = w.host.last_seq();
    let body = w.answers(CREATE_BUCKET, &create_bucket(&w.scope, name), "created");
    assert_eq!(
        events_after(&w.host, seq),
        vec!["weft.resources.BucketCreated"]
    );
    let payload = &body["published"][0]["payload"];
    let bucket = payload["bucket_id"]
        .as_str()
        .unwrap_or_else(|| panic!("no bucket_id in {body}"))
        .to_owned();
    assert_eq!(
        (payload["scope_id"].clone(), payload["name"].clone()),
        (json!(w.scope), json!(name)),
        "{body}"
    );
    let row = bucket_row(&w.ports(), &bucket);
    assert_eq!(row.state, BucketState::Provisioning);
    assert_eq!(
        (row.data.scope_id.0 .0.as_str(), row.data.name.as_str()),
        (w.scope.as_str(), name)
    );

    w.refuses(
        CREATE_BUCKET,
        &create_bucket(&w.scope, name),
        "name-taken",
        "weft.resources.BucketNameTaken",
    );
    let other = mint();
    w.refuses_as(
        &caller(&other),
        CREATE_BUCKET,
        &create_bucket(&other, name),
        "name-taken",
        "weft.resources.BucketNameTaken",
    );

    // A bucket still being created is not one `delete` starts from.
    w.refuses(
        DELETE_BUCKET,
        &delete_bucket(&bucket, &w.scope),
        "wrong-state",
        "weft.claims.StateConflict",
    );

    w.set_bucket_state(&bucket, BucketState::Available);
    w.deletes(
        DELETE_BUCKET,
        &delete_bucket(&bucket, &w.scope),
        "weft.resources.BucketDeleted",
        &json!({"bucket_id": bucket}),
    );
    assert_eq!(bucket_row(&w.ports(), &bucket).state, BucketState::Deleted);

    let again = w.create_bucket(name);
    assert_ne!(again, bucket);
}

/// Acceptance 2, volume: `DeleteVolume` is refused `claimed` while a `Pending` or `Bound` claim
/// names the volume, and deletes it once that claim is `Released`.
#[test]
fn a_claimed_volume_is_deleted_only_after_its_claim_is_released() {
    let w = World::new();
    let volume = w.volume(&w.scope, VolumeState::Available);
    let claim = w.claim(Unit::Volume(&volume), ClaimState::Pending);
    let input = delete_volume(&volume, &w.scope);

    w.refuses(DELETE_VOLUME, &input, "claimed", "weft.claims.UnitInUse");
    w.set_claim_state(&claim, ClaimState::Bound);
    w.refuses(DELETE_VOLUME, &input, "claimed", "weft.claims.UnitInUse");
    assert_eq!(volume_state(&w.ports(), &volume), VolumeState::Available);

    w.set_claim_state(&claim, ClaimState::Released);
    w.deletes(
        DELETE_VOLUME,
        &input,
        "weft.resources.VolumeDeleted",
        &json!({"volume_id": volume}),
    );
    assert_eq!(volume_state(&w.ports(), &volume), VolumeState::Deleted);
}

/// Acceptance 2, filesystem: as for the volume.
#[test]
fn a_claimed_filesystem_is_deleted_only_after_its_claim_is_released() {
    let w = World::new();
    let filesystem = w.filesystem(&w.scope, FilesystemState::Available);
    let claim = w.claim(Unit::Filesystem(&filesystem), ClaimState::Pending);
    let input = delete_filesystem(&filesystem, &w.scope);

    w.refuses(
        DELETE_FILESYSTEM,
        &input,
        "claimed",
        "weft.claims.UnitInUse",
    );
    w.set_claim_state(&claim, ClaimState::Bound);
    w.refuses(
        DELETE_FILESYSTEM,
        &input,
        "claimed",
        "weft.claims.UnitInUse",
    );
    assert_eq!(
        filesystem_state(&w.ports(), &filesystem),
        FilesystemState::Available
    );

    w.set_claim_state(&claim, ClaimState::Released);
    w.deletes(
        DELETE_FILESYSTEM,
        &input,
        "weft.resources.FilesystemDeleted",
        &json!({"filesystem_id": filesystem}),
    );
    assert_eq!(
        filesystem_state(&w.ports(), &filesystem),
        FilesystemState::Deleted
    );
}

/// Acceptance 2, bucket: a bucket made by `CreateBucket` and provisioned, as for the volume.
#[test]
fn a_claimed_bucket_is_deleted_only_after_its_claim_is_released() {
    let w = World::new();
    let bucket = w.create_bucket("media");
    w.set_bucket_state(&bucket, BucketState::Available);
    let claim = w.claim(Unit::Bucket(&bucket), ClaimState::Pending);
    let input = delete_bucket(&bucket, &w.scope);

    w.refuses(DELETE_BUCKET, &input, "claimed", "weft.claims.UnitInUse");
    w.set_claim_state(&claim, ClaimState::Bound);
    w.refuses(DELETE_BUCKET, &input, "claimed", "weft.claims.UnitInUse");
    assert_eq!(
        bucket_row(&w.ports(), &bucket).state,
        BucketState::Available
    );

    w.set_claim_state(&claim, ClaimState::Released);
    w.deletes(
        DELETE_BUCKET,
        &input,
        "weft.resources.BucketDeleted",
        &json!({"bucket_id": bucket}),
    );
    assert_eq!(bucket_row(&w.ports(), &bucket).state, BucketState::Deleted);
}

/// Outcome 2, `DeleteVolume` in the contract's order: `not-callers-scope` before the volume is
/// looked up, `no-such-volume`, `volume-of-other-scope` before its state, `has-writer` before a
/// claim, `read-by-a-binding` while an `Active` binding names it, `wrong-state` from
/// `Provisioning` and `Deleted`; a `Failed` volume is deleted, and a claim or binding of another
/// volume holds none.
#[test]
fn delete_volume_refuses_each_outcome_in_contract_order() {
    let w = World::new();
    let scope = w.scope.clone();
    let not_found = "weft.claims.NotFound";
    let in_use = "weft.claims.UnitInUse";

    w.refuses(
        DELETE_VOLUME,
        &delete_volume(&mint(), &mint()),
        "not-callers-scope",
        not_found,
    );
    w.refuses(
        DELETE_VOLUME,
        &delete_volume(&mint(), &scope),
        "no-such-volume",
        not_found,
    );

    let attached = w.volume(&scope, VolumeState::Attached);
    w.claim(Unit::Volume(&attached), ClaimState::Bound);
    let other = mint();
    w.refuses_as(
        &caller(&other),
        DELETE_VOLUME,
        &delete_volume(&attached, &other),
        "volume-of-other-scope",
        not_found,
    );
    w.refuses(
        DELETE_VOLUME,
        &delete_volume(&attached, &scope),
        "has-writer",
        in_use,
    );

    let read = w.volume(&scope, VolumeState::Available);
    let released = w.claim(Unit::Volume(&read), ClaimState::Released);
    let binding = w.binding(&released, &read, BindingState::Active);
    w.refuses(
        DELETE_VOLUME,
        &delete_volume(&read, &scope),
        "read-by-a-binding",
        in_use,
    );
    w.set_binding_state(&binding, BindingState::Released);
    w.deletes(
        DELETE_VOLUME,
        &delete_volume(&read, &scope),
        "weft.resources.VolumeDeleted",
        &json!({"volume_id": read}),
    );
    w.refuses(
        DELETE_VOLUME,
        &delete_volume(&read, &scope),
        "wrong-state",
        "weft.claims.StateConflict",
    );

    let provisioning = w.volume(&scope, VolumeState::Provisioning);
    w.refuses(
        DELETE_VOLUME,
        &delete_volume(&provisioning, &scope),
        "wrong-state",
        "weft.claims.StateConflict",
    );

    let failed = w.volume(&scope, VolumeState::Failed);
    let elsewhere = w.volume(&scope, VolumeState::Available);
    let claim = w.claim(Unit::Volume(&elsewhere), ClaimState::Pending);
    w.binding(&claim, &elsewhere, BindingState::Active);
    w.deletes(
        DELETE_VOLUME,
        &delete_volume(&failed, &scope),
        "weft.resources.VolumeDeleted",
        &json!({"volume_id": failed}),
    );
}

/// Outcome 2, `DeleteFilesystem` in the contract's order: `not-callers-scope`,
/// `no-such-filesystem`, `filesystem-of-other-scope` before its use, `claimed`, `wrong-state`
/// from `Provisioning` and `Deleted`; a `Failed` filesystem is deleted.
#[test]
fn delete_filesystem_refuses_each_outcome_in_contract_order() {
    let w = World::new();
    let scope = w.scope.clone();
    let not_found = "weft.claims.NotFound";

    w.refuses(
        DELETE_FILESYSTEM,
        &delete_filesystem(&mint(), &mint()),
        "not-callers-scope",
        not_found,
    );
    w.refuses(
        DELETE_FILESYSTEM,
        &delete_filesystem(&mint(), &scope),
        "no-such-filesystem",
        not_found,
    );
    let claimed = w.filesystem(&scope, FilesystemState::Available);
    w.claim(Unit::Filesystem(&claimed), ClaimState::Pending);
    let other = mint();
    w.refuses_as(
        &caller(&other),
        DELETE_FILESYSTEM,
        &delete_filesystem(&claimed, &other),
        "filesystem-of-other-scope",
        not_found,
    );
    w.refuses(
        DELETE_FILESYSTEM,
        &delete_filesystem(&claimed, &scope),
        "claimed",
        "weft.claims.UnitInUse",
    );

    let provisioning = w.filesystem(&scope, FilesystemState::Provisioning);
    w.refuses(
        DELETE_FILESYSTEM,
        &delete_filesystem(&provisioning, &scope),
        "wrong-state",
        "weft.claims.StateConflict",
    );

    let failed = w.filesystem(&scope, FilesystemState::Failed);
    w.deletes(
        DELETE_FILESYSTEM,
        &delete_filesystem(&failed, &scope),
        "weft.resources.FilesystemDeleted",
        &json!({"filesystem_id": failed}),
    );
    w.refuses(
        DELETE_FILESYSTEM,
        &delete_filesystem(&failed, &scope),
        "wrong-state",
        "weft.claims.StateConflict",
    );
}

/// Outcome 2, `DeleteBucket` in the contract's order: `not-callers-scope`, `no-such-bucket`,
/// `bucket-of-other-scope` before its use, `claimed`; `not-empty` is never taken (no object store
/// reports a bucket's objects), so a `Failed` bucket is deleted, and `wrong-state` answers from
/// `Deleted`.
#[test]
fn delete_bucket_refuses_each_outcome_in_contract_order() {
    let w = World::new();
    let scope = w.scope.clone();
    let not_found = "weft.claims.NotFound";

    w.refuses(
        DELETE_BUCKET,
        &delete_bucket(&mint(), &mint()),
        "not-callers-scope",
        not_found,
    );
    w.refuses(
        DELETE_BUCKET,
        &delete_bucket(&mint(), &scope),
        "no-such-bucket",
        not_found,
    );
    let claimed = w.bucket(&scope, "claimed", BucketState::Available);
    w.claim(Unit::Bucket(&claimed), ClaimState::Pending);
    let other = mint();
    w.refuses_as(
        &caller(&other),
        DELETE_BUCKET,
        &delete_bucket(&claimed, &other),
        "bucket-of-other-scope",
        not_found,
    );
    w.refuses(
        DELETE_BUCKET,
        &delete_bucket(&claimed, &scope),
        "claimed",
        "weft.claims.UnitInUse",
    );

    let failed = w.bucket(&scope, "failed", BucketState::Failed);
    w.deletes(
        DELETE_BUCKET,
        &delete_bucket(&failed, &scope),
        "weft.resources.BucketDeleted",
        &json!({"bucket_id": failed}),
    );
    w.refuses(
        DELETE_BUCKET,
        &delete_bucket(&failed, &scope),
        "wrong-state",
        "weft.claims.StateConflict",
    );
}
