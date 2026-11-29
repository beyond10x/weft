//! `weft.architecture.RemoveFromBorder` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:formation-edit-commands`), in the selection precedence of its contract:
//!
//! 1. the input refusal `not-callers-scope` (a caller acting in no scope counts as another
//!    scope's);
//! 2. the existence of the addressed row: `unknown-component` for a component no row carries,
//!    also when the formation is missing (cloudspec 6f71abf dropped the `no-such-component`
//!    beside it, which could never answer);
//! 3. the rows around it: `no-such-formation`, then the refusals in declaration order:
//!    `formation-of-other-scope`, `retired`, `foreign-component` (a component of another
//!    formation, read as a row set by its identity, so after a missing formation), `routed`;
//! 4. `unbordered` otherwise: the component reads `on_border` false, and `ComponentUnbordered`. A
//!    component off the border is unbordered again, unchanged.
//!
//! `routed` is false while weft keeps no route (`remove_component.rs` says why).

use crate::behaviour::{ComponentStorage, Context, FormationStorage};
use weft_types::architecture::obligations::RemoveFromBorderBehavior;
use weft_types::architecture::{
    ComponentUnbordered, FormationState, FormationStateConflict, NoSuchComponent, NoSuchFormation,
    RemoveFromBorder, RemoveFromBorderOutcome,
};
use weft_types::obligation::UnmetObligation;

use crate::Ports;

impl RemoveFromBorderBehavior for Ports {
    fn remove_from_border(
        &mut self,
        input: RemoveFromBorder,
    ) -> Result<RemoveFromBorderOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(RemoveFromBorderOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        let Some(mut component) = ComponentStorage::get(self, &input.component_id) else {
            return Ok(RemoveFromBorderOutcome::UnknownComponent {
                error: NoSuchComponent,
            });
        };
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(RemoveFromBorderOutcome::NoSuchFormation {
                error: NoSuchFormation,
            });
        };
        if formation.data.scope_id != input.scope_id {
            return Ok(RemoveFromBorderOutcome::FormationOfOtherScope {
                error: NoSuchFormation,
            });
        }
        if formation.state == FormationState::Retired {
            return Ok(RemoveFromBorderOutcome::Retired {
                error: FormationStateConflict,
            });
        }
        if component.data.formation_id != input.formation_id {
            return Ok(RemoveFromBorderOutcome::ForeignComponent {
                error: NoSuchComponent,
            });
        }
        component.data.on_border = false;
        ComponentStorage::put(self, component);
        Ok(RemoveFromBorderOutcome::Unbordered {
            component_unbordered: ComponentUnbordered {
                component_id: input.component_id,
                formation_id: input.formation_id,
            },
        })
    }
}
