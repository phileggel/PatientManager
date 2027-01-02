use std::sync::Arc;

use crate::context::bank::{BankEntryLinkRepository, BankEntryService};
use crate::context::fund::FundRepository;
use crate::context::patient::{LatestProcedure, Patient, PatientRepository, PatientService};
use crate::context::procedure::{
    ExpectedPaymentMethod, ListedProcedure, PaymentMethod, Procedure, ProcedureError,
    ProcedureRefundRepository, ProcedureService as ContextProcedureService, ProcedureStatistics,
    ProcedureStatus, ProcedureTypeRepository,
};
use crate::shared::logger::BACKEND;

use super::direct_payment::PaymentWrite;
use super::error::{ProcedureOrchestrationError, ProcedureOrchestrationTask};
use super::uow::ProcedureTrackingTransactionManager;

/// Orchestration service for healthcare procedures
///
/// Coordinates across multiple bounded contexts (Patient, Fund, ProcedureType, Bank).
/// Handles FK validation and patient tracking side effects.
/// Delegates basic CRUD operations to context/procedure/ProcedureService.
/// Its tracking writes are announced through the patient context's service
/// (#606, B20); it publishes no event itself.
pub struct ProcedureOrchestrationService {
    pub context_procedure_service: Arc<ContextProcedureService>,
    pub patient_repository: Arc<dyn PatientRepository>,
    pub procedure_type_repository: Arc<dyn ProcedureTypeRepository>,
    pub fund_repository: Arc<dyn FundRepository>,
    pub procedure_refund_repository: Arc<dyn ProcedureRefundRepository>,
    pub patient_service: Arc<PatientService>,
    pub bank_entries: Arc<BankEntryService>,
    pub bank_links: Arc<dyn BankEntryLinkRepository>,
    /// #705, PRO-367 — a procedure, its patient's tracking and its own cash payment,
    /// written as one.
    pub tracking: Arc<dyn ProcedureTrackingTransactionManager>,
}

impl ProcedureOrchestrationService {
    /// PRO-170, PRO-310 — every procedure as the list shows it.
    pub async fn list_procedures(
        &self,
    ) -> Result<Vec<ListedProcedure>, ProcedureOrchestrationError> {
        let paid_by_own_cash = self.paid_by_own_cash().await?;
        Ok(self
            .context_procedure_service
            .list_procedures(&paid_by_own_cash)
            .await?)
    }

    /// PRO-060 — the statistics of the procedures `ids` names.
    pub async fn read_procedure_statistics(
        &self,
        ids: Vec<String>,
    ) -> Result<ProcedureStatistics, ProcedureOrchestrationError> {
        Ok(self
            .context_procedure_service
            .read_procedure_statistics(ids)
            .await?)
    }

    /// PRO-330 to PRO-333 — the unpaid procedures of a period.
    pub async fn get_unpaid_procedures(
        &self,
        from_month: &str,
        to_month: &str,
    ) -> Result<Vec<ListedProcedure>, ProcedureOrchestrationError> {
        Ok(self
            .context_procedure_service
            .read_unpaid_procedures(from_month, to_month)
            .await?)
    }
}

pub struct CreateProcedureRequest {
    pub patient_id: String,
    pub fund_id: Option<String>,
    pub procedure_type_id: String,
    pub procedure_date: chrono::NaiveDate,
    pub billed_amount: i64,
    pub payment_method: Option<String>,
    pub confirmed_payment_date: Option<chrono::NaiveDate>,
    pub paid_amount: Option<i64>,
    /// PRO-221 — a fund when the user chose nothing.
    pub expected_payment_method: ExpectedPaymentMethod,
    /// The user confirmed a second procedure on that day (PRO-350).
    pub is_confirmed: bool,
}

