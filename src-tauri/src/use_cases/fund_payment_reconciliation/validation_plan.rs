//! What a statement's validation will write, as it is decided (FPA-076).

use std::collections::HashMap;

use super::link_corrections::PlannedRefundLink;
use crate::context::fund::Fund;
use crate::context::patient::Patient;
use crate::context::procedure::{Procedure, ProcedureError, ProcedureRefund};
use crate::shared::logger::BACKEND;

/// Everything a validation will write, decided before the first write so that
/// it is written on one transaction (FPA-076).
#[derive(Default)]
pub(super) struct ValidationPlan {
    pub(super) new_funds: Vec<Fund>,
    pub(super) new_patients: Vec<Patient>,
    pub(super) patients_to_update: Vec<Patient>,
    pub(super) new_procedures: Vec<Procedure>,
    pub(super) procedures_to_update: HashMap<String, Procedure>,
    /// The patient this validation gives an SSN no stored patient holds (FPA-242).
    pub(super) patient_of_ssn: HashMap<String, String>,
    pub(super) refund_links: Vec<PlannedRefundLink>,
    pub(super) refunds: Vec<ProcedureRefund>,
}

impl ValidationPlan {
    /// The procedures of the groups the plan does not hold yet; the others carry their
    /// corrections, or are still to be created.
    pub(super) fn procedures_to_read<'a>(
        &self,
        in_groups: impl Iterator<Item = &'a String>,
    ) -> Vec<String> {
        in_groups
            .filter(|id| {
                !self.procedures_to_update.contains_key(*id)
                    && !self.new_procedures.iter().any(|p| &p.id == *id)
            })
            .cloned()
            .collect()
    }

    /// Hold the procedures read. One that is missing was deleted since the statement was
    /// read: the validation is refused, before its first write.
    pub(super) fn hold_read(
        &mut self,
        asked: Vec<String>,
        read: Vec<Procedure>,
    ) -> Result<(), ProcedureError> {
        self.procedures_to_update
            .extend(read.into_iter().map(|p| (p.id.clone(), p)));
        let gone = asked
            .into_iter()
            .find(|id| !self.procedures_to_update.contains_key(id));
        match gone {
            None => Ok(()),
            Some(procedure_id) => {
                tracing::warn!(target: BACKEND, %procedure_id, "Validation refused: a procedure is gone");
                Err(ProcedureError::ProcedureNotFound { procedure_id })
            }
        }
    }
}
