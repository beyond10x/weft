//! `weft.claims.DeclareClaim` (`ess/cloud/5-workloads/claims.yaml`, `story:slot-node-network`:
//! the egress destinations `<host>:<port>` of an applied architecture, class `egress`, held by
//! their part's component), in the selection precedence of its contract:
//!
//! 1. the input refusals: `not-callers-scope` (a caller acting in no scope counts as another
//!    scope's), `invalid-amount` (not above 0);
//! 2. the existence checks in declaration order: `unknown-class`, then for each unit the input
//!    names `volume-missing`, `filesystem-missing`, `bucket-missing`;
//! 3. the predicates in declaration order: `volume-foreign`, `filesystem-foreign`,
//!    `bucket-foreign` (a unit of another scope), `volume-unavailable`, `filesystem-unavailable`,
//!    `bucket-unavailable` (a `Deleted` unit), `class-retired`, `sharing-not-admitted` (a mode the
//!    class does not list);
//! 4. the external branches, none taken: `egress-denied` (no weft record holds a cluster's
//!    egress policy, and under isolation `None` nothing enforces egress: the claim is what a
//!    confined level enforces later), `domain-not-verified` (nothing proves domain control yet),
//!    `quota-exceeded` (usage against a quota is metering's, a higher layer);
//! 5. `declared` otherwise: a `Pending` claim bound to nothing, and `ClaimDeclared`.

use weft_types::behaviour::{
    BucketStorage, ClaimStorage, Context, FilesystemStorage, ResourceClassStorage, VolumeStorage,
};
use weft_types::claims::obligations::DeclareClaimBehavior;
use weft_types::claims::{
    ClaimData, ClaimDeclared, ClaimSnapshot, ClaimState, ClassRetired, DeclareClaim,
    DeclareClaimOutcome, InvalidAmount, NotFound, SharingNotAdmitted, UnitNotAvailable,
    UnitNotFound, UnknownClass,
};
use weft_types::inventory::ResourceClassState;
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::resources::{BucketState, FilesystemState, VolumeState};
use weft_types::shared::{ClaimId, ScopeId};

use crate::context::mint;
use crate::Ports;

/// What the input names of one unit kind: absent, missing, or its scope and whether it is
/// `Deleted`.
enum Unit {
    None,
    Missing,
    Found { scope_id: ScopeId, deleted: bool },
}

impl Unit {
    fn missing(&self) -> bool {
        matches!(self, Self::Missing)
    }

    fn foreign(&self, scope_id: &ScopeId) -> bool {
        matches!(self, Self::Found { scope_id: of, .. } if of != scope_id)
    }

    fn deleted(&self) -> bool {
        matches!(self, Self::Found { deleted: true, .. })
    }
}

impl DeclareClaimBehavior for Ports {
    fn declare_claim(
        &mut self,
        input: DeclareClaim,
    ) -> Result<DeclareClaimOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(DeclareClaimOutcome::NotCallersScope { error: NotFound });
        }
        if input.amount <= 0 {
            return Ok(DeclareClaimOutcome::InvalidAmount {
                error: InvalidAmount,
            });
        }
        let Some(class) = ResourceClassStorage::get(self, &input.class_name) else {
            return Ok(DeclareClaimOutcome::UnknownClass {
                error: UnknownClass,
            });
        };
        let volume = match &input.volume_id {
            None => Unit::None,
            Some(id) => VolumeStorage::get(self, id).map_or(Unit::Missing, |row| Unit::Found {
                scope_id: row.data.scope_id,
                deleted: row.state == VolumeState::Deleted,
            }),
        };
        let filesystem = match &input.filesystem_id {
            None => Unit::None,
            Some(id) => FilesystemStorage::get(self, id).map_or(Unit::Missing, |row| Unit::Found {
                scope_id: row.data.scope_id,
                deleted: row.state == FilesystemState::Deleted,
            }),
        };
        let bucket = match &input.bucket_id {
            None => Unit::None,
            Some(id) => BucketStorage::get(self, id).map_or(Unit::Missing, |row| Unit::Found {
                scope_id: row.data.scope_id,
                deleted: row.state == BucketState::Deleted,
            }),
        };
        let not_found = UnitNotFound;
        if volume.missing() {
            return Ok(DeclareClaimOutcome::VolumeMissing { error: not_found });
        }
        if filesystem.missing() {
            return Ok(DeclareClaimOutcome::FilesystemMissing { error: not_found });
        }
        if bucket.missing() {
            return Ok(DeclareClaimOutcome::BucketMissing { error: not_found });
        }
        if volume.foreign(&input.scope_id) {
            return Ok(DeclareClaimOutcome::VolumeForeign { error: not_found });
        }
        if filesystem.foreign(&input.scope_id) {
            return Ok(DeclareClaimOutcome::FilesystemForeign { error: not_found });
        }
        if bucket.foreign(&input.scope_id) {
            return Ok(DeclareClaimOutcome::BucketForeign { error: not_found });
        }
        let unavailable = UnitNotAvailable;
        if volume.deleted() {
            return Ok(DeclareClaimOutcome::VolumeUnavailable { error: unavailable });
        }
        if filesystem.deleted() {
            return Ok(DeclareClaimOutcome::FilesystemUnavailable { error: unavailable });
        }
        if bucket.deleted() {
            return Ok(DeclareClaimOutcome::BucketUnavailable { error: unavailable });
        }
        if class.state == ResourceClassState::Retired {
            return Ok(DeclareClaimOutcome::ClassRetired {
                error: ClassRetired,
            });
        }
        if !class.data.sharing.contains(&input.sharing) {
            return Ok(DeclareClaimOutcome::SharingNotAdmitted {
                error: SharingNotAdmitted,
            });
        }
        let claim_id = ClaimId(Uuid(mint()));
        ClaimStorage::put(
            self,
            ClaimSnapshot {
                state: ClaimState::Pending,
                data: ClaimData {
                    claim_id: claim_id.clone(),
                    scope_id: input.scope_id.clone(),
                    holder: input.holder.clone(),
                    class_name: input.class_name.clone(),
                    amount: input.amount,
                    sharing: input.sharing,
                    device_model: input.device_model,
                    volume_id: input.volume_id,
                    filesystem_id: input.filesystem_id,
                    bucket_id: input.bucket_id,
                    domain_name: input.domain_name,
                    egress_allow: input.egress_allow,
                    binding_id: None,
                },
            },
        );
        Ok(DeclareClaimOutcome::Declared {
            claim_declared: ClaimDeclared {
                claim_id,
                scope_id: input.scope_id,
                holder: input.holder,
                class_name: input.class_name,
                amount: input.amount,
                sharing: input.sharing,
            },
        })
    }
}
