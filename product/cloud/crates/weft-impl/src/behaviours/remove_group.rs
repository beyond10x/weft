//! `weft.architecture.RemoveGroup` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:architecture-groups`, cloudspec 3f39b49 `story:groups-and-storage-gaps`), in the
//! selection precedence of its contract:
//!
//! 1. the input refusal `not-callers-scope` (a caller acting in no scope counts as another
//!    scope's);
//! 2. the existence checks in declaration order: `unknown-group` for a group no row carries, then
//!    `no-such-formation`;
//! 3. the predicates in declaration order: `formation-of-other-scope`, `retired`, `foreign-group`
//!    (a group of another formation), `holds-groups` (a group of the formation names this one as
//!    its parent: a refusal, not a cascade);
//! 4. `removed` otherwise: the group's row is deleted, and `GroupRemoved`. Removing a group
//!    changes nothing that runs; the parts that sat in it are the document's to move.

use crate::behaviour::{Context, FormationStorage, GroupStorage};
use weft_types::architecture::obligations::RemoveGroupBehavior;
use weft_types::architecture::{
    FormationState, FormationStateConflict, GroupHoldsGroups, GroupRemoved, NoSuchFormation,
    NoSuchGroup, RemoveGroup, RemoveGroupOutcome,
};
use weft_types::obligation::UnmetObligation;

use crate::Ports;

impl RemoveGroupBehavior for Ports {
    fn remove_group(&mut self, input: RemoveGroup) -> Result<RemoveGroupOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(RemoveGroupOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        let Some(group) = GroupStorage::get(self, &input.group_id) else {
            return Ok(RemoveGroupOutcome::UnknownGroup { error: NoSuchGroup });
        };
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(RemoveGroupOutcome::NoSuchFormation {
                error: NoSuchFormation,
            });
        };
        if formation.data.scope_id != input.scope_id {
            return Ok(RemoveGroupOutcome::FormationOfOtherScope {
                error: NoSuchFormation,
            });
        }
        if formation.state == FormationState::Retired {
            return Ok(RemoveGroupOutcome::Retired {
                error: FormationStateConflict,
            });
        }
        if group.data.formation_id != input.formation_id {
            return Ok(RemoveGroupOutcome::ForeignGroup { error: NoSuchGroup });
        }
        if GroupStorage::list(self).iter().any(|row| {
            row.data.formation_id == input.formation_id
                && row.data.parent.as_deref() == Some(group.data.name.0.as_str())
        }) {
            return Ok(RemoveGroupOutcome::HoldsGroups {
                error: GroupHoldsGroups,
            });
        }
        GroupStorage::delete(self, &input.group_id);
        Ok(RemoveGroupOutcome::Removed {
            group_removed: GroupRemoved {
                group_id: input.group_id,
                formation_id: input.formation_id,
            },
        })
    }
}
