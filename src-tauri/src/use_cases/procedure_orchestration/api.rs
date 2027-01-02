use crate::context::procedure::{
    ExpectedPaymentMethod, ListedProcedure, PaymentMethod, Procedure, ProcedureError,
    ProcedureStatistics, ProcedureStatus,
};
use crate::shared::logger::BACKEND;
use crate::use_cases::procedure_orchestration::{
    CreateProcedureRequest, DeletionOrchestrator, ProcedureEdit, ProcedureOrchestrationError,
    ProcedureOrchestrationService,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use tauri::State;

// ============ Domain-Relevant Types (Kept) ============

/// What an edit changes of a procedure, as the form sent it (unvalidated): its status and
/// its payment stay as recorded (PRO-250).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct RawProcedure {
    pub id: String,
    pub patient_id: String,
    pub fund_id: Option<String>,
    pub procedure_type_id: String,
    /// As the form sent it (YYYY-MM-DD, or empty): `Procedure::read_form` judges it (PRO-125).
    pub procedure_date: String,
    /// As the form sent it: `None` when its field is empty or cannot be read (PRO-125).
    pub billed_amount: Option<i64>,
    /// PRO-250, PRO-253
    pub expected_payment_method: ExpectedPaymentMethod,
}

impl RawProcedure {
    /// The procedure as edited, every refused field at once (PRO-125). Its status and its
    /// payment are placeholders: `edited_as` keeps the recorded ones.
    pub fn into_procedure(self) -> Result<Procedure, ProcedureError> {
        let (procedure_date, billed_amount) = Procedure::read_form(
            &self.patient_id,
            &self.procedure_type_id,
            &self.procedure_date,
            self.billed_amount,
        )?;
        Procedure::with_id(
            self.id,
            self.patient_id,
            self.fund_id,
            self.procedure_type_id,
            procedure_date,
            billed_amount,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .map(|procedure| procedure.expecting(self.expected_payment_method))
    }
}

/// A procedure to add, as the form sent it (unvalidated).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct RawNewProcedure {
    pub patient_id: String,
    pub fund_id: Option<String>,
    pub procedure_type_id: String,
    /// As the form sent it (YYYY-MM-DD, or empty): `Procedure::read_form` judges it (PRO-125).
    pub procedure_date: String,
    /// As the form sent it: `None` when its field is empty or cannot be read (PRO-125).
    pub billed_amount: Option<i64>,
    /// PRO-221 — a fund when none is given.
    #[serde(default)]
    pub expected_payment_method: ExpectedPaymentMethod,
    /// The user was shown those the patient has on that day, and adds it all the same (PRO-350).
    pub is_confirmed: bool,
}

// ============ Tauri Commands ============

