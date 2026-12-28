use std::sync::Arc;

use tauri::State;

use crate::context::patient::Patient;
use crate::shared::logger::BACKEND;

use super::error::PatientDuplicatesError;
use super::orchestrator::PatientDuplicatesOrchestrator;
use super::pairs::DuplicatePair;

/// PDU-010 to PDU-013 — the candidate pairs, in order.
#[tauri::command]
pub async fn list_patient_duplicates(
    orchestrator: State<'_, Arc<PatientDuplicatesOrchestrator>>,
) -> Result<Vec<DuplicatePair>, PatientDuplicatesError> {
    tracing::debug!(target: BACKEND, "list_patient_duplicates command");
    orchestrator.list_pairs().await
}

/// PDU-021 to PDU-026 — merge `other_patient_id` into `kept_patient_id`.
#[tauri::command]
pub async fn merge_patients(
    kept_patient_id: String,
    other_patient_id: String,
    orchestrator: State<'_, Arc<PatientDuplicatesOrchestrator>>,
) -> Result<(), PatientDuplicatesError> {
    tracing::info!(target: BACKEND, kept_patient_id = %kept_patient_id, other_patient_id = %other_patient_id, "merge_patients command");
    orchestrator
        .merge(&kept_patient_id, &other_patient_id)
        .await
}

/// PDU-030 to PDU-032 — record that two patients are different people.
#[tauri::command]
pub async fn dismiss_patient_duplicate(
    first_patient_id: String,
    second_patient_id: String,
    orchestrator: State<'_, Arc<PatientDuplicatesOrchestrator>>,
) -> Result<(), PatientDuplicatesError> {
    tracing::info!(target: BACKEND, first_patient_id = %first_patient_id, second_patient_id = %second_patient_id, "dismiss_patient_duplicate command");
    orchestrator
        .dismiss(&first_patient_id, &second_patient_id)
        .await
}

/// PAT-020, PAT-021 — record a patient typed by hand. `is_confirmed`: the user was shown those
/// recorded under that name or a close one, and creates it all the same.
#[tauri::command]
pub async fn add_patient(
    name: Option<String>,
    ssn: Option<String>,
    is_confirmed: bool,
    orchestrator: State<'_, Arc<PatientDuplicatesOrchestrator>>,
) -> Result<Patient, PatientDuplicatesError> {
    tracing::info!(target: BACKEND, has_name = name.is_some(), has_ssn = ssn.is_some(), "add_patient command");
    let patient = orchestrator.record_patient(name, ssn, is_confirmed).await?;
    tracing::info!(target: BACKEND, patient_id = %patient.id, "Patient added");
    Ok(patient)
}

/// PAT-026 — the recorded patient chosen for a procedure instead of a new one.
#[tauri::command]
pub async fn choose_recorded_patient(
    patient_id: String,
    typed_ssn: Option<String>,
    orchestrator: State<'_, Arc<PatientDuplicatesOrchestrator>>,
) -> Result<Patient, PatientDuplicatesError> {
    tracing::info!(target: BACKEND, patient_id = %patient_id, has_ssn = typed_ssn.is_some(), "choose_recorded_patient command");
    orchestrator.choose_recorded(&patient_id, typed_ssn).await
}
