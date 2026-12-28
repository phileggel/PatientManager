//! Recording a patient by hand, asked about first when one is recorded already under that name
//! or a close one (PAT-021 to PAT-026).

use crate::context::patient::Patient;
use crate::shared::logger::BACKEND;

use super::error::{PatientDuplicatesError, PatientDuplicatesTask};
use super::orchestrator::PatientDuplicatesOrchestrator;
use super::pairs::{recorded_like, PatientSummary};

impl PatientDuplicatesOrchestrator {
    /// PAT-020, PAT-021 — records a patient, unless some are recorded that look like it and the
    /// user has not confirmed. What the patient's own rules refuse is told first (PAT-023).
    pub async fn record_patient(
        &self,
        name: Option<String>,
        ssn: Option<String>,
        is_confirmed: bool,
    ) -> Result<Patient, PatientDuplicatesError> {
        if !is_confirmed {
            let patient = (self.patient_service)
                .judge_new_patient(name.clone(), ssn.clone())
                .await?;
            let patients = self.recorded_like(&patient).await?;
            if !patients.is_empty() {
                tracing::info!(target: BACKEND, count = patients.len(), "record_patient: recorded already?");
                return Err(PatientDuplicatesTask::PatientMaybeRecorded { patients }.into());
            }
        }
        Ok(self.patient_service.create_patient(name, ssn).await?)
    }

    /// PAT-026 — the recorded patient the user chooses instead, with the SSN typed when it has
    /// none.
    pub async fn choose_recorded(
        &self,
        patient_id: &str,
        typed_ssn: Option<String>,
    ) -> Result<Patient, PatientDuplicatesError> {
        Ok((self.patient_service)
            .complete_ssn(patient_id, typed_ssn)
            .await?)
    }

    async fn recorded_like(
        &self,
        patient: &Patient,
    ) -> Result<Vec<PatientSummary>, PatientDuplicatesError> {
        let Some(name) = patient.name.as_deref() else {
            return Ok(Vec::new());
        };
        let recorded = self.read_summaries().await?;
        Ok(recorded_like(name, patient.ssn.as_deref(), recorded))
    }
}
