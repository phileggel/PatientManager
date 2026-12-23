use crate::shared::logger::BACKEND;
use std::sync::Arc;

use tauri::State;

use super::domain::{Procedure, ProcedureType, YearlyMetrics};
use super::error::ProcedureError;
use super::service::{ProcedureService, ProcedureTypeService};

use super::dto::RawProcedureType;

// ============ Tauri Commands ============

/// PRO-340, PRO-340A — writes off a procedure's awaited amount, dated today.
#[tauri::command]
#[specta::specta]
pub async fn write_off_procedure(
    id: String,
    service: State<'_, Arc<ProcedureService>>,
) -> Result<Procedure, ProcedureError> {
    tracing::info!(target: BACKEND, procedure_id = %id, "Processing write off procedure");
    service
        .write_off_procedure(&id, chrono::Local::now().date_naive())
        .await
}

/// PRO-341, PRO-341A — undoes a procedure's write-off.
#[tauri::command]
#[specta::specta]
pub async fn undo_procedure_write_off(
    id: String,
    service: State<'_, Arc<ProcedureService>>,
) -> Result<Procedure, ProcedureError> {
    tracing::info!(target: BACKEND, procedure_id = %id, "Processing undo procedure write-off");
    service.undo_procedure_write_off(&id).await
}

/// PRO-344 — the written-off procedures, whatever their date, by procedure date.
#[tauri::command]
#[specta::specta]
pub async fn get_written_off_procedures(
    service: State<'_, Arc<ProcedureService>>,
) -> Result<Vec<Procedure>, ProcedureError> {
    service.read_written_off_procedures().await.inspect(|procedures| {
        tracing::info!(target: BACKEND, count = procedures.len(), "Written-off procedures read");
    })
}

/// #426 — the dashboard's figures of every year with a procedure or a payment.
#[tauri::command]
#[specta::specta]
pub async fn read_yearly_metrics(
    service: State<'_, Arc<ProcedureService>>,
    types: State<'_, Arc<ProcedureTypeService>>,
) -> Result<YearlyMetrics, ProcedureError> {
    service
        .read_yearly_metrics(&types)
        .await
        .inspect(|metrics| {
            tracing::info!(target: BACKEND, years = metrics.years.len(), "Yearly metrics read");
        })
}

/// Tauri command: Add a new procedure type
#[tauri::command]
#[specta::specta]
pub async fn add_procedure_type(
    name: String,
    default_amount: i64,
    category: Option<String>,
    service: State<'_, Arc<ProcedureTypeService>>,
) -> Result<ProcedureType, ProcedureError> {
    tracing::info!(target: BACKEND, "Processing add procedure type request");

    service
        .add_procedure_type(name, default_amount, category)
        .await
        .inspect(|pt| {
            tracing::info!(target: BACKEND, procedure_type_id = ?pt.id, "Procedure type added successfully");
        })
}

/// Tauri command: Read all procedure types
#[tauri::command]
#[specta::specta]
pub async fn read_all_procedure_types(
    service: State<'_, Arc<ProcedureTypeService>>,
) -> Result<Vec<ProcedureType>, ProcedureError> {
    tracing::info!(target: BACKEND, "Processing read all procedure types request");

    service
        .read_all_procedure_types()
        .await
        .inspect(|pts| {
            tracing::info!(target: BACKEND, count = pts.len(), "Retrieved procedure types successfully");
        })
}

/// Tauri command: Update an existing procedure type
#[tauri::command]
#[specta::specta]
pub async fn update_procedure_type(
    raw: RawProcedureType,
    service: State<'_, Arc<ProcedureTypeService>>,
) -> Result<ProcedureType, ProcedureError> {
    tracing::info!(target: BACKEND, procedure_type_id = %raw.id, "Processing update procedure type request");

    service
        .update_procedure_type(raw)
        .await
        .inspect(|pt| {
            tracing::info!(target: BACKEND, procedure_type_id = ?pt.id, "Procedure type updated successfully");
        })
}
