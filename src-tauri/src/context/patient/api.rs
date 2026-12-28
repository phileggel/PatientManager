use crate::shared::logger::BACKEND;
use std::sync::Arc;

use tauri::State;

use crate::context::patient::{Patient, PatientError, PatientService};

// ============ Tauri Commands ============

/// Tauri command: Read all patients
#[tauri::command]
pub async fn read_all_patients(
    service: State<'_, Arc<PatientService>>,
) -> Result<Vec<Patient>, PatientError> {
    tracing::info!(target: BACKEND, "Processing read all patients request");

    service.get_all_patients().await.inspect(|patients| {
        tracing::info!(target: BACKEND, count = patients.len(), "Retrieved patients successfully");
    })
}

/// Tauri command: Update an existing patient
#[tauri::command]
pub async fn update_patient(
    patient: Patient,
    service: State<'_, Arc<PatientService>>,
) -> Result<Patient, PatientError> {
    tracing::info!(target: BACKEND, patient_id = ?patient.id, "Processing update patient request");

    service.edit_patient(patient).await.inspect(|patient| {
        tracing::info!(target: BACKEND, patient_id = ?patient.id, "Patient updated successfully");
    })
}
