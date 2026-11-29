//! `weft.identity.CreateTrustDomain` (`ess/cloud/6-platform/identity.yaml`,
//! `story:ports-cloud-secret-store-local`: the trust domain the identity documents of a secret
//! delivery are issued under), in declaration order: `ttl-out-of-bounds` (60 to 3600 seconds),
//! `cluster-has-trust-domain` (one not `Retired` for the cloud), `created` otherwise. The signing
//! key is the reference as sent; this build signs nothing with it (signing keys are a later
//! story of the port `secret-store`).

use crate::behaviour::TrustDomainStorage;
use weft_types::identity::obligations::CreateTrustDomainBehavior;
use weft_types::identity::{
    CreateTrustDomain, CreateTrustDomainOutcome, TrustDomainCreated, TrustDomainData,
    TrustDomainExists, TrustDomainSnapshot, TrustDomainState, TtlOutOfBounds,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::TrustDomainId;

use crate::context::mint;
use crate::Ports;

impl CreateTrustDomainBehavior for Ports {
    fn create_trust_domain(
        &mut self,
        input: CreateTrustDomain,
    ) -> Result<CreateTrustDomainOutcome, UnmetObligation> {
        if !(60..=3600).contains(&input.document_ttl_seconds) {
            return Ok(CreateTrustDomainOutcome::TtlOutOfBounds {
                error: TtlOutOfBounds,
            });
        }
        if TrustDomainStorage::list(self).iter().any(|row| {
            row.data.cloud_id == input.cloud_id && row.state != TrustDomainState::Retired
        }) {
            return Ok(CreateTrustDomainOutcome::ClusterHasTrustDomain {
                error: TrustDomainExists,
            });
        }
        let trust_domain_id = TrustDomainId(Uuid(mint()));
        TrustDomainStorage::put(
            self,
            TrustDomainSnapshot {
                state: TrustDomainState::Active,
                data: TrustDomainData {
                    trust_domain_id: trust_domain_id.clone(),
                    cloud_id: input.cloud_id.clone(),
                    name: input.name.clone(),
                    signing_key_ref: input.signing_key_ref.clone(),
                    previous_signing_key_ref: None,
                    rotation_ends_at: None,
                    requested_signing_key_ref: None,
                    document_ttl_seconds: input.document_ttl_seconds,
                },
            },
        );
        Ok(CreateTrustDomainOutcome::Created {
            trust_domain_created: TrustDomainCreated {
                trust_domain_id,
                cloud_id: input.cloud_id,
                name: input.name,
                signing_key_ref: input.signing_key_ref,
            },
        })
    }
}