impl ProcedureOrchestrationService {
    /// Add a new healthcare procedure with FK validation and patient tracking
    ///
    /// Orchestration responsibilities:
    /// 1. Validates that referenced entities (Patient, ProcedureType, optional Fund) exist
    /// 2. Maps payment_method string to PaymentMethod enum
    /// 3. Refuses a second procedure on one day, unless confirmed (PRO-350)
    /// 4. Records its own cash payment when it is paid in cash (PRO-360)
    /// 5. Has the patient keep it as their latest procedure when it is (PRO-260)
    pub async fn create_procedure(
        &self,
        req: CreateProcedureRequest,
    ) -> Result<Procedure, ProcedureOrchestrationError> {
        tracing::debug!(
            target: BACKEND,
            patient_id = %req.patient_id,
            procedure_type_id = %req.procedure_type_id,
            "Creating new healthcare procedure with FK validation"
        );

        let patient = self.ensure_patient_exists(&req.patient_id).await?;
        self.ensure_procedure_type_exists(&req.procedure_type_id)
            .await?;
        self.ensure_fund_exists(req.fund_id.as_deref()).await?;

        // Map payment method string to enum
        let mapped_payment_method =
            PaymentMethod::from_payment(req.payment_method.as_deref(), req.confirmed_payment_date);

        // Determine initial status based on payment info
        let status = ProcedureStatus::from_payment(
            req.billed_amount,
            req.paid_amount,
            req.confirmed_payment_date,
            req.payment_method.as_deref(),
            req.fund_id.as_deref(),
        );

        let procedure = Procedure::new(
            req.patient_id.clone(),
            req.fund_id.clone(),
            req.procedure_type_id.clone(),
            req.procedure_date,
            req.billed_amount,
            mapped_payment_method,
            None,
            req.confirmed_payment_date,
            req.paid_amount,
            status,
        )?
        .expecting(req.expected_payment_method);
        if !req.is_confirmed {
            self.context_procedure_service
                .ensure_first_of_its_day(&procedure)
                .await?;
        }

        let (procedure, cash_payment) = procedure.paid_in_expected_cash()?;
        let payment = self.plan_payment(cash_payment, &procedure, None).await?;
        let is_payment_written = payment.is_some();

        // The patient's latest procedure moves with it (cross-context side effect, PRO-260)
        let mut updated = patient;
        let tracked_patient = updated
            .record_procedure(as_latest(&procedure))
            .then_some(updated);

        // #705, PRO-367 — the procedure, its payment and its patient's tracking are written as
        // one (ADR-003).
        let to_insert = procedure.clone();
        let to_track = tracked_patient.clone();
        self.tracking
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    uow.insert_procedure(&to_insert).await?;
                    if let Some(payment) = payment {
                        payment.apply(uow, &to_insert.id).await?;
                    }
                    if let Some(patient) = to_track {
                        uow.update_patient(&patient).await?;
                    }
                    Ok(())
                })
            }))
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "create_procedure: unit of work failed");
                ProcedureOrchestrationTask::DatabaseError
            })?;

        self.context_procedure_service.notify_procedures_updated();
        self.notify_payment(is_payment_written);
        if tracked_patient.is_some() {
            // #606 — the tracking fields changed: the patient cache must follow (PRO-260).
            self.patient_service.notify_patients_updated();
            tracing::debug!(
                target: BACKEND,
                patient_id = %req.patient_id,
                "Patient tracking fields updated"
            );
        }

        Ok(procedure)
    }

    /// The patient must exist (PRO-210, PRO-251). Returns it.
    pub(super) async fn ensure_patient_exists(
        &self,
        patient_id: &str,
    ) -> Result<Patient, ProcedureOrchestrationError> {
        Ok(self
            .patient_repository
            .read_patient(patient_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "read_patient failed");
                ProcedureOrchestrationTask::DatabaseError
            })?
            .ok_or_else(|| ProcedureOrchestrationTask::PatientNotFound {
                patient_id: patient_id.to_string(),
            })?)
    }

    /// The procedure type must exist (PRO-210, PRO-251).
    pub(super) async fn ensure_procedure_type_exists(
        &self,
        procedure_type_id: &str,
    ) -> Result<(), ProcedureOrchestrationError> {
        self.procedure_type_repository
            .read_procedure_type(procedure_type_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "read_procedure_type failed");
                ProcedureOrchestrationTask::DatabaseError
            })?
            .ok_or_else(|| ProcedureError::ProcedureTypeNotFound {
                procedure_type_id: procedure_type_id.to_string(),
            })?;
        Ok(())
    }

    /// The fund, when one is given, must exist (PRO-210, PRO-251).
    pub(super) async fn ensure_fund_exists(
        &self,
        fund_id: Option<&str>,
    ) -> Result<(), ProcedureOrchestrationError> {
        if let Some(id) = fund_id {
            self.fund_repository
                .read_fund(id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "read_fund failed");
                    ProcedureOrchestrationTask::DatabaseError
                })?
                .ok_or_else(|| ProcedureOrchestrationTask::FundNotFound {
                    fund_id: id.to_string(),
                })?;
        }
        Ok(())
    }

    /// Delete a healthcare procedure with patient tracking cleanup
    ///
    /// Orchestration responsibilities:
    /// 1. Rejects deletion of a procedure a payment status or record holds (PRO-030A–C),
    ///    its own cash payment aside, deleted with it (PRO-366)
    /// 2. Recomputes, or clears, the patient's tracking fields (PRO-270), written with
    ///    the delete (PRO-270A)
    pub async fn delete_procedure(&self, id: &str) -> Result<(), ProcedureOrchestrationError> {
        tracing::debug!(target: BACKEND, procedure_id = %id, "Deleting healthcare procedure");

        // Guard: reject deletion for procedures linked to a payment (PRO-030A)
        let procedure = self
            .context_procedure_service
            .read_procedure(id)
            .await?
            .ok_or_else(|| ProcedureError::ProcedureNotFound {
                procedure_id: id.to_string(),
            })?;

        let payment_id = self.own_cash_payment_id(id).await?;
        let deletable = procedure.ensure_deletable(payment_id.is_some());
        deletable.inspect_err(|_| {
            tracing::warn!(
                target: BACKEND,
                procedure_id = %id,
                status = ?procedure.payment_status,
                "Delete blocked: procedure is linked to a payment"
            );
        })?;

        // Recalculate patient tracking without it (cross-context side effect, R20)
        let remaining: Vec<Procedure> = self
            .context_procedure_service
            .read_procedures_by_patient_id(&procedure.patient_id)
            .await?
            .into_iter()
            .filter(|p| p.id != procedure.id)
            .collect();

        let tracked_patient = self
            .patient_repository
            .read_patient(&procedure.patient_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "delete_procedure: read_patient failed");
                ProcedureOrchestrationTask::DatabaseError
            })?
            .map(|mut patient| {
                patient.recompute_latest_procedure(remaining.iter().map(as_latest));
                patient
            });

        // #705, PRO-367 — the delete, its payment's and the patient's tracking are written as
        // one (ADR-003).
        // PRO-030 — a payment record still referring to it refuses the delete as
        // its status would.
        let procedure_id = id.to_string();
        let to_track = tracked_patient.clone();
        let payment = payment_id.map(PaymentWrite::Delete);
        let is_payment_written = payment.is_some();
        self.tracking
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    if let Some(payment) = payment {
                        payment.apply(uow, &procedure_id).await?;
                    }
                    if !uow.delete_procedure(&procedure_id).await? {
                        // Gone since the read above, or still referred to.
                        if !uow.procedure_exists(&procedure_id).await? {
                            return Err(ProcedureError::ProcedureNotFound { procedure_id }.into());
                        }
                        tracing::warn!(target: BACKEND, procedure_id = %procedure_id, "Delete blocked: a payment record refers to the procedure");
                        return Err(ProcedureError::ProcedureDeleteBlocked.into());
                    }
                    if let Some(patient) = to_track {
                        uow.update_patient(&patient).await?;
                    }
                    Ok(())
                })
            }))
            .await
            .map_err(|e| -> ProcedureOrchestrationError {
                match e.downcast::<ProcedureOrchestrationTask>() {
                    Ok(refusal) => refusal.into(),
                    Err(e) => match e.downcast::<ProcedureError>() {
                        Ok(not_found) => not_found.into(),
                        Err(e) => {
                            tracing::error!(target: BACKEND, err = ?e, "delete_procedure: unit of work failed");
                            ProcedureOrchestrationTask::DatabaseError.into()
                        }
                    },
                }
            })?;

        tracing::debug!(target: BACKEND, procedure_id = %id, "Procedure deleted successfully");
        self.context_procedure_service.notify_procedures_updated();
        self.notify_payment(is_payment_written);
        if tracked_patient.is_some() {
            // #606 — the tracking fields changed: the patient cache must follow (PRO-270).
            self.patient_service.notify_patients_updated();
        }

        Ok(())
    }

    /// Get the `Created` procedures a fund is to pay (delegates to context service)
    pub async fn get_created_by_fund(
        &self,
        fund_id: &str,
    ) -> Result<Vec<Procedure>, ProcedureOrchestrationError> {
        Ok(self
            .context_procedure_service
            .find_created_by_fund(fund_id)
            .await?)
    }
}

/// What the patient's defaults keep of this procedure.
pub(super) fn as_latest(procedure: &Procedure) -> LatestProcedure {
    LatestProcedure::new(
        procedure.procedure_date,
        procedure.procedure_type_id.clone(),
        procedure.fund_id.clone(),
        procedure.billed_amount,
    )
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
