//! `weft.identity.IssueIdentityDocument` (`ess/cloud/6-platform/identity.yaml`,
//! `story:ports-cloud-secret-store-local`: the document a starting instance shows for a secret
//! delivery), in declaration order: `unknown-trust-domain`, `no-such-workload`, `no-such-scope`,
//! `path-mismatch` (the workload of another scope), `trust-domain-retired`, `already-live` (a
//! document of the instance and format `Issued` or `Renewed`); `issued` otherwise.
//!
//! What the issuer generates: the identity, the workload's identity joined with the instance id
//! by `/` (sketch line 391); a serial (a new UUID); the trust domain's current signing key
//! reference; `issued_at` now and `expires_at` now plus the trust domain's
//! `document_ttl_seconds`. The record is what the issuer decided; this build signs no bytes.

use crate::behaviour::{
    IdentityDocumentStorage, ScopeStorage, TrustDomainStorage, WorkloadStorage,
};
use weft_types::identity::obligations::IssueIdentityDocumentBehavior;
use weft_types::identity::{
    DocumentAlreadyLive, IdentityDocumentData, IdentityDocumentIssued, IdentityDocumentSnapshot,
    IdentityDocumentState, IdentityPathMismatch, IssueIdentityDocument,
    IssueIdentityDocumentOutcome, TrustDomainNotActive, TrustDomainState, UnknownTrustDomain,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::{IdentityDocumentId, WorkloadIdentity};

use crate::context::{mint, timestamp};
use crate::Ports;

impl IssueIdentityDocumentBehavior for Ports {
    fn issue_identity_document(
        &mut self,
        input: IssueIdentityDocument,
    ) -> Result<IssueIdentityDocumentOutcome, UnmetObligation> {
        let Some(trust_domain) = TrustDomainStorage::get(self, &input.trust_domain_id) else {
            return Ok(IssueIdentityDocumentOutcome::UnknownTrustDomain {
                error: UnknownTrustDomain,
            });
        };
        let Some(workload) = WorkloadStorage::get(self, &input.workload_id) else {
            return Ok(IssueIdentityDocumentOutcome::NoSuchWorkload {
                error: IdentityPathMismatch,
            });
        };
        if ScopeStorage::get(self, &input.scope_id).is_none() {
            return Ok(IssueIdentityDocumentOutcome::NoSuchScope {
                error: IdentityPathMismatch,
            });
        }
        if workload.data.scope_id != input.scope_id {
            return Ok(IssueIdentityDocumentOutcome::PathMismatch {
                error: IdentityPathMismatch,
            });
        }
        if trust_domain.state == TrustDomainState::Retired {
            return Ok(IssueIdentityDocumentOutcome::TrustDomainRetired {
                error: TrustDomainNotActive,
            });
        }
        if IdentityDocumentStorage::list(self).iter().any(|row| {
            row.data.instance_id == input.instance_id
                && row.data.format == input.format
                && matches!(
                    row.state,
                    IdentityDocumentState::Issued | IdentityDocumentState::Renewed
                )
        }) {
            return Ok(IssueIdentityDocumentOutcome::AlreadyLive {
                error: DocumentAlreadyLive,
            });
        }
        let now = self.now();
        let expires = now + time::Duration::seconds(trust_domain.data.document_ttl_seconds);
        let identity_document_id = IdentityDocumentId(Uuid(mint()));
        let identity = WorkloadIdentity(format!(
            "{}/{}",
            workload.data.identity.0, input.instance_id.0 .0
        ));
        IdentityDocumentStorage::put(
            self,
            IdentityDocumentSnapshot {
                state: IdentityDocumentState::Issued,
                data: IdentityDocumentData {
                    identity_document_id: identity_document_id.clone(),
                    trust_domain_id: input.trust_domain_id,
                    identity: identity.clone(),
                    scope_id: input.scope_id,
                    workload_identity: workload.data.identity,
                    instance_id: input.instance_id.clone(),
                    workload_id: input.workload_id,
                    node_id: input.node_id.clone(),
                    format: input.format,
                    serial: mint(),
                    signed_with: trust_domain.data.signing_key_ref,
                    issued_at: timestamp(now),
                    renewed_at: None,
                    expires_at: timestamp(expires),
                    revocation_reason: None,
                    revoked_at: None,
                },
            },
        );
        Ok(IssueIdentityDocumentOutcome::Issued {
            identity_document_issued: IdentityDocumentIssued {
                identity_document_id,
                identity,
                instance_id: input.instance_id,
                node_id: input.node_id,
                format: input.format,
            },
        })
    }
}
