//! `weft.secrets.RegisterSecretBackend` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:ports-cloud-secret-store-local`), in declaration order: `vault-without-address`,
//! `store-with-address`, `name-taken`; `unreachable` decided by the port `secret-store`: a
//! `ClusterStore` is reachable when the control host set a store and its probe answers, an
//! `ExternalVault` never is (this build reaches no vault); `registered` otherwise.

use crate::behaviour::SecretBackendStorage;
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::secrets::obligations::RegisterSecretBackendBehavior;
use weft_types::secrets::{
    BackendAddressMismatch, BackendNameTaken, BackendUnavailable, RegisterSecretBackend,
    RegisterSecretBackendOutcome, SecretBackendData, SecretBackendKind, SecretBackendRegistered,
    SecretBackendSnapshot, SecretBackendState,
};
use weft_types::shared::SecretBackendId;

use crate::context::mint;
use crate::Ports;

impl RegisterSecretBackendBehavior for Ports {
    fn register_secret_backend(
        &mut self,
        input: RegisterSecretBackend,
    ) -> Result<RegisterSecretBackendOutcome, UnmetObligation> {
        let vault = input.kind == SecretBackendKind::ExternalVault;
        if vault && input.address.is_none() {
            return Ok(RegisterSecretBackendOutcome::VaultWithoutAddress {
                error: BackendAddressMismatch,
            });
        }
        if !vault && input.address.is_some() {
            return Ok(RegisterSecretBackendOutcome::StoreWithAddress {
                error: BackendAddressMismatch,
            });
        }
        if SecretBackendStorage::list(self)
            .iter()
            .any(|row| row.data.name == input.name)
        {
            return Ok(RegisterSecretBackendOutcome::NameTaken {
                error: BackendNameTaken,
            });
        }
        let reachable = !vault
            && self
                .secret_store()
                .is_some_and(|store| store.probe().is_ok());
        if !reachable {
            return Ok(RegisterSecretBackendOutcome::Unreachable {
                error: BackendUnavailable,
            });
        }
        let backend_id = SecretBackendId(Uuid(mint()));
        SecretBackendStorage::put(
            self,
            SecretBackendSnapshot {
                state: SecretBackendState::Active,
                data: SecretBackendData {
                    backend_id: backend_id.clone(),
                    name: input.name.clone(),
                    kind: input.kind,
                    address: input.address,
                },
            },
        );
        Ok(RegisterSecretBackendOutcome::Registered {
            secret_backend_registered: SecretBackendRegistered {
                backend_id,
                name: input.name,
                kind: input.kind,
            },
        })
    }
}
