//! The view `weft.architecture.FormationBorder` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:formation-edit-commands`): the border's routes of the formation named, one row per
//! `weft.architecture.Route`.
//!
//! weft keeps no route: `AddRoute` answers the Unimplemented stub, and every command and view of
//! `Route` is an obligation, so `build.rs` writes no storage port for it. Every formation's border
//! therefore has no route, and the view answers no row. The border's components are the
//! `FormationComponents` rows with `on_border`. The story that stores a route reads it here; the
//! test `formation_edit::the_routed_refusals_wait_for_add_route` fails as soon as `AddRoute`
//! answers.

use weft_types::architecture::obligations::FormationBorderQuery;
use weft_types::architecture::FormationBorder;
use weft_types::obligation::UnmetObligation;
use weft_types::shared::FormationId;

use crate::Ports;

impl FormationBorderQuery for Ports {
    fn formation_border(
        &self,
        _formation_id: FormationId,
    ) -> Result<Vec<FormationBorder>, UnmetObligation> {
        Ok(Vec::new())
    }
}
