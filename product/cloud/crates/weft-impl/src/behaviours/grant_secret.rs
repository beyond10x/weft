//! `weft.secrets.GrantSecret` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:ports-cloud-secret-store-local`), in declaration order: the two pin guards, the target
//! rules of a file and of a variable, `key-not-admitted` (the rule of `weft.secrets.SecretKey`,
//! cloudspec e3d24e0), `not-callers-scope`, `no-such-secret`, `no-such-version`,
//! `secret-of-other-scope`, `secret-deleted`, `grantee-not-platform-part` (a `Platform` secret only to a
//! `Defined` workload of the platform's marked scope, cloudspec 7cc0c24), `version-of-other-secret`, `version-disabled`,
//! `key-not-in-pinned` (the pinned version holds no value under the key), `key-not-in-latest` (a
//! grant following `Latest`: the newest version by `created_at` holds none; a secret with no
//! version refuses no key), `target-taken`; `identity-outside-scope` decided here: the identity's first segment is the
//! secret's scope, and a formation or environment secret's path is a whole-segment prefix of the
//! identity; `granted` otherwise, the grant and its `SecretGranted` event naming the key
//! (cloudspec 48a2311).

use crate::behaviour::{
    Context, ScopeStorage, SecretGrantStorage, SecretStorage, SecretVersionStorage, WorkloadStorage,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::secrets::obligations::GrantSecretBehavior;
use weft_types::secrets::{
    DeliveryMode, GrantSecret, GrantSecretOutcome, GranteeNotPlatformPart, IdentityOutsideScope,
    KeyNotAdmitted, KeyNotInVersion, NoSuchSecret, NoSuchVersion, PinMismatch, SecretGrantData,
    SecretGrantSnapshot, SecretGrantState, SecretGranted, SecretKey, SecretScope, SecretState,
    SecretVersionState, TargetNotAdmitted, TargetTaken, VersionDisabled, VersionPin,
};
use weft_types::shared::{ScopeId, SecretGrantId, SecretId, WorkloadIdentity};
use weft_types::workloads::WorkloadState;

use crate::context::{instant, mint};
use crate::Ports;

/// Whether `target` breaks the rule of a file target.
pub(crate) fn file_not_admitted(target: &str) -> bool {
    target.chars().count() > 4095
        || ["/", "/proc", "/sys", "/dev", "/run/credentials"].contains(&target)
        || ["/proc/", "/sys/", "/dev/", "/run/credentials/"]
            .iter()
            .any(|prefix| target.starts_with(prefix))
        || ["/", "/.", "/.."].iter().any(|end| target.ends_with(end))
        || ["//", "/./", "/../"]
            .iter()
            .any(|part| target.contains(part))
        || !target.starts_with('/')
}

/// Whether `target` breaks the rule of a variable target.
pub(crate) fn variable_not_admitted(target: &str) -> bool {
    target.is_empty()
        || target.contains(['/', '.', '-'])
        || target.starts_with(|first: char| first.is_ascii_digit())
}

/// Whether `key` breaks the rule of a key (`weft.secrets.SecretKey`, `key-not-admitted`): no
/// character, more than 253, `.` or `..`, or a character outside the type's alphabet.
pub(crate) fn key_not_admitted(key: &SecretKey) -> bool {
    let count = key.0.chars().count();
    !(1..=253).contains(&count)
        || key.0 == "."
        || key.0 == ".."
        || key.broken_constraint().is_some()
}

/// Whether a newest version of `secret_id` (one no version of the secret was created after)
/// holds no value under `key` (`key-not-in-latest`); `false` for a secret with no version.
pub(crate) fn latest_lacks(ports: &Ports, secret_id: &SecretId, key: &SecretKey) -> bool {
    let versions: Vec<_> = SecretVersionStorage::list(ports)
        .into_iter()
        .filter(|version| version.data.secret_id == *secret_id)
        .collect();
    versions.iter().any(|version| {
        let created = instant(&version.data.created_at);
        let newer = versions.iter().any(|other| {
            instant(&other.data.created_at)
                .zip(created)
                .is_some_and(|(other, this)| other > this)
        });
        !newer && !version.data.keys.contains(key)
    })
}

/// Whether `identity` is a part of the platform (`grantee-not-platform-part`, cloudspec 7cc0c24,
/// `story:platform-scope-marker`): a `Defined` workload of `scope_id` holds it, and that scope is
/// marked as the platform's. The identity's text decides nothing.
fn platform_part(ports: &Ports, scope_id: &ScopeId, identity: &WorkloadIdentity) -> bool {
    ScopeStorage::get(ports, scope_id).is_some_and(|scope| scope.data.platform == Some(true))
        && WorkloadStorage::list(ports).iter().any(|row| {
            row.state == WorkloadState::Defined
                && row.data.scope_id == *scope_id
                && row.data.identity == *identity
        })
}

/// Whether `prefix` is `identity` or a whole-segment prefix of it.
pub(crate) fn lies_under(identity: &str, prefix: &str) -> bool {
    identity == prefix
        || identity
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

impl GrantSecretBehavior for Ports {
    fn grant_secret(&mut self, input: GrantSecret) -> Result<GrantSecretOutcome, UnmetObligation> {
        match (input.pin, input.pinned_version_id.is_some()) {
            (VersionPin::Pinned, false) => {
                return Ok(GrantSecretOutcome::PinnedWithoutVersion { error: PinMismatch });
            }
            (VersionPin::Latest, true) => {
                return Ok(GrantSecretOutcome::LatestWithVersion { error: PinMismatch });
            }
            _ => {}
        }
        let target = &input.target.0;
        if input.mode == DeliveryMode::File && file_not_admitted(target) {
            return Ok(GrantSecretOutcome::FileTargetNotAdmitted {
                error: TargetNotAdmitted,
            });
        }
        if input.mode == DeliveryMode::EnvVar && variable_not_admitted(target) {
            return Ok(GrantSecretOutcome::VariableTargetNotAdmitted {
                error: TargetNotAdmitted,
            });
        }
        if key_not_admitted(&input.key) {
            return Ok(GrantSecretOutcome::KeyNotAdmitted {
                error: KeyNotAdmitted,
            });
        }
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(GrantSecretOutcome::NotCallersScope {
                error: NoSuchSecret,
            });
        }
        let Some(secret) = SecretStorage::get(self, &input.secret_id) else {
            return Ok(GrantSecretOutcome::NoSuchSecret {
                error: NoSuchSecret,
            });
        };
        let pinned = match &input.pinned_version_id {
            Some(version_id) => match SecretVersionStorage::get(self, version_id) {
                Some(version) => Some(version),
                None => {
                    return Ok(GrantSecretOutcome::NoSuchVersion {
                        error: NoSuchVersion,
                    });
                }
            },
            None => None,
        };
        if secret.data.scope_id != input.scope_id {
            return Ok(GrantSecretOutcome::SecretOfOtherScope {
                error: NoSuchSecret,
            });
        }
        if secret.state == SecretState::Deleted {
            return Ok(GrantSecretOutcome::SecretDeleted {
                error: NoSuchSecret,
            });
        }
        if secret.data.scope == SecretScope::Platform
            && !platform_part(self, &secret.data.scope_id, &input.identity)
        {
            return Ok(GrantSecretOutcome::GranteeNotPlatformPart {
                error: GranteeNotPlatformPart,
            });
        }
        if let Some(version) = &pinned {
            if version.data.secret_id != input.secret_id {
                return Ok(GrantSecretOutcome::VersionOfOtherSecret {
                    error: NoSuchVersion,
                });
            }
            if version.state != SecretVersionState::Enabled {
                return Ok(GrantSecretOutcome::VersionDisabled {
                    error: VersionDisabled,
                });
            }
            if !version.data.keys.contains(&input.key) {
                return Ok(GrantSecretOutcome::KeyNotInPinned {
                    error: KeyNotInVersion,
                });
            }
        }
        if input.pin == VersionPin::Latest && latest_lacks(self, &input.secret_id, &input.key) {
            return Ok(GrantSecretOutcome::KeyNotInLatest {
                error: KeyNotInVersion,
            });
        }
        if SecretGrantStorage::list(self).iter().any(|row| {
            row.data.identity == input.identity
                && row.data.target == input.target
                && row.state == SecretGrantState::Active
        }) {
            return Ok(GrantSecretOutcome::TargetTaken { error: TargetTaken });
        }
        let identity = &input.identity.0;
        let inside = lies_under(identity, &secret.data.scope_id.0 .0)
            && secret
                .data
                .path
                .as_ref()
                .is_none_or(|path| lies_under(identity, &path.0));
        if !inside {
            return Ok(GrantSecretOutcome::IdentityOutsideScope {
                error: IdentityOutsideScope,
            });
        }
        let grant_id = SecretGrantId(Uuid(mint()));
        SecretGrantStorage::put(
            self,
            SecretGrantSnapshot {
                state: SecretGrantState::Active,
                data: SecretGrantData {
                    grant_id: grant_id.clone(),
                    secret_id: input.secret_id.clone(),
                    key: input.key.clone(),
                    identity: input.identity.clone(),
                    mode: input.mode,
                    target: input.target,
                    pin: input.pin,
                    pinned_version_id: input.pinned_version_id,
                },
            },
        );
        Ok(GrantSecretOutcome::Granted {
            secret_granted: SecretGranted {
                grant_id,
                secret_id: input.secret_id,
                key: Some(input.key),
                identity: input.identity,
                mode: input.mode,
                pin: input.pin,
            },
        })
    }
}
