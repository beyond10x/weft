//! `weft.scope.OpenScope` (`PLAN.md` § Obligations, `ess/cloud/3-scope/scope.yaml`), in
//! declaration order: `placement-form` (a placement that names more than one of a host, a pool
//! and pools, none of them, a lease with a host, or a lease of less than one hour), `name-taken` (an `Open` scope of
//! the name; a closed scope frees its name),
//! `platform-taken` (`platform` true while an `Open` scope is the platform's; a closed one leaves the
//! mark free; cloudspec 7cc0c24, story:platform-scope-marker), `opened` otherwise, with the
//! placement and the mark sent, answering the new scope's identity.
//!
//! The binding `account-opens-scope` invokes it for every `weft.accounts.AccountCreated`, the
//! scope named by the account's identity; `weft.accounts.RecordAccountScope` records the
//! identity answered here on the account.

use crate::behaviour::ScopeStorage;
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::scope::obligations::OpenScopeBehavior;
use weft_types::scope::{
    OpenScope, OpenScopeOutcome, OpenScopeResponse, Placement, PlacementForm, PlatformScopeTaken,
    ScopeData, ScopeNameTaken, ScopeOpened, ScopeSnapshot, ScopeState,
};
use weft_types::shared::ScopeId;

use crate::context::mint;
use crate::Ports;

impl OpenScopeBehavior for Ports {
    fn open_scope(&mut self, input: OpenScope) -> Result<OpenScopeOutcome, UnmetObligation> {
        if input.placement.as_ref().is_some_and(misformed) {
            return Ok(OpenScopeOutcome::PlacementForm {
                error: PlacementForm,
            });
        }
        if ScopeStorage::list(self)
            .iter()
            .any(|row| row.data.name == input.name && row.state == ScopeState::Open)
        {
            return Ok(OpenScopeOutcome::NameTaken {
                error: ScopeNameTaken,
            });
        }
        if input.platform
            && ScopeStorage::list(self)
                .iter()
                .any(|row| row.data.platform == Some(true) && row.state == ScopeState::Open)
        {
            return Ok(OpenScopeOutcome::PlatformTaken {
                error: PlatformScopeTaken,
            });
        }
        let scope_id = ScopeId(Uuid(mint()));
        ScopeStorage::put(
            self,
            ScopeSnapshot {
                state: ScopeState::Open,
                data: ScopeData {
                    scope_id: scope_id.clone(),
                    name: input.name.clone(),
                    placement: input.placement,
                    platform: Some(input.platform),
                    tolerations: input.tolerations,
                },
            },
        );
        Ok(OpenScopeOutcome::Opened {
            response: OpenScopeResponse {
                scope_id: scope_id.clone(),
            },
            scope_opened: ScopeOpened {
                scope_id,
                name: input.name,
            },
        })
    }
}

/// The predicate of `placement-form`: more than one of a host, a pool and pools (cloudspec
/// 00cddb2, `story:scope-node-pools`), none of them, a host with a lease, or a lease of less than
/// one hour.
fn misformed(placement: &Placement) -> bool {
    let (host, pool, pools) = (
        placement.host.is_some(),
        placement.pool.is_some(),
        placement.pools.is_some(),
    );
    [host, pool, pools]
        .into_iter()
        .filter(|named| *named)
        .count()
        != 1
        || (host && placement.lease.is_some())
        || placement
            .lease
            .as_ref()
            .is_some_and(|lease| lease.max_hours < 1)
}
