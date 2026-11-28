//! `weft.architecture.AddToBorder` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:slot-node-network`: the `border` of an applied architecture), in the selection
//! precedence of its contract:
//!
//! 1. the input refusal `not-callers-scope` (a caller acting in no scope counts as another
//!    scope's);
//! 2. the existence checks in declaration order: `no-such-formation`, then `unknown-component`
//!    for a component no row carries (its `no-such-component` names the same case and is never
//!    reached);
//! 3. the predicates in declaration order: `formation-of-other-scope`, `retired`,
//!    `foreign-component` (a component of another formation);
//! 4. `bordered` otherwise: the component reads `on_border`, and `ComponentBordered`. A component
//!    already on the border is bordered again, unchanged.

use weft_types::architecture::obligations::AddToBorderBehavior;
use weft_types::architecture::{
    AddToBorder, AddToBorderOutcome, ComponentBordered, FormationState, FormationStateConflict,
    NoSuchComponent, NoSuchFormation,
};
use weft_types::behaviour::{ComponentStorage, Context, FormationStorage};
use weft_types::obligation::UnmetObligation;

use crate::Ports;

impl AddToBorderBehavior for Ports {
    fn add_to_border(&mut self, input: AddToBorder) -> Result<AddToBorderOutcome, UnmetObligation> {
        if Context::caller_scope_id(self).as_ref() != Some(&input.scope_id) {
            return Ok(AddToBorderOutcome::NotCallersScope {
                error: NoSuchFormation,
            });
        }
        let Some(formation) = FormationStorage::get(self, &input.formation_id) else {
            return Ok(AddToBorderOutcome::NoSuchFormation {
                error: NoSuchFormation,
            });
        };
        let Some(mut component) = ComponentStorage::get(self, &input.component_id) else {
            return Ok(AddToBorderOutcome::UnknownComponent {
                error: NoSuchComponent,
            });
        };
        if formation.data.scope_id != input.scope_id {
            return Ok(AddToBorderOutcome::FormationOfOtherScope {
                error: NoSuchFormation,
            });
        }
        if formation.state == FormationState::Retired {
            return Ok(AddToBorderOutcome::Retired {
                error: FormationStateConflict,
            });
        }
        if component.data.formation_id != input.formation_id {
            return Ok(AddToBorderOutcome::ForeignComponent {
                error: NoSuchComponent,
            });
        }
        component.data.on_border = true;
        ComponentStorage::put(self, component);
        Ok(AddToBorderOutcome::Bordered {
            component_bordered: ComponentBordered {
                component_id: input.component_id,
                formation_id: input.formation_id,
            },
        })
    }
}
