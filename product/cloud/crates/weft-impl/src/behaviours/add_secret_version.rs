//! `weft.secrets.AddSecretVersion` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:ports-cloud-secret-store-local`), in declaration order: `empty-value`,
//! `value-too-large` (over 65536 bytes of UTF-8), `not-callers-scope`, `no-such-secret`,
//! `secret-of-other-scope`, `secret-deleted`; `unavailable` decided by the port `secret-store`:
//! the secret's backend must be a `ClusterStore` the control host set a store for, and the store
//! must write the value ([`weft_platform::cloud::SecretStore::put`]); `added` otherwise, the
//! version `Enabled` with the store's reference.
//!
//! The value goes to the store and nowhere else: not into a row, an event or the answer. The
//! store writes it before the unit of work commits; a unit that commits nothing afterwards leaves
//! a value no version names.

use crate::behaviour::{Context, SecretBackendStorage, SecretStorage, SecretVersionStorage};
use weft_platform::cloud::Secret;
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::secrets::obligations::AddSecretVersionBehavior;
use weft_types::secrets::{
    AddSecretVersion, AddSecretVersionOutcome, BackendUnavailable, EmptyValue, NoSuchSecret,
    SecretBackendKind, SecretState, SecretValueRef, SecretVersionAdded, SecretVersionData,
    SecretVersionSnapshot, SecretVersionState, ValueTooLarge,
};
use weft_types::shared::SecretVersionId;

use crate::context::mint;
use crate::Ports;

/// The most bytes a value holds (`weft.secrets.SecretValue`).
const MAX_VALUE_BYTES: usize = 65536;

impl AddSecretVersionBehavior for Ports {
    fn add_secret_version(
        &mut self,
        input: AddSecretVersion,
    ) -> Result<AddSecretVersionOutcome, UnmetObligation> {
        let value = Secret::new(input.value.0);
        if value.reveal_for_delivery().is_empty() {
            return Ok(AddSecretVersionOutcome::EmptyValue { error: EmptyValue });
        }
        if value.reveal_for_delivery().len() > MAX_VALUE_BYTES {
            return Ok(AddSecretVersionOutcome::ValueTooLarge {
                error: ValueTooLarge,
            });
        }
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(AddSecretVersionOutcome::NotCallersScope {
                error: NoSuchSecret,
            });
        }
        let Some(secret) = SecretStorage::get(self, &input.secret_id) else {
            return Ok(AddSecretVersionOutcome::NoSuchSecret {
                error: NoSuchSecret,
            });
        };
        if secret.data.scope_id != input.scope_id {
            return Ok(AddSecretVersionOutcome::SecretOfOtherScope {
                error: NoSuchSecret,
            });
        }
        if secret.state == SecretState::Deleted {
            return Ok(AddSecretVersionOutcome::SecretDeleted {
                error: NoSuchSecret,
            });
        }
        let version_id = SecretVersionId(Uuid(mint()));
        let cluster_store = SecretBackendStorage::get(self, &secret.data.backend_id)
            .is_some_and(|backend| backend.data.kind == SecretBackendKind::ClusterStore);
        let stored = self
            .secret_store()
            .filter(|_| cluster_store)
            .and_then(|store| {
                store
                    .put(&input.secret_id.0 .0, &version_id.0 .0, &value)
                    .ok()
            });
        let Some(value_ref) = stored else {
            return Ok(AddSecretVersionOutcome::Unavailable {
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
                    value_ref: SecretValueRef(value_ref),
                    backend_id: secret.data.backend_id,
                    created_at,
                    disable_after: None,
                },
            },
        );
        Ok(AddSecretVersionOutcome::Added {
            secret_version_added: SecretVersionAdded {
                secret_id: input.secret_id,
                version_id,
            },
        })
    }
}
