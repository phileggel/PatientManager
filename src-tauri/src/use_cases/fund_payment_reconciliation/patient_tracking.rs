//! What a validation makes of its patients' latest procedure (PRO-262, PRO-265).

use std::collections::{HashMap, HashSet};

use super::error::FundPaymentReconciliationError;
use super::validation_plan::ValidationPlan;
use super::FundPaymentGroupCandidate;
use crate::context::patient::{LatestProcedure, Patient, PatientService};
use crate::context::procedure::{Procedure, ProcedureError, ProcedureService};

impl ValidationPlan {
    /// PRO-262 — the procedures the validation creates move their patients' tracking fields,
    /// written with the rest of the plan. They are taken in the statement's order: of two on
    /// one date, the first counts. PRO-265 — those of a corrected procedure's patient are found
    /// again among all its procedures, the created ones last.
    pub(super) async fn track_latest_procedures(
        &mut self,
        candidates: &[FundPaymentGroupCandidate],
        patient_service: &PatientService,
        procedure_service: &ProcedureService,
    ) -> Result<(), FundPaymentReconciliationError> {
        let recorded = self.procedures_of_corrected(procedure_service).await?;
        let corrected: HashSet<&str> = (recorded.iter())
            .map(|procedure| procedure.patient_id.as_str())
            .collect();

        let mut lines: Vec<_> = candidates.iter().flat_map(|c| &c.lines).collect();
        lines.sort_by_key(|line| line.line_index);
        let created: HashMap<&str, &Procedure> = (self.new_procedures.iter())
            .map(|procedure| (procedure.id.as_str(), procedure))
            .collect();
        let in_order: Vec<&Procedure> = (lines.into_iter())
            .flat_map(|line| &line.procedure_ids)
            .filter_map(|id| created.get(id.as_str()).copied())
            .collect();

        let to_read: HashSet<&str> = (in_order.iter())
            .map(|procedure| procedure.patient_id.as_str())
            .chain(corrected.iter().copied())
            .filter(|id| {
                !(self.new_patients.iter().chain(&self.patients_to_update)).any(|p| p.id == *id)
            })
            .collect();
        let mut read = Vec::new();
        if !to_read.is_empty() {
            let to_read: Vec<String> = to_read.into_iter().map(str::to_string).collect();
            read = patient_service.read_patients_by_ids(&to_read).await?;
        }

        let mut moved: HashSet<String> = HashSet::new();
        for patient in (self.new_patients.iter_mut())
            .chain(&mut self.patients_to_update)
            .chain(&mut read)
        {
            let of_patient = |procedure: &&Procedure| procedure.patient_id == patient.id;
            let new = in_order.iter().copied().filter(of_patient);
            let is_moved = if corrected.contains(patient.id.as_str()) {
                let all: Vec<_> = (recorded.iter().filter(of_patient))
                    .chain(new)
                    .map(as_latest)
                    .collect();
                patient.recompute_latest_procedure(all)
            } else {
                let new: Vec<_> = new.map(as_latest).collect();
                let mut is_moved = false;
                for procedure in new {
                    is_moved |= patient.record_procedure(procedure);
                }
                is_moved
            };
            if is_moved {
                moved.insert(patient.id.clone());
            }
        }
        let is_moved = |patient: &Patient| moved.contains(&patient.id);
        self.patients_to_update
            .extend(read.into_iter().filter(is_moved));
        Ok(())
    }

    /// Every procedure recorded for the patients of the corrected ones, as the plan leaves it.
    async fn procedures_of_corrected(
        &self,
        procedure_service: &ProcedureService,
    ) -> Result<Vec<Procedure>, ProcedureError> {
        let patients: HashSet<&String> = (self.corrected_procedures.iter())
            .filter_map(|id| self.procedures_to_update.get(id))
            .map(|procedure| &procedure.patient_id)
            .collect();
        if patients.is_empty() {
            return Ok(Vec::new());
        }
        let patients: Vec<String> = patients.into_iter().cloned().collect();
        let recorded = (procedure_service.read_procedures_by_patient_ids(&patients)).await?;
        Ok((recorded.into_iter())
            .map(|stored| match self.procedures_to_update.get(&stored.id) {
                Some(planned) => planned.clone(),
                None => stored,
            })
            .collect())
    }
}

/// What the patient's defaults keep of this procedure.
fn as_latest(procedure: &Procedure) -> LatestProcedure {
    LatestProcedure::new(
        procedure.procedure_date,
        procedure.procedure_type_id.clone(),
        procedure.fund_id.clone(),
        procedure.billed_amount,
    )
}
