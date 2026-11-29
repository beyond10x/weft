//! The view `weft.architecture.FormationWorkloads` (`ess/cloud/9-composition/architecture.yaml`,
//! `story:formation-edit-commands`): every `weft.architecture.ComponentWorkload` (the record
//! `AssignWorkload` keeps of which workload realizes which component in which revision and
//! environment) of the formation named, with its component by name, read through `component_id`
//! (one hop). An assignment whose component is not held has the name absent.

use crate::behaviour::{ComponentStorage, ComponentWorkloadStorage};
use weft_types::architecture::obligations::FormationWorkloadsQuery;
use weft_types::architecture::FormationWorkloads;
use weft_types::obligation::UnmetObligation;
use weft_types::shared::FormationId;

use crate::Ports;

impl FormationWorkloadsQuery for Ports {
    fn formation_workloads(
        &self,
        formation_id: FormationId,
    ) -> Result<Vec<FormationWorkloads>, UnmetObligation> {
        Ok(ComponentWorkloadStorage::list(self)
            .into_iter()
            .filter(|row| row.data.formation_id == formation_id)
            .map(|row| {
                let data = row.data;
                FormationWorkloads {
                    component: ComponentStorage::get(self, &data.component_id)
                        .map(|component| component.data.name),
                    component_workload_id: data.component_workload_id,
                    formation_id: data.formation_id,
                    formation_revision_id: data.formation_revision_id,
                    environment_id: data.environment_id,
                    component_id: data.component_id,
                    workload_id: data.workload_id,
                }
            })
            .collect())
    }
}
