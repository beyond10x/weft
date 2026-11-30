//! The keys of a secret (cloudspec e3d24e0, D-sec1 = B, `story:container-secret-keys-spec`): a
//! version's value is a map from key to text, written as `keys` and, in the same order, `values`;
//! a grant names one key, and the version it delivers holds it. The behaviours of
//! `weft.secrets.AddSecretVersion`, `GrantSecret` and `GrantPlatformSecret` on the ports of one
//! state file, and a row stored before keys, which reads as one value under the key `value`.

use std::path::PathBuf;
use std::sync::Arc;

use weft_impl::behaviour::{
    ScopeStorage, SecretBackendStorage, SecretGrantStorage, SecretStorage, SecretVersionStorage,
    WorkloadStorage,
};
use weft_impl::context::{mint, CallerAttributes};
use weft_impl::storage::codec::{Codec, Value};
use weft_impl::Ports;
use weft_platform::local::secret_store::ClusterStore;
use weft_types::primitives::{Timestamp, Uuid};
use weft_types::scope::{ScopeData, ScopeSnapshot, ScopeState};
use weft_types::secrets::obligations::{
    AddSecretVersionBehavior, GrantPlatformSecretBehavior, GrantSecretBehavior,
};
use weft_types::secrets::{
    AddSecretVersion, AddSecretVersionOutcome, DeliveryMode, DeliveryTarget, GrantPlatformSecret,
    GrantPlatformSecretOutcome, GrantSecret, GrantSecretOutcome, SecretBackendData,
    SecretBackendKind, SecretBackendSnapshot, SecretBackendState, SecretData, SecretGrantData,
    SecretGrantSnapshot, SecretGrantState, SecretKey, SecretName, SecretScope, SecretSnapshot,
    SecretState, SecretValue, SecretValueRef, SecretVersionData, SecretVersionSnapshot,
    SecretVersionState, VersionPin,
};
use weft_types::shared::{
    ArtifactDigest, ComponentName, PriorityClassName, RuntimeId, ScopeId, SecretBackendId,
    SecretGrantId, SecretId, SecretVersionId, WorkloadId, WorkloadIdentity,
};
use weft_types::workloads::{
    PackageKind, RestartMode, RestartPolicy, ServiceSettings, ShapeKind, ShapeSettings,
    WorkloadData, WorkloadSnapshot, WorkloadState,
};

/// A fresh directory under the test target directory.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("secret-keys")
        .join(format!("{name}-{}", mint()));
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    dir
}

/// The ports of a new state file, the caller acting in `scope`, with a cluster store, and one
/// `Active` secret of scope `kind` in `scope` on a `ClusterStore` backend: the ports, the
/// scope and the secret.
fn world(name: &str, kind: SecretScope) -> (Ports, ScopeId, SecretId) {
    let dir = scratch(name);
    let mut ports = Ports::open(&dir.join("state.db")).expect("the state file opens");
    ports.set_secret_store(Arc::new(
        ClusterStore::open(&dir.join("store")).expect("the store opens"),
    ));
    let scope_id = ScopeId(Uuid(mint()));
    ports.set_caller(CallerAttributes {
        scope_id: Some(scope_id.0 .0.clone()),
        ..CallerAttributes::default()
    });
    ScopeStorage::put(
        &mut ports,
        ScopeSnapshot {
            state: ScopeState::Open,
            data: ScopeData {
                scope_id: scope_id.clone(),
                name: "platform".to_owned(),
                placement: None,
                platform: Some(true),
                tolerations: None,
            },
        },
    );
    let backend_id = SecretBackendId(Uuid(mint()));
    SecretBackendStorage::put(
        &mut ports,
        SecretBackendSnapshot {
            state: SecretBackendState::Active,
            data: SecretBackendData {
                backend_id: backend_id.clone(),
                name: "cluster".to_owned(),
                kind: SecretBackendKind::ClusterStore,
                address: None,
            },
        },
    );
    let secret_id = SecretId(Uuid(mint()));
    SecretStorage::put(
        &mut ports,
        SecretSnapshot {
            state: SecretState::Active,
            data: SecretData {
                secret_id: secret_id.clone(),
                scope_id: scope_id.clone(),
                scope: kind,
                path: None,
                name: SecretName("tls".to_owned()),
                backend_id,
                managed_by: None,
            },
        },
    );
    (ports, scope_id, secret_id)
}

fn keys(names: &[&str]) -> Vec<SecretKey> {
    names.iter().map(|k| SecretKey((*k).to_owned())).collect()
}

