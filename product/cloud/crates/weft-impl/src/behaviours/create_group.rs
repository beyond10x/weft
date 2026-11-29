//! `weft.architecture.CreateGroup` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:architecture-groups`, cloudspec 3f39b49 `story:groups-and-storage-gaps`), in the
//! selection precedence of its contract:
//!
//! 1. the input refusals in declaration order: `not-callers-scope` (a caller acting in no scope
//!    counts as another scope's), `parent-itself` (the parent names the group itself);
//! 2. the related rows' existence in declaration order: `no-such-formation`, `no-such-scope` (the
//!    scope the request acts in, read for its name, answered like a missing formation);
//! 3. the predicates in declaration order: `formation-of-other-scope`, `retired`, `name-taken` (a
//!    group of the formation with the name);
//! 4. the accepting branches in declaration order, each the group in `Declared` and
//!    `GroupCreated`: `created` (no parent: the group sits at the top), `created-in-group` (the
//!    parent names a group of the formation), `created-in-scope` (the parent names the scope);
//! 5. `unknown-parent` otherwise.

use crate::behaviour::{Context, FormationStorage, GroupStorage, ScopeStorage};
use weft_types::architecture::obligations::CreateGroupBehavior;
use weft_types::architecture::{
    CreateGroup, CreateGroupOutcome, FormationState, FormationStateConflict, GroupCreated,
    GroupData, GroupNameTaken, GroupParentNotAdmitted, GroupSnapshot, GroupState, NoSuchFormation,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::GroupId;

use crate::context::mint;
use crate::Ports;

/// The accepting branch the parent selects.
enum Placed {
    Top,
    InGroup,
    InScope,
}

impl CreateGroupBehavior for Ports {
    fn create_group(&mut self, input: CreateGroup) -> Result<CreateGroupOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(CreateGroupOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        if input.parent.as_deref() == Some(input.name.0.as_str()) {
            return Ok(CreateGroupOutcome::ParentItself {
                error: GroupParentNotAdmitted,
            });
        }
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(CreateGroupOutcome::NoSuchFormation {
                error: NoSuchFormation,
            });
        };
        let Some(scope) = ScopeStorage::get(self, &input.scope_id) else {
            return Ok(CreateGroupOutcome::NoSuchScope {
                error: NoSuchFormation,
            });
        };
        if formation.data.scope_id != input.scope_id {
            return Ok(CreateGroupOutcome::FormationOfOtherScope {
                error: NoSuchFormation,
            });
        }
        if formation.state == FormationState::Retired {
            return Ok(CreateGroupOutcome::Retired {
                error: FormationStateConflict,
            });
        }
        let groups = GroupStorage::list(self);
        let of_formation = || {
            groups
                .iter()
                .filter(|row| row.data.formation_id == input.formation_id)
        };
        if of_formation().any(|row| row.data.name == input.name) {
            return Ok(CreateGroupOutcome::NameTaken {
                error: GroupNameTaken,
            });
        }
        let placed = match input.parent.as_deref() {
            None => Placed::Top,
            Some(parent) if of_formation().any(|row| row.data.name.0 == parent) => Placed::InGroup,
            Some(parent) if scope.data.name == parent => Placed::InScope,
            Some(_) => {
                return Ok(CreateGroupOutcome::UnknownParent {
                    error: GroupParentNotAdmitted,
                })
            }
        };
        let group_id = GroupId(Uuid(mint()));
        GroupStorage::put(
            self,
            GroupSnapshot {
                state: GroupState::Declared,
                data: GroupData {
                    group_id: group_id.clone(),
                    formation_id: input.formation_id.clone(),
                    name: input.name.clone(),
                    summary: input.summary,
                    parent: input.parent,
                    tier: input.tier,
                },
            },
        );
        let group_created = GroupCreated {
            group_id,
            formation_id: input.formation_id,
            name: input.name,
        };
        Ok(match placed {
            Placed::Top => CreateGroupOutcome::Created { group_created },
            Placed::InGroup => CreateGroupOutcome::CreatedInGroup { group_created },
            Placed::InScope => CreateGroupOutcome::CreatedInScope { group_created },
        })
    }
}
