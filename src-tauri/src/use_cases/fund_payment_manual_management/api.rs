use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::error::FundPaymentManualManagementError;
use super::{CarePeriod, FundPaymentGroupEdit, FundPaymentManualManagementOrchestrator};
use crate::context::fund::FundPaymentGroup;
use crate::context::procedure::Procedure;
use crate::shared::logger::BACKEND;

/// Response for the edit modal: procedures in the group + procedures available to add
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct FundPaymentGroupEditData {
    /// Procedures currently in the group (Reconciled / PartiallyReconciled)
    pub current_procedures: Vec<Procedure>,
    /// Created procedures for the same fund not yet in the group
    pub available_procedures: Vec<Procedure>,
}

/// Tauri command: Delete a fund payment group with procedure cleanup
///
/// Deletes the group, its lines, and resets associated procedures
/// (status → Created, clears fund_reconciliation_date and paid_amount).
/// REF-240: the use case rejects deletion of a refund's group.
#[tauri::command]
pub async fn delete_fund_payment_group(
    group_id: String,
    orchestrator: State<'_, Arc<FundPaymentManualManagementOrchestrator>>,
) -> Result<(), FundPaymentManualManagementError> {
    tracing::info!(target: BACKEND, group_id = %group_id, "Processing delete fund payment group request");

    orchestrator
        .delete_group_with_cleanup(&group_id)
        .await
        .inspect(|_| {
            tracing::info!(target: BACKEND, group_id = %group_id, "Fund payment group deleted with cleanup");
        })
}

/// Tauri command: Create a fund payment group from manual UI selection
///
/// Calculates total_amount from procedure amounts and sets procedures to Reconciled.
#[tauri::command]
pub async fn create_fund_payment_group(
    fund_id: String,
    payment_date: String,
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<FundPaymentManualManagementOrchestrator>>,
) -> Result<FundPaymentGroup, FundPaymentManualManagementError> {
    tracing::info!(
        target: BACKEND,
        fund_id = %fund_id,
        payment_date = %payment_date,
        procedure_count = procedure_ids.len(),
        "Processing create fund payment group request"
    );

    orchestrator
        .create_group(fund_id, payment_date, procedure_ids)
        .await
        .inspect(|group| {
            tracing::info!(target: BACKEND, group_id = %group.id, "Fund payment group created successfully");
        })
}

/// Tauri command: Update a fund payment group with new procedures
///
/// Handles add/remove procedure logic via orchestrator:
/// - Removed procedures → reset to Created
/// - Added procedures → set to Reconciled
/// - Recalculates total_amount
/// - Rejects a group a bank entry settles (FPM-340), or one that holds an overpaid procedure or
///   a refund (REF-257)
#[tauri::command]
pub async fn update_fund_payment_group_with_procedures(
    group_id: String,
    payment_date: String,
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<FundPaymentManualManagementOrchestrator>>,
) -> Result<FundPaymentGroupEdit, FundPaymentManualManagementError> {
    tracing::info!(
        target: BACKEND,
        group_id = %group_id,
        payment_date = %payment_date,
        procedure_count = procedure_ids.len(),
        "Processing update fund payment group request"
    );

    orchestrator
        .update_group(group_id, payment_date, procedure_ids)
        .await
}

/// Tauri command: Get edit data for a fund payment group
///
/// Returns two classified lists server-side so the frontend only handles display:
/// - `current_procedures`: in the group (Reconciled / PartiallyReconciled)
/// - `available_procedures`: Created procedures for the same fund, not in the group
#[tauri::command]
pub async fn get_fund_payment_group_edit_data(
    group_id: String,
    orchestrator: State<'_, Arc<FundPaymentManualManagementOrchestrator>>,
) -> Result<FundPaymentGroupEditData, FundPaymentManualManagementError> {
    tracing::info!(
        target: BACKEND,
        group_id = %group_id,
        "Processing get fund payment group edit data request"
    );

    let (current_procedures, available_procedures) =
        orchestrator.get_group_edit_data(&group_id).await?;

    tracing::info!(
        target: BACKEND,
        group_id = %group_id,
        current_count = current_procedures.len(),
        available_count = available_procedures.len(),
        "Fund payment group edit data retrieved successfully"
    );

    Ok(FundPaymentGroupEditData {
        current_procedures,
        available_procedures,
    })
}

/// FPM-560 — the total a fund payment group would have with these procedures.
#[tauri::command]
pub async fn get_fund_payment_group_total_with(
    group_id: String,
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<FundPaymentManualManagementOrchestrator>>,
) -> Result<i64, FundPaymentManualManagementError> {
    tracing::debug!(target: BACKEND, group_id = %group_id, procedure_count = procedure_ids.len(), "Computing the total of an edited fund payment group");
    orchestrator.total_with(&group_id, procedure_ids).await
}

/// FPM-520 — the total a new fund payment group of these procedures would have.
#[tauri::command]
pub async fn get_new_fund_payment_group_total(
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<FundPaymentManualManagementOrchestrator>>,
) -> Result<i64, FundPaymentManualManagementError> {
    tracing::debug!(target: BACKEND, procedure_count = procedure_ids.len(), "Computing the total of a new fund payment group");
    orchestrator.total_of_new(procedure_ids).await
}

/// FPM-361 — the care period of every fund payment group.
#[tauri::command]
pub async fn get_fund_payment_care_periods(
    orchestrator: State<'_, Arc<FundPaymentManualManagementOrchestrator>>,
) -> Result<Vec<CarePeriod>, FundPaymentManualManagementError> {
    orchestrator.care_periods().await
}
