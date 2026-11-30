//! `weft.secrets.AddSecretVersion` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:ports-cloud-secret-store-local`; the keys of a version, cloudspec e3d24e0,
//! `story:container-secret-keys-spec`), in declaration order: `empty-map` (no key),
//! `keys-values-mismatch` (not one value per key), `too-many-keys` (more than 64 keys, cloudspec
//! 48a2311), `key-not-admitted` (a key of no character, of
//! more than 253, or `.` or `..`), `key-twice`, `empty-value` and `value-too-large` (over 65536
//! bytes of UTF-8), each for every value, `values-too-large` (the external rule of cloudspec
//! 48a2311, decided here from the input alone: the UTF-8 bytes of every value together over
//! 983040), `not-callers-scope`, `no-such-secret`,
//! `secret-of-other-scope`, `secret-deleted`, `granted-key-missing` (an `Active` grant of the
//! secret following `Latest` names a key the value lacks); `unavailable` decided by the port
//! `secret-store`: the secret's backend must be a `ClusterStore` the control host set a store
//! for, the value must hold one key, and the store must write it
//! ([`weft_platform::cloud::SecretStore::put`]); `added` otherwise, the version `Enabled` with the
//! store's reference and the keys.
//!
//! The store holds one value per version, so a value of several keys is `unavailable` until the
//! delivery of every key (`story:container-secret-keys-delivery`). A value of one key is stored
//! as before, whatever its key: `weft secret set` and the console write the key `value`.
//!
//! The value goes to the store and nowhere else: not into a row, an event or the answer. The
//! store writes it before the unit of work commits; a unit that commits nothing afterwards leaves
//! a value no version names.

use std::collections::BTreeSet;

use crate::behaviour::{
    Context, SecretBackendStorage, SecretGrantStorage, SecretStorage, SecretVersionStorage,
};
use crate::behaviours::grant_secret::key_not_admitted;
use weft_platform::cloud::Secret;
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::secrets::obligations::AddSecretVersionBehavior;
use weft_types::secrets::{
    AddSecretVersion, AddSecretVersionOutcome, BackendUnavailable, EmptyMap, EmptyValue,
    GrantedKeyMissing, KeyNotAdmitted, KeyTwice, KeysValuesMismatch, NoSuchSecret,
    SecretBackendKind, SecretGrantState, SecretState, SecretValueRef, SecretVersionAdded,
    SecretVersionData, SecretVersionSnapshot, SecretVersionState, TooManyKeys, ValueTooLarge,
    ValuesTooLarge, VersionPin,
};
use weft_types::shared::SecretVersionId;

use crate::context::mint;
use crate::Ports;

/// The most bytes a value holds (`weft.secrets.SecretValue`).
const MAX_VALUE_BYTES: usize = 65536;

/// The most keys a version holds (`too-many-keys`, the rule at `weft.secrets.SecretKey`).
const MAX_KEYS: usize = 64;

/// The most bytes the values of a version hold together (`values-too-large`, the rule at
/// `weft.secrets.SecretKey`: 960 KiB).
const MAX_VALUES_BYTES: usize = 983_040;

impl AddSecretVersionBehavior for Ports {
    #[allow(clippy::too_many_lines)]
    fn add_secret_version(
        &mut self,
        input: AddSecretVersion,
    ) -> Result<AddSecretVersionOutcome, UnmetObligation> {
        use AddSecretVersionOutcome as O;
        if input.keys.is_empty() {
            return Ok(O::EmptyMap { error: EmptyMap });
        }
        if input.keys.len() != input.values.len() {
            return Ok(O::KeysValuesMismatch {
                error: KeysValuesMismatch,
            });
        }
        if input.keys.len() > MAX_KEYS {
            return Ok(O::TooManyKeys { error: TooManyKeys });
        }
        if input.keys.iter().any(key_not_admitted) {
            return Ok(O::KeyNotAdmitted {
                error: KeyNotAdmitted,
            });
        }
        let distinct: BTreeSet<&str> = input.keys.iter().map(|key| key.0.as_str()).collect();
        if distinct.len() != input.keys.len() {
            return Ok(O::KeyTwice { error: KeyTwice });
        }
        if input.values.iter().any(|value| value.0.is_empty()) {
            return Ok(O::EmptyValue { error: EmptyValue });
        }
        if input
            .values
            .iter()
            .any(|value| value.0.len() > MAX_VALUE_BYTES)
        {
            return Ok(O::ValueTooLarge {
                error: ValueTooLarge,
            });
        }
        if input
            .values
            .iter()
            .map(|value| value.0.len())
            .sum::<usize>()
            > MAX_VALUES_BYTES
        {
            return Ok(O::ValuesTooLarge {
                error: ValuesTooLarge,
            });
        }
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(O::NotCallersScope {
                error: NoSuchSecret,
            });
        }
        let Some(secret) = SecretStorage::get(self, &input.secret_id) else {
            return Ok(O::NoSuchSecret {
                error: NoSuchSecret,
            });
        };
        if secret.data.scope_id != input.scope_id {
            return Ok(O::SecretOfOtherScope {
                error: NoSuchSecret,
            });
        }
        if secret.state == SecretState::Deleted {
            return Ok(O::SecretDeleted {
                error: NoSuchSecret,
            });
        }
        if SecretGrantStorage::list(self).iter().any(|grant| {
            grant.data.secret_id == input.secret_id
                && grant.state == SecretGrantState::Active
                && grant.data.pin == VersionPin::Latest
                && !input.keys.contains(&grant.data.key)
        }) {
            return Ok(O::GrantedKeyMissing {
                error: GrantedKeyMissing,
            });
        }
        let version_id = SecretVersionId(Uuid(mint()));
        let cluster_store = SecretBackendStorage::get(self, &secret.data.backend_id)
            .is_some_and(|backend| backend.data.kind == SecretBackendKind::ClusterStore);
        let one = match input.values.as_slice() {
            [value] => Some(Secret::new(value.0.clone())),
            _ => None,
        };
        let stored = self
            .secret_store()
            .filter(|_| cluster_store)
            .zip(one)
            .and_then(|(store, value)| {
                store
                    .put(&input.secret_id.0 .0, &version_id.0 .0, &value)
                    .ok()
            });
        let Some(value_ref) = stored else {
            return Ok(O::Unavailable {
                error: BackendUnavailable,
            });
        };
        let created_at = Context::generate_timestamp(self);
        SecretVersionStorage::put(
            self,
            SecretVersionSnapshot {
                state: SecretVersionState::Enabled,
                data: SecretVersionData {
                    version_id: version_id.clone(),
                    secret_id: input.secret_id.clone(),
                    keys: input.keys,
                    value_ref: SecretValueRef(value_ref),
                    backend_id: secret.data.backend_id,
                    created_at,
                    disable_after: None,
                },
            },
        );
        Ok(O::Added {
            secret_version_added: SecretVersionAdded {
                secret_id: input.secret_id,
                version_id,
            },
        })
    }
}
