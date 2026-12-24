//! What a statement's validation will write, as it is decided (FPA-076).

use std::collections::HashMap;

use super::link_corrections::PlannedRefundLink;
use super::AutoCorrection;
use crate::context::fund::Fund;
use crate::context::patient::{Patient, PatientError, PatientService};
use crate::context::procedure::{Procedure, ProcedureError, ProcedureRefund};
use crate::shared::logger::BACKEND;

/// Everything a validation will write, decided before the first write so that
/// it is written on one transaction (FPA-076).
#[derive(Default)]
pub(super) struct ValidationPlan {
    /// Every fund recorded when the validation starts, read once (BE-28).
    pub(super) recorded_funds: Vec<Fund>,
    /// The label of each group, in the statement's order (FPA-260).
    pub(super) statement_labels: Vec<String>,
    pub(super) new_funds: Vec<Fund>,
    pub(super) new_patients: Vec<Patient>,
    pub(super) patients_to_update: Vec<Patient>,
    pub(super) new_procedures: Vec<Procedure>,
    pub(super) procedures_to_update: HashMap<String, Procedure>,
    /// The patient this validation gives an SSN no stored patient holds (FPA-242).
    pub(super) patient_of_ssn: HashMap<String, String>,
    /// The stored holder of each SSN read in one batch (BE-28), `None` when nobody
    /// holds it; an SSN not in it was not read.
    pub(super) holder_of_ssn: HashMap<String, Option<String>>,
    pub(super) refund_links: Vec<PlannedRefundLink>,
    pub(super) refunds: Vec<ProcedureRefund>,
}

impl ValidationPlan {
    /// The SSNs of the lines a validation creates or links (FPA-250, FPA-257, FPA-241).
    pub(super) fn line_ssns(corrections: &[AutoCorrection]) -> Vec<&str> {
        corrections
            .iter()
            .filter_map(|correction| match correction {
                AutoCorrection::CreateProcedure { ssn, .. } => Some(ssn.as_str()),
                AutoCorrection::SplitIntoProcedures { line, .. }
                | AutoCorrection::LinkRefund { line, .. } => Some(line.ssn.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Read in one query the stored holders of the SSNs not read yet (BE-28).
    pub(super) async fn read_holders(
        &mut self,
        ssns: Vec<&str>,
        patient_service: &PatientService,
    ) -> Result<(), PatientError> {
        let mut unread: Vec<String> = (ssns.into_iter())
            .filter(|ssn| !self.holder_of_ssn.contains_key(*ssn))
            .map(str::to_string)
            .collect();
        unread.sort_unstable();
        unread.dedup();
        if unread.is_empty() {
            return Ok(());
        }
        // Two holders of one SSN: the first row read keeps it, as `find_patient_by_ssn` did.
        let mut holders: HashMap<String, String> = HashMap::new();
        for patient in patient_service.find_patients_by_ssns(&unread).await? {
            if let Some(ssn) = patient.ssn {
                holders.entry(ssn).or_insert(patient.id);
            }
        }
        for ssn in unread {
            let holder = holders.get(&ssn).cloned();
            self.holder_of_ssn.insert(ssn, holder);
        }
        Ok(())
    }

    /// The stored patient holding an SSN: from the batch read when it was read
    /// (BE-28), else read now, for a caller that read nothing first.
    pub(super) async fn stored_holder(
        &self,
        ssn: &str,
        patient_service: &PatientService,
    ) -> Result<Option<String>, PatientError> {
        match self.holder_of_ssn.get(ssn) {
            Some(holder) => Ok(holder.clone()),
            None => Ok(patient_service
                .find_patient_by_ssn(ssn)
                .await?
                .map(|p| p.id)),
        }
    }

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

#[cfg(test)]
#[path = "validation_plan_tests.rs"]
mod tests;
