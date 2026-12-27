//! What a validation makes of its patients' latest procedure (PRO-262).

use std::collections::HashMap;

use super::validation_plan::ValidationPlan;
use super::FundPaymentGroupCandidate;
use crate::context::patient::{LatestProcedure, Patient, PatientError, PatientService};
use crate::context::procedure::Procedure;

impl ValidationPlan {
    /// PRO-262 — the procedures the validation creates move their patients' tracking fields,
    /// written with the rest of the plan. They are taken in the statement's order: of two on
    /// one date, the first counts.
    pub(super) async fn track_latest_procedures(
        &mut self,
        candidates: &[FundPaymentGroupCandidate],
        patient_service: &PatientService,
    ) -> Result<(), PatientError> {
        let mut lines: Vec<_> = candidates.iter().flat_map(|c| &c.lines).collect();
        lines.sort_by_key(|line| line.line_index);
        let created: HashMap<&str, &Procedure> = (self.new_procedures.iter())
            .map(|procedure| (procedure.id.as_str(), procedure))
            .collect();
        let in_order: Vec<&Procedure> = (lines.into_iter())
            .flat_map(|line| &line.procedure_ids)
            .filter_map(|id| created.get(id.as_str()).copied())
            .collect();

        let to_read: Vec<String> = (in_order.iter())
            .map(|procedure| &procedure.patient_id)
            .filter(|id| {
                !(self.new_patients.iter().chain(&self.patients_to_update)).any(|p| p.id == **id)
            })
            .cloned()
            .collect();
        let mut read = Vec::new();
        if !to_read.is_empty() {
            read = patient_service.read_patients_by_ids(&to_read).await?;
        }

        let mut moved: Vec<String> = Vec::new();
        for procedure in in_order {
            let patient = (self.new_patients.iter_mut())
                .chain(&mut self.patients_to_update)
                .chain(&mut read)
                .find(|patient| patient.id == procedure.patient_id);
            if let Some(patient) = patient {
                if patient.record_procedure(as_latest(procedure)) {
                    moved.push(patient.id.clone());
                }
            }
        }
        let is_moved = |patient: &Patient| moved.contains(&patient.id);
        self.patients_to_update
            .extend(read.into_iter().filter(is_moved));
        Ok(())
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
