//! A state file written before a field existed (`story:state-upgrade-and-restart`, outcome 1):
//! cloudspec 74a1185 added the optional `NodePool.machine_failure`, and a control host built after
//! it ended at start on the rows of the build before. A row without an optional member reads it
//! absent; a row without a required member is still refused, the member named.
//!
//! The platform scope of a state written before the mark (`story:cloudspec-pin-7cc0c24`, cloudspec
//! 6be94bc): a control host of that build read its Platform secrets from the scope `--secret-scope`
//! named, where they were secrets of scope `Scope`. Its first start after the pin marks that scope
//! as the platform's and moves its secrets to scope `Platform`, once, and logs each step.

use weft_impl::behaviour::{
    BindingStorage, BucketStorage, NodePoolStorage, OfferingStorage, ScopeStorage,
    SecretGrantStorage, SecretStorage,
};
use weft_impl::context::mint;
use weft_impl::storage::codec::{Codec, Value};
use weft_impl::storage::Store;
use weft_impl::Row;
use weft_testkit::TempDir;
use weft_types::claims::{BindingData, BindingSnapshot, BindingState};
use weft_types::infrastructure::{NodePoolData, NodePoolSnapshot, NodePoolState};
use weft_types::primitives::Uuid;
use weft_types::resources::{BucketData, BucketSnapshot, BucketState};
use weft_types::scope::{ScopeData, ScopeSnapshot, ScopeState};
use weft_types::secrets::{
    DeliveryMode, DeliveryTarget, SecretData, SecretGrantData, SecretGrantSnapshot,
    SecretGrantState, SecretKey, SecretName, SecretScope, SecretSnapshot, SecretState, VersionPin,
};
use weft_types::services::{
    OfferingCategory, OfferingData, OfferingKind, OfferingSnapshot, OfferingState,
};
use weft_types::shared::{
    BindingId, BucketId, ClaimId, CloudId, CpuArch, EngineId, FilesystemId, NodePoolId, OfferingId,
    ScopeId, SecretBackendId, SecretGrantId, SecretId, WorkloadIdentity, ZoneName,
};

const NODE_POOL: &str = "weft.infrastructure.NodePool";
const SCOPE: &str = "weft.scope.Scope";
const BUCKET: &str = "weft.resources.Bucket";
const BINDING: &str = "weft.claims.Binding";
const SECRET: &str = "weft.secrets.Secret";
const OFFERING: &str = "weft.services.Offering";

/// A stored row as it is in the state file, whatever it holds.
struct Raw(Value);

impl Codec for Raw {
    fn encode(&self) -> Value {
        self.0.clone()
    }
    fn decode(value: &Value) -> Result<Self, String> {
        Ok(Self(value.clone()))
    }
}

fn pool(pool_id: &NodePoolId) -> Row {
    Row::NodePool(NodePoolSnapshot {
        state: NodePoolState::Active,
        data: NodePoolData {
            node_pool_id: pool_id.clone(),
            cloud_id: CloudId(Uuid(mint())),
            name: "build".to_owned(),
            label_value: None,
            zones: vec![ZoneName("z1".to_owned())],
            autoscaled: false,
            instance_families: Vec::new(),
            arch: CpuArch::Amd64,
            limits: None,
            taints: Vec::new(),
            machine_type: Some("m1".to_owned()),
            image: "weft-node".to_owned(),
            min_size: 0,
            max_size: 8,
            desired_size: 1,
            machine_failure: Some("QuotaExceeded".to_owned()),
        },
    })
}

/// A state file holding one pool, its row then written again without the member `name` of its
/// data, as a build before that member would have written it.
fn state_without(dir: &TempDir, pool_id: &NodePoolId, name: &str) -> std::path::PathBuf {
    let state = dir.path().join("state.db");
    weft_testkit::seed(&state, vec![pool(pool_id)]);
    let store = Store::open(&state).expect("the state file opens");
    let Raw(mut row) = store
        .get::<_, Raw>(NODE_POOL, pool_id)
        .expect("the seeded pool");
    let removed = row["data"]
        .as_object_mut()
        .expect("the row's data")
        .remove(name);
    assert!(removed.is_some(), "the row held no {name}: {row}");
    store.put(NODE_POOL, pool_id, &Raw(row));
    state
}

fn open_host(dir: &TempDir, state: &std::path::Path) -> weft_bin::Host {
    weft_bin::Host::open(
        state,
        &dir.path().join("control-host.log"),
        weft_bin::placement(weft_testkit::PLACEMENT).expect("a placement"),
    )
    .unwrap_or_else(|error| panic!("the control host opens: {error}"))
}

