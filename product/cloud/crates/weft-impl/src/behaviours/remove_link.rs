//! `weft.architecture.RemoveLink` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:formation-edit-commands`), in the selection precedence of its contract:
//!
//! 1. the input refusal `not-callers-scope` (a caller acting in no scope counts as another
//!    scope's);
//! 2. the existence checks in declaration order: `no-such-formation`, then `unknown-link` for a
//!    link [`crate::links`] does not keep (its `no-such-link` names the same case and is never
//!    reached);
//! 3. the predicates in declaration order: `formation-of-other-scope`, `retired`, `foreign-link`
//!    (a link of another formation);
//! 4. `removed` otherwise: the link is taken out of [`crate::links`], and `LinkRemoved`.

use crate::behaviour::{Context, FormationStorage};
use weft_types::architecture::obligations::RemoveLinkBehavior;
use weft_types::architecture::{
    FormationState, FormationStateConflict, LinkRemoved, NoSuchFormation, NoSuchLink, RemoveLink,
    RemoveLinkOutcome,
};
use weft_types::obligation::UnmetObligation;

use crate::{links, Ports};

impl RemoveLinkBehavior for Ports {
    fn remove_link(&mut self, input: RemoveLink) -> Result<RemoveLinkOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(RemoveLinkOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(RemoveLinkOutcome::NoSuchFormation {
                error: NoSuchFormation,
            });
        };
        let Some(link) = links::get(self, &input.link_id) else {
            return Ok(RemoveLinkOutcome::UnknownLink { error: NoSuchLink });
        };
        if formation.data.scope_id != input.scope_id {
            return Ok(RemoveLinkOutcome::FormationOfOtherScope {
                error: NoSuchFormation,
            });
        }
        if formation.state == FormationState::Retired {
            return Ok(RemoveLinkOutcome::Retired {
                error: FormationStateConflict,
            });
        }
        if link.data.formation_id != input.formation_id {
            return Ok(RemoveLinkOutcome::ForeignLink { error: NoSuchLink });
        }
        links::delete(self, &input.link_id);
        Ok(RemoveLinkOutcome::Removed {
            link_removed: LinkRemoved {
                link_id: input.link_id,
                formation_id: input.formation_id,
            },
        })
    }
}