fn add(
    ports: &mut Ports,
    scope_id: &ScopeId,
    secret_id: &SecretId,
    names: &[&str],
    values: &[&str],
) -> AddSecretVersionOutcome {
    ports
        .add_secret_version(AddSecretVersion {
            secret_id: secret_id.clone(),
            scope_id: scope_id.clone(),
            keys: keys(names),
            values: values
                .iter()
                .map(|v| SecretValue((*v).to_owned()))
                .collect(),
        })
        .expect("the behaviour answers")
}

/// The name of an outcome: its variant.
fn named<T: std::fmt::Debug>(outcome: &T) -> String {
    let text = format!("{outcome:?}");
    text.split([' ', '{', '('])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// A version of `secret_id` holding `names`, created at `at`, written as a row.
fn version(ports: &mut Ports, secret_id: &SecretId, names: &[&str], at: &str) -> SecretVersionId {
    let version_id = SecretVersionId(Uuid(mint()));
    let backend_id = SecretStorage::get(ports, secret_id)
        .expect("the secret")
        .data
        .backend_id;
    SecretVersionStorage::put(
        ports,
        SecretVersionSnapshot {
            state: SecretVersionState::Enabled,
            data: SecretVersionData {
                version_id: version_id.clone(),
                secret_id: secret_id.clone(),
                keys: keys(names),
                value_ref: SecretValueRef(format!("unread:{}", version_id.0 .0)),
                backend_id,
                created_at: Timestamp(at.to_owned()),
                disable_after: None,
            },
        },
    );
    version_id
}

fn grant(
    ports: &mut Ports,
    scope_id: &ScopeId,
    secret_id: &SecretId,
    key: &str,
    target: &str,
    pinned: Option<&SecretVersionId>,
) -> GrantSecretOutcome {
    ports
        .grant_secret(GrantSecret {
            secret_id: secret_id.clone(),
            scope_id: scope_id.clone(),
            key: SecretKey(key.to_owned()),
            identity: WorkloadIdentity(format!("{}/gateway", scope_id.0 .0)),
            mode: DeliveryMode::EnvVar,
            target: DeliveryTarget(target.to_owned()),
            pin: if pinned.is_some() {
                VersionPin::Pinned
            } else {
                VersionPin::Latest
            },
            pinned_version_id: pinned.cloned(),
        })
        .expect("the behaviour answers")
}

#[test]
fn a_version_is_refused_for_each_rule_of_its_keys_and_values_in_declaration_order() {
    let (mut ports, scope_id, secret_id) = world("refusals", SecretScope::Scope);
    let long = "k".repeat(254);
    let large = "v".repeat(65537);
    let cases: [(&[&str], &[&str], &str); 9] = [
        (&[], &[], "EmptyMap"),
        (&["a", "b"], &["1"], "KeysValuesMismatch"),
        (&["."], &["1"], "KeyNotAdmitted"),
        (&[".."], &["1"], "KeyNotAdmitted"),
        (&[long.as_str()], &["1"], "KeyNotAdmitted"),
        (&["a", "a"], &["1", "2"], "KeyTwice"),
        (&["a", "b"], &["1", ""], "EmptyValue"),
        (&["a", "b"], &["1", large.as_str()], "ValueTooLarge"),
        (&["value"], &[large.as_str()], "ValueTooLarge"),
    ];
    for (names, values, want) in cases {
        let outcome = add(&mut ports, &scope_id, &secret_id, names, values);
        assert_eq!(named(&outcome), want, "{names:?}");
    }
    // An input rule answers ahead of the caller's scope.
    let other = ScopeId(Uuid(mint()));
    assert_eq!(
        named(&add(&mut ports, &other, &secret_id, &[], &[])),
        "EmptyMap"
    );
    assert!(SecretVersionStorage::list(&ports).is_empty());
}

#[test]
fn a_version_of_one_key_is_added_holding_that_key() {
    let (mut ports, scope_id, secret_id) = world("one-key", SecretScope::Scope);
    let outcome = add(&mut ports, &scope_id, &secret_id, &["value"], &["s3cret"]);
    let AddSecretVersionOutcome::Added {
        secret_version_added,
    } = outcome
    else {
        panic!("not added: {outcome:?}");
    };
    let row = SecretVersionStorage::get(&ports, &secret_version_added.version_id)
        .expect("the version row");
    assert_eq!(row.data.keys, keys(&["value"]));
    let store = ports.secret_store().expect("the store");
    let value = store.get(&row.data.value_ref.0).expect("the stored value");
    assert_eq!(value.reveal_for_delivery(), "s3cret");
}

/// weft's cluster store holds one value per version until `story:container-secret-keys-delivery`:
/// a version of several keys is the external outcome `unavailable`, and nothing is stored.
#[test]
fn a_version_of_several_keys_is_unavailable_on_the_cluster_store() {
    let (mut ports, scope_id, secret_id) = world("two-keys", SecretScope::Scope);
    let outcome = add(
        &mut ports,
        &scope_id,
        &secret_id,
        &["tls.crt", "tls.key"],
        &["crt", "key"],
    );
    assert_eq!(named(&outcome), "Unavailable");
    assert!(SecretVersionStorage::list(&ports).is_empty());
}

#[test]
fn a_rotation_keeps_every_key_an_active_grant_following_latest_delivers() {
    let (mut ports, scope_id, secret_id) = world("granted-key", SecretScope::Scope);
    assert_eq!(
        named(&grant(
            &mut ports, &scope_id, &secret_id, "value", "TOKEN", None
        )),
        "Granted"
    );
    let outcome = add(&mut ports, &scope_id, &secret_id, &["other"], &["x"]);
    assert_eq!(named(&outcome), "GrantedKeyMissing");
    let outcome = add(&mut ports, &scope_id, &secret_id, &["value"], &["x"]);
    assert_eq!(named(&outcome), "Added");
    // A revoked grant names no key a rotation must keep.
    let mut row = SecretGrantStorage::list(&ports).remove(0);
    row.state = SecretGrantState::Revoked;
    SecretGrantStorage::put(&mut ports, row);
    let outcome = add(&mut ports, &scope_id, &secret_id, &["other"], &["x"]);
    assert_eq!(named(&outcome), "Added");
}

#[test]
fn a_grant_names_one_key_the_version_it_delivers_holds() {
    let (mut ports, scope_id, secret_id) = world("grant-key", SecretScope::Scope);
    let other = ScopeId(Uuid(mint()));
    // key-not-admitted answers ahead of the caller's scope.
    assert_eq!(
        named(&grant(&mut ports, &other, &secret_id, "..", "A", None)),
        "KeyNotAdmitted"
    );
    assert_eq!(
        named(&grant(
            &mut ports,
            &scope_id,
            &secret_id,
            &"k".repeat(254),
            "A",
            None
        )),
        "KeyNotAdmitted"
    );
    // No version yet: a grant following latest refuses no key.
    assert_eq!(
        named(&grant(
            &mut ports, &scope_id, &secret_id, "anything", "A", None
        )),
        "Granted"
    );
    let older = version(&mut ports, &secret_id, &["b"], "2026-11-30T10:00:00Z");
    version(&mut ports, &secret_id, &["a"], "2026-11-30T11:00:00Z");
    assert_eq!(
        named(&grant(&mut ports, &scope_id, &secret_id, "b", "B", None)),
        "KeyNotInLatest"
    );
    assert_eq!(
        named(&grant(
            &mut ports,
            &scope_id,
            &secret_id,
            "a",
            "C",
            Some(&older)
        )),
        "KeyNotInPinned"
    );
    assert_eq!(
        named(&grant(
            &mut ports,
            &scope_id,
            &secret_id,
            "b",
            "D",
            Some(&older)
        )),
        "Granted"
    );
    let GrantSecretOutcome::Granted { secret_granted } =
        grant(&mut ports, &scope_id, &secret_id, "a", "E", None)
    else {
        panic!("not granted");
    };
    let row = SecretGrantStorage::get(&ports, &secret_granted.grant_id).expect("the grant row");
    assert_eq!(row.data.key, SecretKey("a".to_owned()));
}

/// A `Defined` workload of `scope_id` holding `identity`.
fn part(ports: &mut Ports, scope_id: &ScopeId, identity: &WorkloadIdentity) {
    WorkloadStorage::put(
        ports,
        WorkloadSnapshot {
            state: WorkloadState::Defined,
            data: WorkloadData {
                workload_id: WorkloadId(Uuid(mint())),
                scope_id: scope_id.clone(),
                identity: identity.clone(),
                component: ComponentName("gateway".to_owned()),
                package_kind: PackageKind::Snippet,
                artifact_digest: ArtifactDigest("sha256:secret-keys".to_owned()),
                runtime_id: RuntimeId(Uuid(mint())),
                isolation: weft_types::shared::IsolationLevel::None,
                run_as: None,
                upgrade: None,
                volumes: None,
                ports: None,
                limits: None,
                process_priority: None,
                stop: None,
                prestart: None,
                restart: None,
                environment_files: None,
                environment: None,
                args: None,
                secret_files: None,
                scratch: None,
                spread: None,
                node: None,
                tolerations: None,
                network: None,
                shape: ShapeKind::Service,
                settings: ShapeSettings::Service(ServiceSettings { stateful: false }),
                claims: Vec::new(),
                processes: Vec::new(),
                restart_policy: RestartPolicy {
                    mode: RestartMode::Always,
                    backoff_initial_seconds: 1,
                    backoff_max_seconds: 60,
                    backoff_limit: 1,
                    backoff_window_seconds: 600,
                },
                priority: PriorityClassName("default".to_owned()),
            },
        },
    );
}

fn grant_platform(
    ports: &mut Ports,
    grantee: &WorkloadIdentity,
    target: &str,
) -> GrantPlatformSecretOutcome {
    ports
        .grant_platform_secret(GrantPlatformSecret {
            grant_id: SecretGrantId(Uuid(mint())),
            secret: SecretName("tls".to_owned()),
            grantee: grantee.clone(),
            delivery: DeliveryMode::EnvVar,
            target: DeliveryTarget(target.to_owned()),
        })
        .expect("the behaviour answers")
}

#[test]
fn a_platform_grant_grants_the_key_value_which_the_latest_version_holds() {
    let (mut ports, scope_id, secret_id) = world("platform", SecretScope::Platform);
    let gateway = WorkloadIdentity(format!("{}/gateway", scope_id.0 .0));
    part(&mut ports, &scope_id, &gateway);
    version(&mut ports, &secret_id, &["value"], "2026-11-30T10:00:00Z");
    let GrantPlatformSecretOutcome::Granted { secret_granted } =
        grant_platform(&mut ports, &gateway, "TOKEN")
    else {
        panic!("not granted");
    };
    let row = SecretGrantStorage::get(&ports, &secret_granted.grant_id).expect("the grant row");
    assert_eq!(row.data.key, SecretKey("value".to_owned()));
    version(&mut ports, &secret_id, &["other"], "2026-11-30T11:00:00Z");
    assert_eq!(
        named(&grant_platform(&mut ports, &gateway, "OTHER")),
        "KeyNotInLatest"
    );
}

/// A stored row as it is in the state file.
struct Raw(Value);

impl Codec for Raw {
    fn encode(&self) -> Value {
        self.0.clone()
    }
    fn decode(value: &Value) -> Result<Self, String> {
        Ok(Self(value.clone()))
    }
}

/// A version and a grant stored before keys hold no `keys` and no `key`: the version reads as
/// one value under the key `value`, and the grant as a grant of the key `value`.
#[test]
fn a_version_and_a_grant_stored_before_keys_read_the_key_value() {
    let (mut ports, scope_id, secret_id) = world("before-keys", SecretScope::Scope);
    let version_id = version(&mut ports, &secret_id, &["kept"], "2026-11-30T10:00:00Z");
    let grant_id = SecretGrantId(Uuid(mint()));
    SecretGrantStorage::put(
        &mut ports,
        SecretGrantSnapshot {
            state: SecretGrantState::Active,
            data: SecretGrantData {
                grant_id: grant_id.clone(),
                secret_id: secret_id.clone(),
                key: SecretKey("kept".to_owned()),
                identity: WorkloadIdentity(format!("{}/gateway", scope_id.0 .0)),
                mode: DeliveryMode::EnvVar,
                target: DeliveryTarget("TOKEN".to_owned()),
                pin: VersionPin::Latest,
                pinned_version_id: None,
            },
        },
    );
    let store = ports.store();
    for (entity, key, member) in [
        (
            "weft.secrets.SecretVersion",
            version_id.0 .0.clone(),
            "keys",
        ),
        ("weft.secrets.SecretGrant", grant_id.0 .0.clone(), "key"),
    ] {
        let Raw(mut row) = store.get::<String, Raw>(entity, &key).expect("the raw row");
        let data = row["data"].as_object_mut().expect("the row's data");
        assert!(data.remove(member).is_some(), "no {member}: {row}");
        store.put(entity, &key, &Raw(row));
    }
    let version = SecretVersionStorage::get(&ports, &version_id).expect("the version reads");
    assert_eq!(version.data.keys, keys(&["value"]));
    let grant = SecretGrantStorage::get(&ports, &grant_id).expect("the grant reads");
    assert_eq!(grant.data.key, SecretKey("value".to_owned()));
}

/// `story:cloudspec-pin-48a2311`, Acceptance 5 (cloudspec 48a2311, `too-many-keys`): a version
/// holds at most 64 keys. 65 keys answer `TooManyKeys`, after `keys-values-mismatch` and ahead of
/// `key-not-admitted`; 64 keys pass the rule (and are `Unavailable` on the cluster store, which
/// holds one value per version). Nothing is stored.
#[test]
fn a_version_of_65_keys_answers_too_many_keys() {
    let (mut ports, scope_id, secret_id) = world("too-many-keys", SecretScope::Scope);
    let names: Vec<String> = (0..65).map(|n| format!("k{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let values = vec!["1"; 65];
    assert_eq!(
        named(&add(&mut ports, &scope_id, &secret_id, &names, &values)),
        "TooManyKeys"
    );
    assert_eq!(
        named(&add(
            &mut ports,
            &scope_id,
            &secret_id,
            &names,
            &values[..64]
        )),
        "KeysValuesMismatch"
    );
    let mut dotted = names.clone();
    dotted[0] = ".";
    assert_eq!(
        named(&add(&mut ports, &scope_id, &secret_id, &dotted, &values)),
        "TooManyKeys"
    );
    assert_eq!(
        named(&add(
            &mut ports,
            &scope_id,
            &secret_id,
            &names[..64],
            &values[..64]
        )),
        "Unavailable"
    );
    assert!(SecretVersionStorage::list(&ports).is_empty());
}

/// `story:cloudspec-pin-48a2311`, Acceptance 5 (cloudspec 48a2311, `values-too-large`, external
/// with `before_row`): the values of a version together hold at most 983040 bytes of UTF-8. 16
/// values of 61442 bytes (30721 two-byte characters each, under the single-value limit of 65536
/// bytes; 491536 characters together) answer `ValuesTooLarge`, also for a caller of another
/// scope (the rule reads the input alone, ahead of every row check), and after
/// `value-too-large`; 16 values of 61440 bytes, 983040 together, pass the rule. Nothing is
/// stored.
#[test]
fn values_over_983040_bytes_together_answer_values_too_large() {
    let (mut ports, scope_id, secret_id) = world("values-too-large", SecretScope::Scope);
    let names: Vec<String> = (0..16).map(|n| format!("k{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let over = "\u{e9}".repeat(30721);
    assert_eq!(over.len(), 61442);
    let values = vec![over.as_str(); 16];
    assert_eq!(
        named(&add(&mut ports, &scope_id, &secret_id, &names, &values)),
        "ValuesTooLarge"
    );
    let other = ScopeId(Uuid(mint()));
    assert_eq!(
        named(&add(&mut ports, &other, &secret_id, &names, &values)),
        "ValuesTooLarge"
    );
    let single = "v".repeat(65537);
    let mut one_too_large = values.clone();
    one_too_large[0] = single.as_str();
    assert_eq!(
        named(&add(
            &mut ports,
            &scope_id,
            &secret_id,
            &names,
            &one_too_large
        )),
        "ValueTooLarge"
    );
    let at_bound = "v".repeat(61440);
    let values = vec![at_bound.as_str(); 16];
    assert_eq!(
        named(&add(&mut ports, &scope_id, &secret_id, &names, &values)),
        "Unavailable"
    );
    assert!(SecretVersionStorage::list(&ports).is_empty());
}

/// `story:cloudspec-pin-48a2311`, Outcome 5 (cloudspec 48a2311: `weft.secrets.SecretGranted`
/// carries `key`): the event of `GrantSecret` names the key the grant names, and the event of
/// `GrantPlatformSecret` the key `value`, as their stored grants do.
#[test]
fn the_granted_event_names_the_key_of_its_grant() {
    let (mut ports, scope_id, secret_id) = world("event-key", SecretScope::Scope);
    version(&mut ports, &secret_id, &["api_key"], "2026-11-30T10:00:00Z");
    let GrantSecretOutcome::Granted { secret_granted } = grant(
        &mut ports, &scope_id, &secret_id, "api_key", "API_KEY", None,
    ) else {
        panic!("not granted");
    };
    assert_eq!(secret_granted.key, Some(SecretKey("api_key".to_owned())));
    let row = SecretGrantStorage::get(&ports, &secret_granted.grant_id).expect("the grant row");
    assert_eq!(row.data.key, SecretKey("api_key".to_owned()));

    let (mut ports, scope_id, secret_id) = world("platform-event-key", SecretScope::Platform);
    let gateway = WorkloadIdentity(format!("{}/gateway", scope_id.0 .0));
    part(&mut ports, &scope_id, &gateway);
    version(&mut ports, &secret_id, &["value"], "2026-11-30T10:00:00Z");
    let GrantPlatformSecretOutcome::Granted { secret_granted } =
        grant_platform(&mut ports, &gateway, "TOKEN")
    else {
        panic!("not granted");
    };
    assert_eq!(secret_granted.key, Some(SecretKey("value".to_owned())));
}