/// Acceptance 1, first half: a control host starts on a NodePool row written without
/// `machine_failure` and reads the pool with the field absent.
#[test]
fn a_row_without_an_optional_member_reads_it_absent() {
    let dir = TempDir::new();
    let pool_id = NodePoolId(Uuid(mint()));
    let state = state_without(&dir, &pool_id, "machine_failure");

    let host = open_host(&dir, &state);
    let read = NodePoolStorage::get(host.ports(), &pool_id).expect("the pool");
    assert_eq!(read.data.machine_failure, None);
    assert_eq!(read.data.name, "build");
    assert_eq!(read.data.machine_type.as_deref(), Some("m1"));
}

/// Acceptance 1, second half: a row without the required `name` is refused, the member named.
#[test]
fn a_row_without_a_required_member_is_refused_naming_it() {
    let dir = TempDir::new();
    let pool_id = NodePoolId(Uuid(mint()));
    let state = state_without(&dir, &pool_id, "name");

    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let host = open_host(&dir, &state);
        NodePoolStorage::get(host.ports(), &pool_id).map(|pool| pool.data.name)
    }))
    .expect_err("a row without its required name reads");
    let message = refused
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            refused
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_default();
    assert!(
        message.contains(NODE_POOL) && message.contains("no member name"),
        "{message}"
    );
}

fn uuid() -> Uuid {
    Uuid(mint())
}

