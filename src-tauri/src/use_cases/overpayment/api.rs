use std::sync::Arc;

use tauri::State;

use crate::shared::logger::BACKEND;

use super::domain::{
    CancelOverpaymentRequest, CreateOverpaymentRequest, LinkRefundRequest, LinkedRefund,
    ProcedureRefundInfo, RefundSource, RefundSourceList,
};
use super::error::OverpaymentError;
use super::orchestrator::OverpaymentOrchestrator;

/// REF-050/REF-090-REF-160 — Create an overpayment refund for the given source procedure.
#[tauri::command]
#[specta::specta]
pub async fn create_overpayment(
    request: CreateOverpaymentRequest,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<(), OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        source_procedure_id = %request.source_procedure_id,
        "Processing create_overpayment command"
    );
    orchestrator.create_overpayment(request).await
}

/// REF-046 — Check a refund without recording it: every REF-045 refusal at once.
#[tauri::command]
#[specta::specta]
pub async fn check_overpayment(
    request: CreateOverpaymentRequest,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<(), OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        source_procedure_id = %request.source_procedure_id,
        "Processing check_overpayment command"
    );
    orchestrator.check_overpayment(request).await
}

/// REF-210 — Cancel an overpayment refund (reverse creation cascade).
#[tauri::command]
#[specta::specta]
pub async fn cancel_overpayment(
    request: CancelOverpaymentRequest,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<(), OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        source_procedure_id = %request.source_procedure_id,
        "Processing cancel_overpayment command"
    );
    orchestrator
        .cancel_overpayment(&request.source_procedure_id)
        .await
}

/// REF-200 — Fetch ProcedureRefund by refund_procedure_id.
/// Used by the OverpaymentRefund modal to resolve source_procedure_id before cancel
/// (the modal only holds the refund procedure's own ID).
#[tauri::command]
#[specta::specta]
pub async fn get_procedure_refund_by_refund_procedure(
    refund_procedure_id: String,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<Option<ProcedureRefundInfo>, OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        refund_procedure_id = %refund_procedure_id,
        "Processing get_procedure_refund_by_refund_procedure command"
    );
    orchestrator
        .get_procedure_refund_by_refund_procedure(&refund_procedure_id)
        .await
}

/// REF-020, REF-075 — what a refund of the procedure takes back, and the account
/// the refund form pre-fills.
#[tauri::command]
#[specta::specta]
pub async fn get_refund_source(
    source_procedure_id: String,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<RefundSource, OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        source_procedure_id = %source_procedure_id,
        "Processing get_refund_source command"
    );
    orchestrator.get_refund_source(&source_procedure_id).await
}

/// REF-200 — Fetch ProcedureRefund by source_procedure_id.
/// Used by the OverpaymentRefund modal to resolve source_procedure_id before cancel.
#[tauri::command]
#[specta::specta]
pub async fn get_procedure_refund_by_source(
    source_procedure_id: String,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<Option<ProcedureRefundInfo>, OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        source_procedure_id = %source_procedure_id,
        "Processing get_procedure_refund_by_source command"
    );
    orchestrator
        .get_procedure_refund_by_source(&source_procedure_id)
        .await
}

/// REF-251, REF-252 — the procedures a validated negative line may take back.
#[tauri::command]
#[specta::specta]
pub async fn get_refund_sources(
    refund_procedure_id: String,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<RefundSourceList, OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        refund_procedure_id = %refund_procedure_id,
        "Processing get_refund_sources command"
    );
    orchestrator.get_refund_sources(&refund_procedure_id).await
}

/// REF-253 — link a negative line to the procedure it takes back.
#[tauri::command]
#[specta::specta]
pub async fn link_refund(
    request: LinkRefundRequest,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<(), OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        source_procedure_id = %request.source_procedure_id,
        refund_procedure_id = %request.refund_procedure_id,
        "Processing link_refund command"
    );
    orchestrator.link_refund(request).await
}

/// The linked refund a procedure is the source or the line of, if any (REF-250).
#[tauri::command]
#[specta::specta]
pub async fn get_linked_refund(
    procedure_id: String,
    orchestrator: State<'_, Arc<OverpaymentOrchestrator>>,
) -> Result<Option<LinkedRefund>, OverpaymentError> {
    tracing::info!(
        target: BACKEND,
        procedure_id = %procedure_id,
        "Processing get_linked_refund command"
    );
    orchestrator.get_linked_refund(&procedure_id).await
}
