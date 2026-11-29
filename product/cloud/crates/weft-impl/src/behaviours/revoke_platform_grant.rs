//! `weft.secrets.RevokePlatformGrant` (`ess/cloud/6-platform/secrets.yaml`,
//! `story:member-secret-grants`; run by the control host, `story:claude-member-secrets`), in
//! declaration order: `no-such-grant` (no grant of that identity), `not-platform-grant` (the
//! grant's secret is not a `Platform` secret: it answers like a missing grant), `revoked` (an
//! `Active` grant moves to `Revoked`), `wrong-state` (a grant revoked already).

use crate::behaviour::{SecretGrantStorage, SecretStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::secrets::obligations::RevokePlatformGrantBehavior;
use weft_types::secrets::{
    NoSuchGrant, RevokePlatformGrant, RevokePlatformGrantOutcome, SecretGrantRevoked,
    SecretGrantState, SecretScope, StateConflict,
};

use crate::Ports;

impl RevokePlatformGrantBehavior for Ports {
    fn revoke_platform_grant(
        &mut self,
        input: RevokePlatformGrant,
    ) -> Result<RevokePlatformGrantOutcome, UnmetObligation> {
        let Some(mut grant) = SecretGrantStorage::get(self, &input.grant_id) else {
            return Ok(RevokePlatformGrantOutcome::NoSuchGrant { error: NoSuchGrant });
        };
        if SecretStorage::get(self, &grant.data.secret_id)
            .is_some_and(|secret| secret.data.scope != SecretScope::Platform)
        {
            return Ok(RevokePlatformGrantOutcome::NotPlatformGrant { error: NoSuchGrant });
        }
        if grant.state != SecretGrantState::Active {
            return Ok(RevokePlatformGrantOutcome::WrongState {
                error: StateConflict,
            });
        }
        grant.state = SecretGrantState::Revoked;
        SecretGrantStorage::put(self, grant);
        Ok(RevokePlatformGrantOutcome::Revoked {
            secret_grant_revoked: SecretGrantRevoked {
                grant_id: input.grant_id,
            },
        })
    }
}
