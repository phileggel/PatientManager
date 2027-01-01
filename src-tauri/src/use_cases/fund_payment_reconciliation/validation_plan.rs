//! What a statement's validation will write, as it is decided (FPA-076).

use std::collections::{HashMap, HashSet};

use super::link_corrections::PlannedRefundLink;
use super::{AutoCorrection, FundPaymentGroupCandidate};
use crate::context::fund::Fund;
use crate::context::patient::{other_ssn_holder, Patient, PatientError, PatientService};
use crate::context::procedure::{
    ExpectedPaymentMethod, Procedure, ProcedureError, ProcedureRefund,
};
use crate::shared::logger::BACKEND;

/// Everything a validation will write, decided before the first write so that
/// it is written on one transaction (FPA-076).
#[derive(Default)]
pub(super) struct ValidationPlan {
    /// Every fund recorded when the validation starts, read once (BE-28).
    pub(super) recorded_funds: Vec<Fund>,
    /// The label of each group, in the statement's order (FPA-260).
    pub(super) statement_labels: Vec<String>,
    /// The procedures the matching gave the lines of the statement (FPA-248).
    pub(super) matched_procedures: HashSet<String>,
    pub(super) new_funds: Vec<Fund>,
    pub(super) new_patients: Vec<Patient>,
    pub(super) patients_to_update: Vec<Patient>,
    pub(super) new_procedures: Vec<Procedure>,
    pub(super) procedures_to_update: HashMap<String, Procedure>,
    /// Those whose amount, fund or date the statement corrects (PRO-265).
    pub(super) corrected_procedures: HashSet<String>,
    /// The patient this validation gives an SSN no stored patient holds (FPA-242, FPA-246).
    pub(super) patient_of_ssn: HashMap<String, String>,
    /// The stored holders of each SSN read in one batch (BE-28), in the order read,
    /// none when nobody holds it; an SSN not in it was not read.
    pub(super) holders_of_ssn: HashMap<String, Vec<String>>,
    pub(super) refund_links: Vec<PlannedRefundLink>,
    pub(super) refunds: Vec<ProcedureRefund>,
}

/// A procedure created or linked for a line of the statement: it joins the payment of that
/// line (FPA-022).
pub(super) struct PlacedProcedure {
    pub(super) line_index: u32,
    pub(super) procedure_id: String,
}

impl ValidationPlan {
    /// The plan of a validation that starts: what is recorded and what the matching found,
    /// before any correction.
    pub(super) fn of(recorded_funds: Vec<Fund>, candidates: &[FundPaymentGroupCandidate]) -> Self {
        Self {
            recorded_funds,
            statement_labels: candidates.iter().map(|c| c.fund_label.clone()).collect(),
            matched_procedures: (candidates.iter())
                .flat_map(|candidate| candidate.procedure_ids().cloned())
                .collect(),
            ..Self::default()
        }
    }

    /// The SSNs of the lines a validation creates or links (FPA-250, FPA-257, FPA-240,
    /// FPA-241).
    pub(super) fn line_ssns(corrections: &[AutoCorrection]) -> Vec<&str> {
        corrections
            .iter()
            .filter_map(|correction| match correction {
                AutoCorrection::CreateProcedure { ssn, .. } => Some(ssn.as_str()),
                AutoCorrection::SplitIntoProcedures { line, .. }
                | AutoCorrection::LinkRefund { line, .. } => Some(line.ssn.as_str()),
                AutoCorrection::LinkProcedure { pdf_ssn, .. } => Some(pdf_ssn.as_str()),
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
            .filter(|ssn| !self.holders_of_ssn.contains_key(*ssn))
            .map(str::to_string)
            .collect();
        unread.sort_unstable();
        unread.dedup();
        if unread.is_empty() {
            return Ok(());
        }
        let mut holders: HashMap<String, Vec<String>> = HashMap::new();
        for patient in patient_service.find_patients_by_ssns(&unread).await? {
            if let Some(ssn) = patient.ssn {
                holders.entry(ssn).or_default().push(patient.id);
            }
        }
        for ssn in unread {
            let holders = holders.remove(&ssn).unwrap_or_default();
            self.holders_of_ssn.insert(ssn, holders);
        }
        Ok(())
    }

    /// The stored patient holding an SSN: from the batch read when it was read
    /// (BE-28), else read now, for a caller that read nothing first. Of several, it is
    /// the first row read.
    pub(super) async fn stored_holder(
        &self,
        ssn: &str,
        patient_service: &PatientService,
    ) -> Result<Option<String>, PatientError> {
        match self.holders_of_ssn.get(ssn) {
            Some(holders) => Ok(holders.first().cloned()),
            None => Ok(patient_service
                .find_patient_by_ssn(ssn)
                .await?
                .map(|p| p.id)),
        }
    }

    /// FPA-245, FPA-246 — whether a link may give an SSN to this patient: no other record
    /// held it before the validation, no earlier link gave it to another patient.
    pub(super) fn may_link_give(&self, ssn: &str, patient_id: &str) -> bool {
        let held_by_another = (self.holders_of_ssn.get(ssn))
            .is_some_and(|holders| other_ssn_holder(holders, patient_id).is_some());
        let given_to_another =
            (self.patient_of_ssn.get(ssn)).is_some_and(|given| given != patient_id);
        !held_by_another && !given_to_another
    }

    /// FPA-240C — hold the linked procedures, those already corrected as they are, each a
    /// fund's to pay.
    pub(super) fn expect_from_fund(&mut self, linked: Vec<Procedure>) {
        for procedure in linked {
            let id = procedure.id.clone();
            let held = self.procedures_to_update.remove(&id).unwrap_or(procedure);
            self.procedures_to_update
                .insert(id, held.expecting(ExpectedPaymentMethod::Fund));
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

    /// FPA-249 — hold the procedures read. One that is missing was deleted since the statement was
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
