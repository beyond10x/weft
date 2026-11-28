//! `weft.architecture.AddLink` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:slot-node-host-paths`: the data links of an applied architecture), in the selection
//! precedence of its contract:
//!
//! 1. the input refusal `not-callers-scope` (a caller acting in no scope counts as another
//!    scope's);
//! 2. the existence checks in declaration order: `no-such-formation`, `no-such-caller`,
//!    `no-such-target`;
//! 3. the predicates in declaration order: `formation-of-other-scope`, `retired`,
//!    `foreign-caller` and `foreign-target` (a component of another formation), `exists` (a link
//!    with the same caller, target, protocol, port and direction, an absent direction equal only
//!    to an absent one);
//! 4. `added` otherwise: a `Declared` link kept in [`crate::links`], and `LinkAdded`.

use weft_types::architecture::obligations::AddLinkBehavior;
use weft_types::architecture::{
    AddLink, AddLinkOutcome, FormationState, FormationStateConflict, LinkAdded, LinkData,
    LinkExists, LinkSnapshot, LinkState, NoSuchComponent, NoSuchFormation,
};
use weft_types::behaviour::{ComponentStorage, Context, FormationStorage};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::LinkId;

use crate::context::mint;
use crate::{links, Ports};

impl AddLinkBehavior for Ports {
    fn add_link(&mut self, input: AddLink) -> Result<AddLinkOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(AddLinkOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(AddLinkOutcome::NoSuchFormation {
                error: NoSuchFormation,
            });
        };
        let Some(caller) = ComponentStorage::get(self, &input.caller_component_id) else {
            return Ok(AddLinkOutcome::NoSuchCaller {
                error: NoSuchComponent,
            });
        };
        let Some(target) = ComponentStorage::get(self, &input.target_component_id) else {
            return Ok(AddLinkOutcome::NoSuchTarget {
                error: NoSuchComponent,
            });
        };
        if formation.data.scope_id != input.scope_id {
            return Ok(AddLinkOutcome::FormationOfOtherScope {
                error: NoSuchFormation,
            });
        }
        if formation.state == FormationState::Retired {
            return Ok(AddLinkOutcome::Retired {
                error: FormationStateConflict,
            });
        }
        if caller.data.formation_id != input.formation_id {
            return Ok(AddLinkOutcome::ForeignCaller {
                error: NoSuchComponent,
            });
        }
        if target.data.formation_id != input.formation_id {
            return Ok(AddLinkOutcome::ForeignTarget {
                error: NoSuchComponent,
            });
        }
        if links::list(self).iter().any(|row| {
            row.data.caller_component_id == input.caller_component_id
                && row.data.target_component_id == input.target_component_id
                && row.data.protocol == input.protocol
                && row.data.port == input.port
                && row.data.data == input.data
        }) {
            return Ok(AddLinkOutcome::Exists { error: LinkExists });
        }
        let link_id = LinkId(Uuid(mint()));
        links::put(
            self,
            LinkSnapshot {
                state: LinkState::Declared,
                data: LinkData {
                    link_id: link_id.clone(),
                    formation_id: input.formation_id.clone(),
                    caller_component_id: input.caller_component_id.clone(),
                    target_component_id: input.target_component_id.clone(),
                    protocol: input.protocol,
                    port: input.port.clone(),
                    data: input.data,
                },
            },
        );
        Ok(AddLinkOutcome::Added {
            link_added: LinkAdded {
                link_id,
                formation_id: input.formation_id,
                caller_component_id: input.caller_component_id,
                target_component_id: input.target_component_id,
                protocol: input.protocol,
                port: input.port,
            },
        })
    }
}
