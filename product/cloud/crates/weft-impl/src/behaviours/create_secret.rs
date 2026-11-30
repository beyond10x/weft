//! `weft.secrets.CreateSecret` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:ports-cloud-secret-store-local`), in declaration order: the four scope/path guards
//! (`platform-scope-with-path`: a `Platform` secret has no path, cloudspec 7cc0c24),
//! `name-not-admitted` (1 to 63 characters, no `-` at either end; the alphabet is the type's),
//! `not-callers-scope`, `no-such-backend`, `no-such-scope`, `not-platform-scope` (a `Platform` secret
//! only in the scope marked as the platform's, `story:platform-secret`), `backend-retired`, `name-taken` (an
//! `Active` secret of the scope, scope kind and name, with the same path for a formation or
//! environment scope); `path-outside-scope` decided here from the composition's rows: a path is
//! `<scope_id>/<formation_id>` for `Formation` and `<scope_id>/<formation_id>/<environment_id>`
//! for `Environment` (the segments `weft_bin`'s apply writes into a workload identity), the
//! formation the scope's and the environment the formation's; `created` otherwise.

use crate::behaviour::{
    EnvironmentStorage, FormationStorage, ScopeStorage, SecretBackendStorage, SecretStorage,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::secrets::obligations::CreateSecretBehavior;
use weft_types::secrets::{
    BackendRetired, CreateSecret, CreateSecretOutcome, NoSuchBackend, NotPlatformScope,
    ScopeMismatch, ScopeNotFound, SecretBackendState, SecretCreated, SecretData,
    SecretNameNotAdmitted, SecretNameTaken, SecretScope, SecretSnapshot, SecretState,
};
use weft_types::shared::{EnvironmentId, FormationId, SecretId};

use crate::behaviour::Context;
use crate::context::mint;
use crate::Ports;

impl CreateSecretBehavior for Ports {
    fn create_secret(
        &mut self,
        input: CreateSecret,
    ) -> Result<CreateSecretOutcome, UnmetObligation> {
        match (input.scope, input.path.is_some()) {
            (SecretScope::Scope, true) => {
                return Ok(CreateSecretOutcome::ScopeScopeWithPath {
                    error: ScopeMismatch,
                })
            }
            (SecretScope::Formation, false) => {
                return Ok(CreateSecretOutcome::FormationScopeWithoutPath {
                    error: ScopeMismatch,
                })
            }
            (SecretScope::Environment, false) => {
                return Ok(CreateSecretOutcome::EnvironmentScopeWithoutPath {
                    error: ScopeMismatch,
                })
            }
            (SecretScope::Platform, true) => {
                return Ok(CreateSecretOutcome::PlatformScopeWithPath {
                    error: ScopeMismatch,
                })
            }
            _ => {}
        }
        let name = &input.name.0;
        let count = name.chars().count();
        if !(1..=63).contains(&count) || name.starts_with('-') || name.ends_with('-') {
            return Ok(CreateSecretOutcome::NameNotAdmitted {
                error: SecretNameNotAdmitted,
            });
        }
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(CreateSecretOutcome::NotCallersScope {
                error: ScopeNotFound,
            });
        }
        let Some(backend) = SecretBackendStorage::get(self, &input.backend_id) else {
            return Ok(CreateSecretOutcome::NoSuchBackend {
                error: NoSuchBackend,
            });
        };
        let Some(scope) = ScopeStorage::get(self, &input.scope_id) else {
            return Ok(CreateSecretOutcome::NoSuchScope {
                error: ScopeNotFound,
            });
        };
        if input.scope == SecretScope::Platform && scope.data.platform != Some(true) {
            return Ok(CreateSecretOutcome::NotPlatformScope {
                error: NotPlatformScope,
            });
        }
        if backend.state == SecretBackendState::Retired {
            return Ok(CreateSecretOutcome::BackendRetired {
                error: BackendRetired,
            });
        }
        if SecretStorage::list(self).iter().any(|row| {
            row.data.scope_id == input.scope_id
                && row.data.scope == input.scope
                && row.data.name == input.name
                && row.state == SecretState::Active
                && (row.data.scope == SecretScope::Scope
                    || row.data.scope == SecretScope::Platform
                    || (row.data.path.is_some() && row.data.path == input.path))
        }) {
            return Ok(CreateSecretOutcome::NameTaken {
                error: SecretNameTaken,
            });
        }
        if let Some(path) = &input.path {
            if !path_in_scope(self, &input.scope_id.0 .0, input.scope, &path.0) {
                return Ok(CreateSecretOutcome::PathOutsideScope {
                    error: ScopeNotFound,
                });
            }
        }
        let secret_id = SecretId(Uuid(mint()));
        SecretStorage::put(
            self,
            SecretSnapshot {
                state: SecretState::Active,
                data: SecretData {
                    secret_id: secret_id.clone(),
                    scope_id: input.scope_id.clone(),
                    scope: input.scope,
                    path: input.path,
                    name: input.name.clone(),
                    backend_id: input.backend_id,
                    managed_by: input.managed_by,
                },
            },
        );
        Ok(CreateSecretOutcome::Created {
            secret_created: SecretCreated {
                secret_id,
                scope_id: input.scope_id,
                scope: input.scope,
                name: input.name,
            },
        })
    }
}

/// Whether `path` names a formation of `scope_id` (`Formation`) or an environment of such a
/// formation (`Environment`).
fn path_in_scope(ports: &Ports, scope_id: &str, scope: SecretScope, path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    let formation = |id: &str| {
        FormationStorage::get(ports, &FormationId(Uuid(id.to_owned())))
            .is_some_and(|row| row.data.scope_id.0 .0 == scope_id)
    };
    match (scope, segments.as_slice()) {
        (SecretScope::Formation, [scope, formation_id]) => {
            *scope == scope_id && formation(formation_id)
        }
        (SecretScope::Environment, [scope, formation_id, environment_id]) => {
            *scope == scope_id
                && formation(formation_id)
                && EnvironmentStorage::get(
                    ports,
                    &EnvironmentId(Uuid((*environment_id).to_owned())),
                )
                .is_some_and(|row| row.data.formation_id.0 .0 == *formation_id)
        }
        _ => false,
    }
}