/// The text of an identity, as the upgrade's log lines name it.
fn text<K: Codec>(key: &K) -> String {
    match key.encode() {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

/// An open scope named `name`, its row written again without the member `platform`, as a build
/// before the mark wrote it.
fn scope_before_the_mark(name: &str) -> (ScopeId, Row) {
    let scope_id = ScopeId(uuid());
    let row = Row::Scope(ScopeSnapshot {
        state: ScopeState::Open,
        data: ScopeData {
            scope_id: scope_id.clone(),
            name: name.to_owned(),
            placement: None,
            platform: Some(false),
            tolerations: None,
        },
    });
    (scope_id, row)
}

/// An `Active` secret named `name` of scope `Scope` in `scope_id`.
fn scope_secret(scope_id: &ScopeId, name: &str) -> (SecretId, Row) {
    let secret_id = SecretId(uuid());
    let row = Row::Secret(SecretSnapshot {
        state: SecretState::Active,
        data: SecretData {
            secret_id: secret_id.clone(),
            scope_id: scope_id.clone(),
            scope: SecretScope::Scope,
            path: None,
            name: SecretName(name.to_owned()),
            backend_id: SecretBackendId(uuid()),
            managed_by: None,
        },
    });
    (secret_id, row)
}

/// An `Active` grant of `secret_id` to `identity` as the variable `target`.
fn grant(secret_id: &SecretId, identity: &str, target: &str) -> (SecretGrantId, Row) {
    let grant_id = SecretGrantId(uuid());
    let row = Row::SecretGrant(SecretGrantSnapshot {
        state: SecretGrantState::Active,
        data: SecretGrantData {
            grant_id: grant_id.clone(),
            secret_id: secret_id.clone(),
            key: SecretKey("value".to_owned()),
            identity: WorkloadIdentity(identity.to_owned()),
            mode: DeliveryMode::EnvVar,
            target: DeliveryTarget(target.to_owned()),
            pin: VersionPin::Latest,
            pinned_version_id: None,
        },
    });
    (grant_id, row)
}

/// A state file holding `rows`, each scope's row written again without `platform` unless the
/// scope is in `marked`.
fn state_before_the_mark(dir: &TempDir, rows: Vec<Row>, marked: &[&ScopeId]) -> std::path::PathBuf {
    let state = dir.path().join("state.db");
    weft_testkit::seed(&state, rows);
    let store = Store::open(&state).expect("the state file opens");
    for Raw(mut row) in store.list::<Raw>(SCOPE) {
        let id = row["data"]["scope_id"].clone();
        if marked
            .iter()
            .any(|scope| text(*scope) == id.as_str().unwrap_or_default())
        {
            continue;
        }
        let data = row["data"].as_object_mut().expect("the row's data");
        assert!(data.remove("platform").is_some(), "no platform: {row}");
        let key = ScopeId::decode(&id).expect("a scope id");
        store.put(SCOPE, &key, &Raw(row));
    }
    state
}

/// What a state file holds of the upgrade, compared before and after a start: each scope's
/// `platform`, each secret's scope and scope id, and each grant.
fn upgraded_rows(host: &weft_bin::Host) -> (Vec<String>, Vec<String>, Vec<String>) {
    let ports = host.ports();
    let scopes = ScopeStorage::list(ports)
        .iter()
        .map(|row| format!("{} {:?}", text(&row.data.scope_id), row.data.platform))
        .collect();
    let secrets = SecretStorage::list(ports)
        .iter()
        .map(|row| {
            format!(
                "{} {} {:?} {}",
                text(&row.data.secret_id),
                row.data.name.0,
                row.data.scope,
                text(&row.data.scope_id)
            )
        })
        .collect();
    let grants = SecretGrantStorage::list(ports)
        .iter()
        .map(|row| format!("{} {:?}", text(&row.data.grant_id), row.data))
        .collect();
    (scopes, secrets, grants)
}

/// The notes of the start that name the upgrade.
fn upgrade_notes(host: &weft_bin::Host) -> Vec<String> {
    host.notes()
        .iter()
        .filter(|note| note.starts_with("state upgrade:"))
        .cloned()
        .collect()
}

/// A pre-pin state with one scope holding secrets of scope `Scope` (as the `--secret-scope` of a
/// local weft did) and another open scope without secrets: the first start marks that one scope
/// as the platform's, moves its two secrets to scope `Platform` with their identities and scope
/// id kept, keeps the grant on one of them and lists it, since no `Defined` workload of the scope
/// holds the identity it names. One log line per step, naming no value.
#[test]
fn a_pre_pin_state_with_one_secret_scope_is_upgraded_to_the_platform_scope() {
    let dir = TempDir::new();
    let (secret_scope, scope_row) = scope_before_the_mark("account");
    let (other_scope, other_row) = scope_before_the_mark("other");
    let (token_a, token_a_row) = scope_secret(&secret_scope, "claude-token-a");
    let (token_b, token_b_row) = scope_secret(&secret_scope, "claude-token-b");
    let (granted, grant_row) = grant(&token_a, "a/f/e/gateway", "CLAUDE_TOKEN_A");
    let state = state_before_the_mark(
        &dir,
        vec![scope_row, other_row, token_a_row, token_b_row, grant_row],
        &[],
    );

    let host = open_host(&dir, &state);
    let ports = host.ports();
    let scope = ScopeStorage::get(ports, &secret_scope).expect("the secret scope");
    assert_eq!(scope.data.platform, Some(true), "{scope:?}");
    assert_eq!(scope.state, ScopeState::Open);
    let other = ScopeStorage::get(ports, &other_scope).expect("the other scope");
    assert_eq!(other.data.platform, None, "{other:?}");
    for (id, name) in [(&token_a, "claude-token-a"), (&token_b, "claude-token-b")] {
        let secret = SecretStorage::get(ports, id).expect("the secret");
        assert_eq!(
            (
                &secret.data.scope,
                &secret.data.scope_id,
                secret.data.name.0.as_str(),
                &secret.state
            ),
            (
                &SecretScope::Platform,
                &secret_scope,
                name,
                &SecretState::Active
            ),
            "{secret:?}"
        );
    }
    let kept = SecretGrantStorage::get(ports, &granted).expect("the grant");
    assert_eq!(kept.state, SecretGrantState::Active);
    assert_eq!(
        (
            kept.data.secret_id,
            kept.data.identity.0,
            kept.data.target.0
        ),
        (
            token_a.clone(),
            "a/f/e/gateway".to_owned(),
            "CLAUDE_TOKEN_A".to_owned()
        )
    );

    let notes = upgrade_notes(&host);
    let scope_text = text(&secret_scope);
    assert_eq!(notes.len(), 4, "{notes:?}");
    assert!(
        notes[0].contains(&scope_text) && notes[0].contains("marked as the platform's"),
        "{notes:?}"
    );
    assert!(
        notes[1].contains(&scope_text) && notes[1].contains("2 secrets"),
        "{notes:?}"
    );
    assert!(notes[2].contains("1 grant"), "{notes:?}");
    assert!(
        notes[3].contains(&text(&granted)) && notes[3].contains("a/f/e/gateway"),
        "{notes:?}"
    );
}

/// The upgrade runs once: a second start finds a scope marked as the platform's, changes no row
/// and logs no upgrade.
#[test]
fn a_second_start_after_the_upgrade_changes_nothing() {
    let dir = TempDir::new();
    let (secret_scope, scope_row) = scope_before_the_mark("account");
    let (token, token_row) = scope_secret(&secret_scope, "runpod-api-key");
    let (_, grant_row) = grant(&token, "a/f/e/gateway", "RUNPOD_API_KEY");
    let state = state_before_the_mark(&dir, vec![scope_row, token_row, grant_row], &[]);

    let first = open_host(&dir, &state);
    assert_eq!(upgrade_notes(&first).len(), 4, "{:?}", first.notes());
    let after_first = upgraded_rows(&first);
    drop(first);

    let second = open_host(&dir, &state);
    assert_eq!(upgrade_notes(&second), Vec::<String>::new());
    assert_eq!(upgraded_rows(&second), after_first);
}

/// Two open scopes holding secrets of scope `Scope`: which is the platform's is not known, so the
/// control host does not start, the message naming both, and no row changes.
#[test]
fn two_scopes_holding_secrets_refuse_to_start() {
    let dir = TempDir::new();
    let (first_scope, first_row) = scope_before_the_mark("one");
    let (second_scope, second_row) = scope_before_the_mark("two");
    let (_, first_secret) = scope_secret(&first_scope, "token-one");
    let (_, second_secret) = scope_secret(&second_scope, "token-two");
    let state = state_before_the_mark(
        &dir,
        vec![first_row, second_row, first_secret, second_secret],
        &[],
    );

    let refused = weft_bin::Host::open(
        &state,
        &dir.path().join("control-host.log"),
        weft_bin::placement(weft_testkit::PLACEMENT).expect("a placement"),
    )
    .err()
    .expect("a state with two secret scopes opens")
    .to_string();
    assert!(
        refused.contains(&text(&first_scope)) && refused.contains(&text(&second_scope)),
        "{refused}"
    );
    let store = Store::open(&state).expect("the state file opens");
    for Raw(row) in store.list::<Raw>(SCOPE) {
        assert!(
            row["data"].get("platform").is_none(),
            "a scope changed: {row}"
        );
    }
}

/// A state with no secrets, and one whose platform scope is marked already, are left alone.
#[test]
fn a_state_without_secrets_or_with_a_marked_scope_is_left_alone() {
    let dir = TempDir::new();
    let (scope_id, scope_row) = scope_before_the_mark("account");
    let state = state_before_the_mark(&dir, vec![scope_row], &[]);
    let host = open_host(&dir, &state);
    assert_eq!(upgrade_notes(&host), Vec::<String>::new());
    let scope = ScopeStorage::get(host.ports(), &scope_id).expect("the scope");
    assert_eq!(scope.data.platform, None);
    drop(host);

    let dir = TempDir::new();
    let (marked, marked_row) = scope_before_the_mark("platform");
    let (account, account_row) = scope_before_the_mark("account");
    let (secret, secret_row) = scope_secret(&account, "token");
    let state = state_before_the_mark(&dir, vec![marked_row, account_row, secret_row], &[&marked]);
    let store = Store::open(&state).expect("the state file opens");
    let Raw(mut row) = store
        .get::<_, Raw>(SCOPE, &marked)
        .expect("the marked scope");
    row["data"]["platform"] = serde_json::json!([true]);
    store.put(SCOPE, &marked, &Raw(row));
    drop(store);
    let host = open_host(&dir, &state);
    assert_eq!(upgrade_notes(&host), Vec::<String>::new());
    let kept = SecretStorage::get(host.ports(), &secret).expect("the secret");
    assert_eq!(kept.data.scope, SecretScope::Scope);
}

/// The stored row of `entity` at `key` written again without `members` of its data, as a build
/// before those members would have written it.
fn drop_members<K: Codec>(store: &Store, entity: &str, key: &K, members: &[&str]) {
    let Raw(mut row) = store
        .get::<_, Raw>(entity, key)
        .unwrap_or_else(|| panic!("the seeded {entity}"));
    let data = row["data"].as_object_mut().expect("the row's data");
    for member in members {
        assert!(
            data.remove(*member).is_some(),
            "the {entity} row held no {member}"
        );
    }
    store.put(entity, key, &Raw(row));
}

/// cloudspec 3f39b49 (`story:cloudspec-pin-3f39b49`, outcome 3): a state file written before the
/// pin holds buckets without `object_count` and bindings without `filesystem_id` and `bucket_id`.
/// A control host of this build starts on it and reads each member absent, the rest kept.
#[test]
fn bucket_and_binding_rows_from_before_3f39b49_read_their_new_members_absent() {
    let dir = TempDir::new();
    let state = dir.path().join("state.db");
    let bucket_id = BucketId(Uuid(mint()));
    let binding_id = BindingId(Uuid(mint()));
    weft_testkit::seed(
        &state,
        vec![
            Row::Bucket(BucketSnapshot {
                state: BucketState::Available,
                data: BucketData {
                    bucket_id: bucket_id.clone(),
                    scope_id: ScopeId(Uuid(mint())),
                    name: "logs".to_owned(),
                    object_count: Some(0),
                },
            }),
            Row::Binding(BindingSnapshot {
                state: BindingState::Active,
                data: BindingData {
                    binding_id: binding_id.clone(),
                    claim_id: ClaimId(Uuid(mint())),
                    node_id: None,
                    zone: None,
                    device_ids: Vec::new(),
                    volume_id: None,
                    filesystem_id: Some(FilesystemId(Uuid(mint()))),
                    bucket_id: Some(bucket_id.clone()),
                    address: None,
                },
            }),
        ],
    );
    let store = Store::open(&state).expect("the state file opens");
    drop_members(&store, BUCKET, &bucket_id, &["object_count"]);
    drop_members(
        &store,
        BINDING,
        &binding_id,
        &["filesystem_id", "bucket_id"],
    );
    drop(store);

    let host = open_host(&dir, &state);
    let bucket = BucketStorage::get(host.ports(), &bucket_id).expect("the bucket");
    assert_eq!(
        (
            bucket.state,
            bucket.data.name.as_str(),
            bucket.data.object_count
        ),
        (BucketState::Available, "logs", None)
    );
    let binding = BindingStorage::get(host.ports(), &binding_id).expect("the binding");
    assert_eq!(
        (
            binding.state,
            binding.data.filesystem_id,
            binding.data.bucket_id
        ),
        (BindingState::Active, None, None)
    );
}

/// cloudspec 5535eb3 (`story:cloudspec-pin-5535eb3`, outcome 5): a state file written before the
/// pin holds secrets without `managed_by`. A control host of this build starts on it and reads the
/// secret as not managed, the rest kept.
#[test]
fn a_secret_row_from_before_5535eb3_reads_managed_by_absent() {
    let dir = TempDir::new();
    let state = dir.path().join("state.db");
    let secret_id = SecretId(uuid());
    weft_testkit::seed(
        &state,
        vec![Row::Secret(SecretSnapshot {
            state: SecretState::Active,
            data: SecretData {
                secret_id: secret_id.clone(),
                scope_id: ScopeId(uuid()),
                scope: SecretScope::Formation,
                path: None,
                name: SecretName("registry-pull".to_owned()),
                backend_id: SecretBackendId(uuid()),
                managed_by: Some("claude".to_owned()),
            },
        })],
    );
    let store = Store::open(&state).expect("the state file opens");
    drop_members(&store, SECRET, &secret_id, &["managed_by"]);
    drop(store);

    let host = open_host(&dir, &state);
    let secret = SecretStorage::get(host.ports(), &secret_id).expect("the secret");
    assert_eq!(
        (
            secret.state,
            secret.data.name.0.as_str(),
            secret.data.managed_by
        ),
        (SecretState::Active, "registry-pull", None)
    );
}

/// cloudspec 9b2cd64 (`story:managed-catalog-ai`): a state file written before the pin holds
/// offerings without `category`. A control host of this build starts on it and reads the offering
/// with the category absent (not yet categorised), the rest kept.
#[test]
fn an_offering_row_from_before_9b2cd64_reads_category_absent() {
    let dir = TempDir::new();
    let state = dir.path().join("state.db");
    let offering_id = OfferingId(uuid());
    weft_testkit::seed(
        &state,
        vec![Row::Offering(OfferingSnapshot {
            state: OfferingState::Published,
            data: OfferingData {
                offering_id: offering_id.clone(),
                name: "vectors".to_owned(),
                kind: OfferingKind::Vector,
                summary: "A vector index.".to_owned(),
                engine_id: EngineId(uuid()),
                category: Some(OfferingCategory::Ai),
            },
        })],
    );
    let store = Store::open(&state).expect("the state file opens");
    drop_members(&store, OFFERING, &offering_id, &["category"]);
    drop(store);

    let host = open_host(&dir, &state);
    let offering = OfferingStorage::get(host.ports(), &offering_id).expect("the offering");
    assert_eq!(
        (
            offering.state,
            offering.data.name.as_str(),
            offering.data.kind,
            offering.data.category
        ),
        (
            OfferingState::Published,
            "vectors",
            OfferingKind::Vector,
            None
        )
    );
}
