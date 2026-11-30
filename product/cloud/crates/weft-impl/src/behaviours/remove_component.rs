//! `weft.architecture.RemoveComponent` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:formation-edit-commands`: the account console's formation page), in the selection
//! precedence of its contract:
//!
//! 1. the input refusal `not-callers-scope` (a caller acting in no scope counts as another
//!    scope's);
//! 2. the existence of the addressed row: `unknown-component` for a component no row carries,
//!    also when the formation is missing (cloudspec 6f71abf dropped the `no-such-component`
//!    beside it, which could never answer);
//! 3. the rows around it: `no-such-formation`, then the refusals in declaration order:
//!    `formation-of-other-scope`, `retired`, `foreign-component` (a component of another
//!    formation, read as a row set by its identity, so after a missing formation), `linked` and
//!    `linked-as-target` (a link names it as its caller or its target), `routed`, `mounted` (a
//!    config mount names it), `scaled` (a scale setting names it);
//! 4. `removed` otherwise: the component's row is deleted, and `ComponentRemoved`.
//!
//! `routed` reads the routes of the formation, and weft keeps none: `AddRoute` answers the
//! Unimplemented stub, and every command and view of `weft.architecture.Route` is an obligation, so
//! `build.rs` writes no storage port for it. With no route held the predicate is false. The story
//! that stores a route adds the check here (and in `remove_from_border.rs`); the test
//! `formation_edit::the_routed_refusals_wait_for_add_route` fails as soon as `AddRoute` answers.

use crate::behaviour::{
    ComponentStorage, ConfigMountStorage, Context, FormationStorage, ScaleSettingStorage,
};
use weft_types::architecture::obligations::RemoveComponentBehavior;
use weft_types::architecture::{
    ComponentInUse, ComponentRemoved, FormationState, FormationStateConflict, NoSuchComponent,
    NoSuchFormation, RemoveComponent, RemoveComponentOutcome,
};
use weft_types::obligation::UnmetObligation;

use crate::{links, Ports};

impl RemoveComponentBehavior for Ports {
    fn remove_component(
        &mut self,
        input: RemoveComponent,
    ) -> Result<RemoveComponentOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(RemoveComponentOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        let Some(component) = ComponentStorage::get(self, &input.component_id) else {
            return Ok(RemoveComponentOutcome::UnknownComponent {
                error: NoSuchComponent,
            });
        };
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(RemoveComponentOutcome::NoSuchFormation {
                error: NoSuchFormation,
            });
        };
        if formation.data.scope_id != input.scope_id {
            return Ok(RemoveComponentOutcome::FormationOfOtherScope {
                error: NoSuchFormation,
            });
        }
        if formation.state == FormationState::Retired {
            return Ok(RemoveComponentOutcome::Retired {
                error: FormationStateConflict,
            });
        }
        if component.data.formation_id != input.formation_id {
            return Ok(RemoveComponentOutcome::ForeignComponent {
                error: NoSuchComponent,
            });
        }
        let held = links::list(self);
        if held
            .iter()
            .any(|link| link.data.caller_component_id == input.component_id)
        {
            return Ok(RemoveComponentOutcome::Linked {
                error: ComponentInUse,
            });
        }
        if held
            .iter()
            .any(|link| link.data.target_component_id == input.component_id)
        {
            return Ok(RemoveComponentOutcome::LinkedAsTarget {
                error: ComponentInUse,
            });
        }
        if ConfigMountStorage::list(self)
            .iter()
            .any(|mount| mount.data.component_id == input.component_id)
        {
            return Ok(RemoveComponentOutcome::Mounted {
                error: ComponentInUse,
            });
        }
        if ScaleSettingStorage::list(self)
            .iter()
            .any(|setting| setting.data.component_id == input.component_id)
        {
            return Ok(RemoveComponentOutcome::Scaled {
                error: ComponentInUse,
            });
        }
        ComponentStorage::delete(self, &input.component_id);
        Ok(RemoveComponentOutcome::Removed {
            component_removed: ComponentRemoved {
                component_id: input.component_id,
                formation_id: input.formation_id,
            },
        })
    }
}
