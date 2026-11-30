//! `weft.secrets.GrantPlatformSecret` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:member-secret-grants`; run by the control host, `story:claude-member-secrets`), in
//! declaration order: the target rules of a file and of a variable, `grant-taken` (a grant of that
//! identity exists), `not-platform-secret` (no `Active` `Platform` secret of that name in an open
//! scope marked as the platform's), `grantee-not-platform-part` (no `Defined` workload of that
//! scope holds the grantee's identity), `key-not-in-latest` (a newest version of an `Active`
//! `Platform` secret of that name, in any scope, holds no value under the key `value`; cloudspec
//! e3d24e0), `target-taken` (an `Active` grant delivers to that target of the grantee);
//! `granted` otherwise, of the key `value`, pinned to the latest version; the grant and its
//! `SecretGranted` event name the key (cloudspec 48a2311).

use crate::behaviour::{ScopeStorage, SecretGrantStorage, SecretStorage, WorkloadStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::scope::ScopeState;
use weft_types::secrets::obligations::GrantPlatformSecretBehavior;
use weft_types::secrets::{
    DeliveryMode, GrantPlatformSecret, GrantPlatformSecretOutcome, GranteeNotPlatformPart,
    KeyNotInVersion, NotPlatformSecret, SecretGrantData, SecretGrantSnapshot, SecretGrantState,
    SecretGranted, SecretKey, SecretScope, SecretState, StateConflict, TargetNotAdmitted,
    TargetTaken, VersionPin,
};
use weft_types::workloads::WorkloadState;

use crate::behaviours::grant_secret::{file_not_admitted, latest_lacks, variable_not_admitted};
use crate::Ports;

/// The one key a platform grant names: a secret of the platform holds one credential
/// (cloudspec e3d24e0).
const PLATFORM_KEY: &str = "value";

impl GrantPlatformSecretBehavior for Ports {
    fn grant_platform_secret(
        &mut self,
        input: GrantPlatformSecret,
    ) -> Result<GrantPlatformSecretOutcome, UnmetObligation> {
        let target = &input.target.0;
        if input.delivery == DeliveryMode::File && file_not_admitted(target) {
            return Ok(GrantPlatformSecretOutcome::FileTargetNotAdmitted {
                error: TargetNotAdmitted,
            });
        }
        if input.delivery == DeliveryMode::EnvVar && variable_not_admitted(target) {
            return Ok(GrantPlatformSecretOutcome::VariableTargetNotAdmitted {
                error: TargetNotAdmitted,
            });
        }
        if SecretGrantStorage::get(self, &input.grant_id).is_some() {
            return Ok(GrantPlatformSecretOutcome::GrantTaken {
                error: StateConflict,
            });
        }
        let secret = SecretStorage::list(self).into_iter().find(|row| {
            row.data.name == input.secret
                && row.data.scope == SecretScope::Platform
                && row.state == SecretState::Active
                && ScopeStorage::get(self, &row.data.scope_id).is_some_and(|scope| {
                    scope.data.platform == Some(true) && scope.state == ScopeState::Open
                })
        });
        let Some(secret) = secret else {
            return Ok(GrantPlatformSecretOutcome::NotPlatformSecret {
                error: NotPlatformSecret,
            });
        };
        let part = WorkloadStorage::list(self).iter().any(|row| {
            row.state == WorkloadState::Defined
                && row.data.scope_id == secret.data.scope_id
                && row.data.identity == input.grantee
        });
        if !part {
            return Ok(GrantPlatformSecretOutcome::GranteeNotPlatformPart {
                error: GranteeNotPlatformPart,
            });
        }
        let key = SecretKey(PLATFORM_KEY.to_owned());
        if SecretStorage::list(self).iter().any(|row| {
            row.data.name == input.secret
                && row.data.scope == SecretScope::Platform
                && row.state == SecretState::Active
                && latest_lacks(self, &row.data.secret_id, &key)
        }) {
            return Ok(GrantPlatformSecretOutcome::KeyNotInLatest {
                error: KeyNotInVersion,
            });
        }
        if SecretGrantStorage::list(self).iter().any(|row| {
            row.data.identity == input.grantee
                && row.data.target == input.target
                && row.state == SecretGrantState::Active
        }) {
            return Ok(GrantPlatformSecretOutcome::TargetTaken { error: TargetTaken });
        }
        SecretGrantStorage::put(
            self,
            SecretGrantSnapshot {
                state: SecretGrantState::Active,
                data: SecretGrantData {
                    grant_id: input.grant_id.clone(),
                    secret_id: secret.data.secret_id.clone(),
                    key: key.clone(),
                    identity: input.grantee.clone(),
                    mode: input.delivery,
                    target: input.target,
                    pin: VersionPin::Latest,
                    pinned_version_id: None,
                },
            },
        );
        Ok(GrantPlatformSecretOutcome::Granted {
            secret_granted: SecretGranted {
                grant_id: input.grant_id,
                secret_id: secret.data.secret_id,
                key: Some(key),
                identity: input.grantee,
                mode: input.delivery,
                pin: VersionPin::Latest,
            },
        })
    }
}
