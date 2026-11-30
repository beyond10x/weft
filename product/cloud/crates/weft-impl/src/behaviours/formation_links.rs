//! The view `weft.architecture.FormationLinks` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:formation-edit-commands`): every link [`crate::links`] keeps whose formation is the one
//! named, with both ends by name, read through `caller_component_id` and `target_component_id`
//! (one hop each). An end whose component is not held has its name absent.

use crate::behaviour::ComponentStorage;
use weft_types::architecture::obligations::FormationLinksQuery;
use weft_types::architecture::FormationLinks;
use weft_types::obligation::UnmetObligation;
use weft_types::shared::{ComponentId, ComponentName, FormationId};

use crate::{links, Ports};

impl FormationLinksQuery for Ports {
    fn formation_links(
        &self,
        formation_id: FormationId,
    ) -> Result<Vec<FormationLinks>, UnmetObligation> {
        let name = |id: &ComponentId| -> Option<ComponentName> {
            ComponentStorage::get(self, id).map(|row| row.data.name)
        };
        Ok(links::list(self)
            .into_iter()
            .filter(|link| link.data.formation_id == formation_id)
            .map(|link| {
                let data = link.data;
                FormationLinks {
                    caller_name: name(&data.caller_component_id),
                    target_name: name(&data.target_component_id),
                    link_id: data.link_id,
                    formation_id: data.formation_id,
                    caller_component_id: data.caller_component_id,
                    target_component_id: data.target_component_id,
                    protocol: data.protocol,
                    port: data.port,
                    to_port: data.to_port,
                    from_port: data.from_port,
                }
            })
            .collect())
    }
}
