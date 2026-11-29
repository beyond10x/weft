//! `weft.secrets.GrantSecret` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:ports-cloud-secret-store-local`), in declaration order: the two pin guards, the target
//! rules of a file and of a variable, `not-callers-scope`, `no-such-secret`, `no-such-version`,
//! `secret-of-other-scope`, `secret-deleted`, `version-of-other-secret`, `version-disabled`,
//! `target-taken`; `identity-outside-scope` decided here: the identity's first segment is the
//! secret's scope, and a formation or environment secret's path is a whole-segment prefix of the
//! identity; `granted` otherwise.

use crate::behaviour::{Context, SecretGrantStorage, SecretStorage, SecretVersionStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::secrets::obligations::GrantSecretBehavior;
use weft_types::secrets::{
    DeliveryMode, GrantSecret, GrantSecretOutcome, IdentityOutsideScope, NoSuchSecret,
    NoSuchVersion, PinMismatch, SecretGrantData, SecretGrantSnapshot, SecretGrantState,
    SecretGranted, SecretState, SecretVersionState, TargetNotAdmitted, TargetTaken,
    VersionDisabled, VersionPin,
};
use weft_types::shared::SecretGrantId;

use crate::context::mint;
use crate::Ports;

/// Whether `target` breaks the rule of a file target.
fn file_not_admitted(target: &str) -> bool {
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
fn variable_not_admitted(target: &str) -> bool {
    target.is_empty()
        || target.contains(['/', '.', '-'])
        || target.starts_with(|first: char| first.is_ascii_digit())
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
                return Ok(GrantSecretOutcome::PinnedWithoutVersion { error: PinMismatch })
            }
            (VersionPin::Latest, true) => {
                return Ok(GrantSecretOutcome::LatestWithVersion { error: PinMismatch })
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
                    })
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
                identity: input.identity,
                mode: input.mode,
                pin: input.pin,
            },
        })
    }
}
