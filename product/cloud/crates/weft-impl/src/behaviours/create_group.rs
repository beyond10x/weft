//! `weft.architecture.CreateGroup` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:architecture-groups`), in declaration order, the guard order of `AddComponent`:
//! `not-callers-scope` (a caller acting in no scope counts as another scope's),
//! `no-such-formation`, `formation-of-other-scope`, `retired`, `name-taken` (a group of the
//! formation with the name), `created` otherwise: the group in `Declared`, and `GroupCreated`.

use crate::behaviour::{Context, FormationStorage, GroupStorage};
use weft_types::architecture::obligations::CreateGroupBehavior;
use weft_types::architecture::{
    CreateGroup, CreateGroupOutcome, FormationState, FormationStateConflict, GroupCreated,
    GroupData, GroupNameTaken, GroupSnapshot, GroupState, NoSuchFormation,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::GroupId;

use crate::context::mint;
use crate::Ports;

impl CreateGroupBehavior for Ports {
    fn create_group(&mut self, input: CreateGroup) -> Result<CreateGroupOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(CreateGroupOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(CreateGroupOutcome::NoSuchFormation {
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
        if GroupStorage::list(self)
            .iter()
            .any(|row| row.data.formation_id == input.formation_id && row.data.name == input.name)
        {
            return Ok(CreateGroupOutcome::NameTaken {
                error: GroupNameTaken,
            });
        }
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
        Ok(CreateGroupOutcome::Created {
            group_created: GroupCreated {
                group_id,
                formation_id: input.formation_id,
                name: input.name,
            },
        })
    }
}
