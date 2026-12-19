use std::sync::Arc;

use tauri::State;

use crate::context::bank::BankEntryType;

use super::error::BankManualMatchError;
use super::orchestrator::{
    BankEntryEdit, BankManualMatchOrchestrator, BankManualMatchResult,
    DirectPaymentProcedureCandidate, FundGroupCandidate, FundWireProcedureCandidate,
    FundWireSettlement,
};

// ======================================================================
// FUND transfers
// ======================================================================

/// R6 — Return Active fund payment groups within the 7-day window of transfer_date.
#[tauri::command]
#[specta::specta]
pub async fn get_unsettled_fund_groups(
    transfer_date: String,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
    orchestrator.get_unsettled_fund_groups(&transfer_date).await
}

/// R12 — Return all Active fund payment groups (no date constraint).
#[tauri::command]
#[specta::specta]
pub async fn get_all_unsettled_fund_groups(
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
    orchestrator.get_all_unsettled_fund_groups().await
}

/// R7 — Create a FUND bank transfer linked to the given group IDs.
#[tauri::command]
#[specta::specta]
pub async fn create_fund_transfer(
    bank_account_id: String,
    transfer_date: String,
    group_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<BankManualMatchResult, BankManualMatchError> {
    orchestrator
        .create_fund_transfer(bank_account_id, transfer_date, group_ids)
        .await
}

/// BSM-050 — Return the open procedures of a fund (BAS-112), oldest first.
#[tauri::command]
#[specta::specta]
pub async fn get_open_procedures_of_fund(
    fund_id: String,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<FundWireProcedureCandidate>, BankManualMatchError> {
    orchestrator.get_open_procedures_of_fund(&fund_id).await
}

/// BSM-051 — Record a fund's wire on open procedures: their group is created
/// and settled by the wire.
#[tauri::command]
#[specta::specta]
pub async fn create_fund_wire_from_procedures(
    bank_account_id: String,
    transfer_date: String,
    fund_id: String,
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<BankManualMatchResult, BankManualMatchError> {
    orchestrator
        .create_fund_wire_from_procedures(bank_account_id, transfer_date, fund_id, procedure_ids)
        .await
}

/// R9 — Update a FUND transfer: change date and/or linked groups.
#[tauri::command]
#[specta::specta]
pub async fn update_fund_transfer(
    transfer_id: String,
    new_transfer_date: String,
    new_group_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<BankEntryEdit, BankManualMatchError> {
    orchestrator
        .update_fund_transfer(transfer_id, new_transfer_date, new_group_ids)
        .await
}

/// R8 — Delete a FUND transfer: revert linked groups to Active, hard-delete transfer.
#[tauri::command]
#[specta::specta]
pub async fn delete_fund_transfer(
    transfer_id: String,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<(), BankManualMatchError> {
    orchestrator.delete_fund_transfer(transfer_id).await
}

// ======================================================================
// Direct payments (CHECK / CREDIT_CARD / CASH)
// ======================================================================

/// R14 — Return CREATED procedures within the 7-day window of payment_date.
#[tauri::command]
#[specta::specta]
pub async fn get_eligible_procedures_for_direct_payment(
    payment_date: String,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
    orchestrator
        .get_eligible_procedures_for_direct_payment(&payment_date)
        .await
}

/// R20 — Return all CREATED procedures (no date constraint).
#[tauri::command]
#[specta::specta]
pub async fn get_all_eligible_procedures_for_direct_payment(
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
    orchestrator
        .get_all_eligible_procedures_for_direct_payment()
        .await
}

/// R15 — Create a direct payment transfer linked to the given procedure IDs.
#[tauri::command]
#[specta::specta]
pub async fn create_direct_transfer(
    bank_account_id: String,
    transfer_date: String,
    transfer_type: BankEntryType,
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<BankManualMatchResult, BankManualMatchError> {
    orchestrator
        .create_direct_transfer(bank_account_id, transfer_date, transfer_type, procedure_ids)
        .await
}

/// R17 — Update a direct transfer: change date and/or linked procedures.
#[tauri::command]
#[specta::specta]
pub async fn update_direct_transfer(
    transfer_id: String,
    new_transfer_date: String,
    new_procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<BankEntryEdit, BankManualMatchError> {
    orchestrator
        .update_direct_transfer(transfer_id, new_transfer_date, new_procedure_ids)
        .await
}

/// R16 — Delete a direct transfer: revert procedures to Created, hard-delete transfer.
#[tauri::command]
#[specta::specta]
pub async fn delete_direct_transfer(
    transfer_id: String,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<(), BankManualMatchError> {
    orchestrator.delete_direct_transfer(transfer_id).await
}

// ======================================================================
// Read helpers
// ======================================================================

/// BSM-060 — every fund's wire with the number of groups it settles.
#[tauri::command]
#[specta::specta]
pub async fn get_fund_wires(
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<FundWireSettlement>, BankManualMatchError> {
    orchestrator.get_fund_wires().await
}

/// Return the fund group IDs linked to a FUND transfer.
#[tauri::command]
#[specta::specta]
pub async fn get_transfer_fund_group_ids(
    transfer_id: String,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<String>, BankManualMatchError> {
    orchestrator.get_transfer_fund_group_ids(&transfer_id).await
}

/// Return the procedure IDs linked to a direct payment transfer.
#[tauri::command]
#[specta::specta]
pub async fn get_transfer_procedure_ids(
    transfer_id: String,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<String>, BankManualMatchError> {
    orchestrator.get_transfer_procedure_ids(&transfer_id).await
}

/// R21 — Return fund group candidates by IDs for the edit modal (groups are BankPaid).
#[tauri::command]
#[specta::specta]
pub async fn get_fund_groups_by_ids(
    group_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
    orchestrator.get_fund_groups_by_ids(group_ids).await
}

/// R21 — Return procedure candidates by IDs for the edit modal (procedures are DirectlyPaid).
#[tauri::command]
#[specta::specta]
pub async fn get_procedures_by_ids(
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
    orchestrator.get_procedures_by_ids(procedure_ids).await
}

/// BSM-072, BSM-073 — the total amount of a selection of groups, before the
/// wire is recorded.
#[tauri::command]
#[specta::specta]
pub async fn get_fund_groups_total(
    group_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<i64, BankManualMatchError> {
    orchestrator.get_fund_groups_total(group_ids).await
}

/// BSM-072, BSM-073 — the billed total of a selection of procedures, before
/// the entry is recorded.
#[tauri::command]
#[specta::specta]
pub async fn get_procedures_total(
    procedure_ids: Vec<String>,
    orchestrator: State<'_, Arc<BankManualMatchOrchestrator>>,
) -> Result<i64, BankManualMatchError> {
    orchestrator.get_procedures_total(procedure_ids).await
}
