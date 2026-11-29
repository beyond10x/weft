//! `weft.secrets.DeliverSecret` (`ess/5-runtime/secrets.yaml`, weft's own,
//! `story:ports-cloud-secret-store-local`): the control plane's decision to deliver one version
//! to a starting instance, and its audit record, `weft.secrets.SecretDelivery`. In declaration
//! order: `no-grant`, `no-such-version`, `no-such-instance`, `no-identity-document`,
//! `grant-revoked`, `grant-for-other-identity`, `grant-for-other-secret`,
//! `version-of-other-secret`, `version-disabled`, `not-the-pinned-version`,
//! `not-the-latest-version` (a grant following `latest` and a version of the secret created after
//! the one asked for), `not-at-start` (the instance is not `Starting`),
//! `identity-document-of-other-instance`, `identity-document-not-live`,
//! `document-of-other-account`; then the externals, decided here:
//!
//! - `document-outside-secret-path`: the secret has a path and the document's workload identity
//!   does not lie under it (whole segments);
//! - `identity-unverified`: the document is past its `expires_at`, or its workload identity is not
//!   the input's identity. No signature is checked: this build signs no document;
//! - `unavailable`: the port `secret-store` does not return the version's value (no store set, a
//!   disabled value, or a value the store cannot read);
//!
//! and `delivered` otherwise. The value is read only to decide `unavailable` and dropped; the
//! caller that delivers it reads it again by the version's reference.

use crate::behaviour::{
    IdentityDocumentStorage, InstanceStorage, SecretDeliveryStorage, SecretGrantStorage,
    SecretStorage, SecretVersionStorage,
};
use crate::behaviours::grant_secret::lies_under;
use weft_types::identity::IdentityDocumentState;
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::secrets::obligations::DeliverSecretBehavior;
use weft_types::secrets::{
    BackendUnavailable, DeliverSecret, DeliverSecretOutcome, GrantRevoked, IdentityOutsideScope,
    IdentityUnverified, InstanceOutsideAccount, NoGrant, NoSuchVersion, NotAtStart,
    SecretDelivered, SecretDeliveryData, SecretDeliverySnapshot, SecretDeliveryState,
    SecretGrantState, SecretVersionState, VersionDisabled, VersionNotGranted, VersionOfOtherSecret,
    VersionPin,
};
use weft_types::shared::SecretDeliveryId;
use weft_types::workloads::InstanceState;

use crate::context::{instant, mint, timestamp};
use crate::Ports;

impl DeliverSecretBehavior for Ports {
    #[allow(clippy::too_many_lines)]
    fn deliver_secret(
        &mut self,
        input: DeliverSecret,
    ) -> Result<DeliverSecretOutcome, UnmetObligation> {
        use DeliverSecretOutcome as O;
        let Some(grant) = SecretGrantStorage::get(self, &input.grant_id) else {
            return Ok(O::NoGrant { error: NoGrant });
        };
        let Some(version) = SecretVersionStorage::get(self, &input.version_id) else {
            return Ok(O::NoSuchVersion {
                error: NoSuchVersion,
            });
        };
        let Some(instance) = InstanceStorage::get(self, &input.instance_id) else {
            return Ok(O::NoSuchInstance { error: NotAtStart });
        };
        let Some(document) = IdentityDocumentStorage::get(self, &input.identity_document_id) else {
            return Ok(O::NoIdentityDocument {
                error: IdentityUnverified,
            });
        };
        if grant.state == SecretGrantState::Revoked {
            return Ok(O::GrantRevoked {
                error: GrantRevoked,
            });
        }
        if grant.data.identity != input.identity {
            return Ok(O::GrantForOtherIdentity { error: NoGrant });
        }
        if grant.data.secret_id != input.secret_id {
            return Ok(O::GrantForOtherSecret { error: NoGrant });
        }
        if version.data.secret_id != input.secret_id {
            return Ok(O::VersionOfOtherSecret {
                error: VersionOfOtherSecret,
            });
        }
        if version.state != SecretVersionState::Enabled {
            return Ok(O::VersionDisabled {
                error: VersionDisabled,
            });
        }
        if grant.data.pin == VersionPin::Pinned
            && grant.data.pinned_version_id.as_ref() != Some(&input.version_id)
        {
            return Ok(O::NotThePinnedVersion {
                error: VersionNotGranted,
            });
        }
        let created = instant(&version.data.created_at);
        let newer = SecretVersionStorage::list(self).iter().any(|other| {
            other.data.secret_id == input.secret_id
                && instant(&other.data.created_at)
                    .zip(created)
                    .is_some_and(|(other, asked)| other > asked)
        });
        if grant.data.pin == VersionPin::Latest && newer {
            return Ok(O::NotTheLatestVersion {
                error: VersionNotGranted,
            });
        }
        if instance.state != InstanceState::Starting {
            return Ok(O::NotAtStart { error: NotAtStart });
        }
        if document.data.instance_id != input.instance_id {
            return Ok(O::IdentityDocumentOfOtherInstance {
                error: IdentityUnverified,
            });
        }
        if matches!(
            document.state,
            IdentityDocumentState::Expired | IdentityDocumentState::Revoked
        ) {
            return Ok(O::IdentityDocumentNotLive {
                error: IdentityUnverified,
            });
        }
        let secret = SecretStorage::get(self, &input.secret_id);
        if secret
            .as_ref()
            .is_some_and(|secret| secret.data.scope_id != document.data.scope_id)
        {
            return Ok(O::DocumentOfOtherAccount {
                error: InstanceOutsideAccount,
            });
        }
        let path = secret.as_ref().and_then(|secret| secret.data.path.clone());
        if path.is_some_and(|path| !lies_under(&document.data.workload_identity.0, &path.0)) {
            return Ok(O::DocumentOutsideSecretPath {
                error: IdentityOutsideScope,
            });
        }
        let now = self.now();
        let expired = instant(&document.data.expires_at).is_none_or(|expires| expires <= now);
        if expired || document.data.workload_identity != input.identity {
            return Ok(O::IdentityUnverified {
                error: IdentityUnverified,
            });
        }
        let readable = self
            .secret_store()
            .is_some_and(|store| store.get(&version.data.value_ref.0).is_ok());
        if !readable {
            return Ok(O::Unavailable {
                error: BackendUnavailable,
            });
        }
        let delivery_id = SecretDeliveryId(Uuid(mint()));
        let delivered_at = timestamp(now);
        SecretDeliveryStorage::put(
            self,
            SecretDeliverySnapshot {
                state: SecretDeliveryState::Recorded,
                data: SecretDeliveryData {
                    delivery_id: delivery_id.clone(),
                    secret_id: input.secret_id.clone(),
                    version_id: input.version_id.clone(),
                    grant_id: input.grant_id,
                    instance_id: input.instance_id.clone(),
                    identity: input.identity,
                    identity_document_id: input.identity_document_id,
                    delivered_at: delivered_at.clone(),
                },
            },
        );
        Ok(O::Delivered {
            secret_delivered: SecretDelivered {
                delivery_id,
                secret_id: input.secret_id,
                version_id: input.version_id,
                instance_id: input.instance_id,
                delivered_at,
            },
        })
    }
}
