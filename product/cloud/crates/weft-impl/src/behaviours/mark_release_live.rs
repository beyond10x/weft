//! `weft.deployments.MarkReleaseLive` (`ess/6-delivery/deployments.yaml`), in declaration order.
//! The command has no synthesized scenario past `wrong-state` (its comment there), so this follows
//! the contract text:
//!
//! - `no-such-release`;
//! - `is-a-rollback`: the release names a `rollback_of` (`MarkRollbackLive` takes it live);
//! - `steps-incomplete`: a step of the release is in any state but `Succeeded`;
//! - `live` (`Applying` to `Live`, `live_at` now), and every other `Live` release of the
//!   release's environment moves to `Superseded`; else `wrong-state`.
//!
//! `story:slot-node-single-rules` needs it: a second release of an environment starts only once
//! the first left `Applying` (`StartRelease`'s `release-in-progress`).

use weft_types::behaviour::{Context, ReleaseStepStorage, ReleaseStorage};
use weft_types::deployments::obligations::MarkReleaseLiveBehavior;
use weft_types::deployments::{
    IsARollback, MarkReleaseLive, MarkReleaseLiveOutcome, NotFound, ReleaseLive, ReleaseState,
    ReleaseStepState, StateConflict, StepsIncomplete,
};
use weft_types::obligation::UnmetObligation;

use crate::Ports;

impl MarkReleaseLiveBehavior for Ports {
    fn mark_release_live(
        &mut self,
        input: MarkReleaseLive,
    ) -> Result<MarkReleaseLiveOutcome, UnmetObligation> {
        use MarkReleaseLiveOutcome as Outcome;
        let Some(mut release) = ReleaseStorage::get(self, &input.release_id) else {
            return Ok(Outcome::NoSuchRelease { error: NotFound });
        };
        if release.data.rollback_of.is_some() {
            return Ok(Outcome::IsARollback { error: IsARollback });
        }
        if ReleaseStepStorage::list(self).iter().any(|step| {
            step.data.release_id == input.release_id && step.state != ReleaseStepState::Succeeded
        }) {
            return Ok(Outcome::StepsIncomplete {
                error: StepsIncomplete,
            });
        }
        if release.state != ReleaseState::Applying {
            return Ok(Outcome::WrongState {
                error: StateConflict,
            });
        }
        let environment_id = release.data.environment_id.clone();
        for mut earlier in ReleaseStorage::list(self) {
            if earlier.data.environment_id == environment_id
                && earlier.state == ReleaseState::Live
                && earlier.data.release_id != input.release_id
            {
                earlier.state = ReleaseState::Superseded;
                ReleaseStorage::put(self, earlier);
            }
        }
        release.state = ReleaseState::Live;
        release.data.live_at = Some(Context::generate_timestamp(self));
        ReleaseStorage::put(self, release);
        Ok(Outcome::Live {
            release_live: ReleaseLive {
                release_id: input.release_id,
                environment_id,
            },
        })
    }
}