/// Tauri command: Add a new healthcare procedure
#[tauri::command]
pub async fn add_procedure(
    raw: RawNewProcedure,
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<Procedure, ProcedureOrchestrationError> {
    tracing::info!(target: BACKEND, patient_id = %raw.patient_id, "Processing add procedure");

    let (procedure_date, billed_amount) = Procedure::read_form(
        &raw.patient_id,
        &raw.procedure_type_id,
        &raw.procedure_date,
        raw.billed_amount,
    )?;

    service
        .create_procedure(CreateProcedureRequest {
            patient_id: raw.patient_id,
            fund_id: raw.fund_id,
            procedure_type_id: raw.procedure_type_id,
            procedure_date,
            billed_amount,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            expected_payment_method: raw.expected_payment_method,
            is_confirmed: raw.is_confirmed,
        })
        .await
        .inspect(|procedure| {
            tracing::info!(target: BACKEND, procedure_id = ?procedure.id, "Procedure created successfully");
        })
}

/// PRO-170, PRO-310 — every procedure as the list shows it.
#[tauri::command]
pub async fn read_all_procedures(
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<Vec<ListedProcedure>, ProcedureOrchestrationError> {
    tracing::info!(target: BACKEND, "Processing read all procedures request");

    service.list_procedures().await.inspect(|procedures| {
        tracing::info!(
            target: BACKEND,
            count = procedures.len(),
            "Retrieved procedures successfully"
        );
    })
}

/// PRO-060, PRO-342 — the statistics of the procedures the screen shows.
#[tauri::command]
pub async fn get_procedure_statistics(
    ids: Vec<String>,
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<ProcedureStatistics, ProcedureOrchestrationError> {
    service.read_procedure_statistics(ids).await
}

/// PRO-330 to PRO-333 — the unpaid procedures from one `YYYY-MM` month to another.
#[tauri::command]
pub async fn get_unpaid_procedures(
    from_month: String,
    to_month: String,
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<Vec<ListedProcedure>, ProcedureOrchestrationError> {
    service
        .get_unpaid_procedures(&from_month, &to_month)
        .await
        .inspect(|unpaid| {
            tracing::info!(target: BACKEND, count = unpaid.len(), "Unpaid procedures read");
        })
}

/// Tauri command: Update an existing procedure
#[tauri::command]
pub async fn update_procedure(
    raw: RawProcedure,
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<ProcedureEdit, ProcedureOrchestrationError> {
    tracing::info!(target: BACKEND, procedure_id = %raw.id, "Processing update procedure");

    // Convert raw data to validated domain object
    let procedure = raw.into_procedure()?;

    service
        .edit_procedure(procedure)
        .await
        .inspect(|edit| match edit {
            ProcedureEdit::Updated { procedure } => {
                tracing::info!(target: BACKEND, procedure_id = ?procedure.id, "Procedure updated successfully");
            }
            ProcedureEdit::Unchanged => {
                tracing::info!(target: BACKEND, "Procedure unchanged, nothing written");
            }
        })
}

/// PRO-257 — an edit saved with the payment of its procedure, by check or by card.
/// `payment_date` is as the form sent it: every refused field is given at once (PRO-257A), so
/// an edit sent with no date is refused for its date alone when nothing else is.
#[tauri::command]
pub async fn update_and_pay_procedure(
    raw: RawProcedure,
    payment_date: String,
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<(), ProcedureOrchestrationError> {
    let procedure_id = raw.id.clone();
    tracing::info!(target: BACKEND, %procedure_id, "Processing update and pay procedure");

    let (procedure, paid_on) = Procedure::read_payment_date(&payment_date, raw.into_procedure())?;

    service
        .edit_and_pay_procedure(procedure, paid_on)
        .await
        .inspect(|()| {
            tracing::info!(target: BACKEND, %procedure_id, "Procedure updated and paid");
        })
}

/// Tauri command: Delete a procedure
#[tauri::command]
pub async fn delete_procedure(
    id: String,
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<(), ProcedureOrchestrationError> {
    tracing::info!(target: BACKEND, procedure_id = %id, "Processing delete procedure");

    service.delete_procedure(&id).await.inspect(|()| {
        tracing::info!(target: BACKEND, procedure_id = %id, "Procedure deleted successfully");
    })
}

/// Tauri command: Get the `Created` procedures of a fund, a written-off one or one billed at 0
/// included
#[tauri::command]
pub async fn get_created_procedures_by_fund(
    fund_id: String,
    service: State<'_, Arc<ProcedureOrchestrationService>>,
) -> Result<Vec<Procedure>, ProcedureOrchestrationError> {
    tracing::debug!(target: BACKEND, fund_id = %fund_id, "Processing get created procedures by fund");

    service
        .get_created_by_fund(&fund_id)
        .await
        .inspect(|procedures| {
            tracing::info!(
                target: BACKEND,
                fund_id = %fund_id,
                count = procedures.len(),
                "Retrieved created procedures successfully"
            );
        })
}

/// PRO-280 — delete a procedure type; the patients' defaults that name it go.
#[tauri::command]
pub async fn delete_procedure_type(
    id: String,
    orchestrator: State<'_, Arc<DeletionOrchestrator>>,
) -> Result<(), ProcedureOrchestrationError> {
    tracing::info!(target: BACKEND, procedure_type_id = %id, "Processing delete procedure type request");
    orchestrator.delete_procedure_type(&id).await
}

/// PRO-290 — delete a fund; the patients' defaults that name it go.
#[tauri::command]
pub async fn delete_fund(
    id: String,
    orchestrator: State<'_, Arc<DeletionOrchestrator>>,
) -> Result<(), ProcedureOrchestrationError> {
    tracing::info!(target: BACKEND, fund_id = %id, "Processing delete fund request");
    orchestrator.delete_fund(&id).await
}

/// PRO-296 — delete a patient with its duplicate dismissals; a patient that
/// procedures reference is refused.
#[tauri::command]
pub async fn delete_patient(
    id: String,
    orchestrator: State<'_, Arc<DeletionOrchestrator>>,
) -> Result<(), ProcedureOrchestrationError> {
    tracing::info!(target: BACKEND, patient_id = %id, "Processing delete patient request");
    orchestrator.delete_patient(&id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent() -> RawProcedure {
        RawProcedure {
            id: "proc-1".to_string(),
            patient_id: "pat-1".to_string(),
            fund_id: None,
            procedure_type_id: "type-1".to_string(),
            procedure_date: "2026-01-15".to_string(),
            billed_amount: Some(1000),
            expected_payment_method: ExpectedPaymentMethod::BankCard,
        }
    }

    #[test]
    fn pro_125_update_refuses_every_missing_field_at_once() {
        let mut raw = sent();
        raw.patient_id = String::new();
        raw.procedure_date = String::new();
        raw.billed_amount = None;
        let err = raw.into_procedure().unwrap_err();
        assert!(matches!(
            err,
            ProcedureError::ProcedureInvalid { ref reasons }
                if reasons == &vec![
                    crate::context::procedure::ProcedureInvalidReason::PatientIdEmpty,
                    crate::context::procedure::ProcedureInvalidReason::ProcedureDateEmpty,
                    crate::context::procedure::ProcedureInvalidReason::BilledAmountEmpty,
                ]
        ));
    }

    #[test]
    fn pro_250_an_edit_gives_the_expected_payment_method_and_no_payment() {
        let procedure = sent().into_procedure().unwrap();
        assert_eq!(
            procedure.expected_payment_method(),
            ExpectedPaymentMethod::BankCard
        );

        let with_payment = serde_json::json!({
            "id": "proc-1", "patient_id": "pat-1", "fund_id": null,
            "procedure_type_id": "type-1", "procedure_date": "2026-01-15",
            "billed_amount": 1000, "expected_payment_method": "CHECK", "paid_amount": 1000,
        });
        assert!(serde_json::from_value::<RawProcedure>(with_payment).is_err());
    }
}
