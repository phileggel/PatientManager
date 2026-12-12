use serde::Serialize;
use specta::Type;
use std::sync::Arc;

use crate::context::fund::FundRepository;
use crate::context::patient::{Patient, PatientRepository, PatientService};
use crate::context::procedure::{
    PaymentMethod, Procedure, ProcedureCandidate, ProcedureError, ProcedureRefundRepository,
    ProcedureService as ContextProcedureService, ProcedureStatus, ProcedureTypeRepository,
    UnpaidProcedure,
};
use crate::shared::logger::BACKEND;

use super::error::{ProcedureOrchestrationError, ProcedureOrchestrationTask};
use super::uow::ProcedureTrackingTransactionManager;

/// Orchestration service for healthcare procedures
///
/// Coordinates across multiple bounded contexts (Patient, Fund, ProcedureType).
/// Handles FK validation and patient tracking side effects.
/// Delegates basic CRUD operations to context/procedure/ProcedureService.
/// Its tracking writes are announced through the patient context's service
/// (#606, B20); it publishes no event itself.
pub struct ProcedureOrchestrationService {
    context_procedure_service: Arc<ContextProcedureService>,
    patient_repository: Arc<dyn PatientRepository>,
    procedure_type_repository: Arc<dyn ProcedureTypeRepository>,
    fund_repository: Arc<dyn FundRepository>,
    procedure_refund_repository: Arc<dyn ProcedureRefundRepository>,
    patient_service: Arc<PatientService>,
    /// #705 — a procedure and its patient's tracking, written as one.
    tracking: Arc<dyn ProcedureTrackingTransactionManager>,
}

impl ProcedureOrchestrationService {
    /// Create a new procedure orchestration service
    pub fn new(
        context_procedure_service: Arc<ContextProcedureService>,
        patient_repository: Arc<dyn PatientRepository>,
        procedure_type_repository: Arc<dyn ProcedureTypeRepository>,
        fund_repository: Arc<dyn FundRepository>,
        procedure_refund_repository: Arc<dyn ProcedureRefundRepository>,
        patient_service: Arc<PatientService>,
        tracking: Arc<dyn ProcedureTrackingTransactionManager>,
    ) -> Self {
        ProcedureOrchestrationService {
            context_procedure_service,
            patient_repository,
            procedure_type_repository,
            fund_repository,
            procedure_refund_repository,
            patient_service,
            tracking,
        }
    }

    /// Get a single healthcare procedure by ID (delegates to context service)
    pub async fn read_procedure(
        &self,
        id: &str,
    ) -> Result<Option<Procedure>, ProcedureOrchestrationError> {
        Ok(self.context_procedure_service.read_procedure(id).await?)
    }

    /// Get multiple healthcare procedures by their IDs (delegates to context service)
    pub async fn read_procedures_by_ids(
        &self,
        ids: Vec<String>,
    ) -> Result<Vec<Procedure>, ProcedureOrchestrationError> {
        tracing::debug!(target: BACKEND, count = ids.len(), "Fetching procedures by IDs");
        Ok(self
            .context_procedure_service
            .read_procedures_by_ids(ids)
            .await?)
    }

    /// Get all healthcare procedures (delegates to context service)
    pub async fn get_all_procedures(&self) -> Result<Vec<Procedure>, ProcedureOrchestrationError> {
        Ok(self.context_procedure_service.read_all_procedures().await?)
    }

    /// PRO-330 to PRO-333 — the unpaid procedures of a period.
    pub async fn get_unpaid_procedures(
        &self,
        from_month: &str,
        to_month: &str,
    ) -> Result<Vec<UnpaidProcedure>, ProcedureOrchestrationError> {
        Ok(self
            .context_procedure_service
            .read_unpaid_procedures(from_month, to_month)
            .await?)
    }
}

/// What an edit from the form did (PRO-255).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "outcome")]
pub enum ProcedureEdit {
    /// The procedure was written.
    Updated { procedure: Procedure },
    /// The procedure sent equals the stored one: nothing written.
    Unchanged,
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
}

impl ProcedureOrchestrationService {
    /// Add a new healthcare procedure with FK validation and patient tracking
    ///
    /// Orchestration responsibilities:
    /// 1. Validates that referenced entities (Patient, ProcedureType, optional Fund) exist
    /// 2. Updates patient tracking fields if the procedure date is newer than latest_date
    /// 3. Maps payment_method string to PaymentMethod enum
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
        let mapped_payment_method = Self::determine_payment_method(
            req.payment_method.as_deref(),
            req.confirmed_payment_date,
        );

        // Determine initial status based on payment info
        let status = Self::determine_procedure_status(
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
        )?;

        // Update patient tracking if date is newer (cross-context side effect)
        let should_update_tracking = patient
            .latest_date
            .as_ref()
            .map(|latest| &procedure.procedure_date > latest)
            .unwrap_or(true); // If no latest_date, this is the first procedure
        let tracked_patient = should_update_tracking.then(|| {
            let mut updated = patient.clone();
            updated.latest_date = Some(procedure.procedure_date);
            updated.latest_procedure_type = Some(req.procedure_type_id.clone());
            updated.latest_procedure_amount = Some(req.billed_amount);
            updated.latest_fund = req.fund_id.clone();
            updated
        });

        // #705 — the procedure and its patient's tracking are written as one (ADR-003).
        let to_insert = procedure.clone();
        let to_track = tracked_patient.clone();
        self.tracking
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    uow.insert_procedure(&to_insert).await?;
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
    async fn ensure_patient_exists(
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
    async fn ensure_procedure_type_exists(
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
    async fn ensure_fund_exists(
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

    /// Edit a procedure from the form, refusals in PRO-256's order: an unknown
    /// procedure (PRO-252), then a changed patient, type or fund that does not
    /// exist (PRO-251; a kept one stays valid); then a procedure identical to
    /// the stored one is answered `Unchanged`, nothing written (PRO-255); any
    /// other is updated as `update_procedure` does.
    pub async fn edit_procedure(
        &self,
        procedure: Procedure,
    ) -> Result<ProcedureEdit, ProcedureOrchestrationError> {
        let stored = self
            .context_procedure_service
            .read_procedure(&procedure.id)
            .await?;
        let Some(stored) = stored else {
            return Err(ProcedureError::ProcedureNotFound {
                procedure_id: procedure.id,
            }
            .into());
        };
        if procedure.patient_id != stored.patient_id {
            self.ensure_patient_exists(&procedure.patient_id).await?;
        }
        if procedure.procedure_type_id != stored.procedure_type_id {
            self.ensure_procedure_type_exists(&procedure.procedure_type_id)
                .await?;
        }
        if procedure.fund_id != stored.fund_id {
            self.ensure_fund_exists(procedure.fund_id.as_deref())
                .await?;
        }
        // PRO-342B, PRO-343 — the edit keeps the stored write-off while it holds.
        let procedure = procedure.carry_write_off_of(&stored);
        if stored == procedure {
            return Ok(ProcedureEdit::Unchanged);
        }
        let procedure = self.update_procedure(procedure).await?;
        Ok(ProcedureEdit::Updated { procedure })
    }

    /// Update a procedure (delegates to context service).
    ///
    /// REF-170: If the updated procedure has `Overpaid` status, propagates any
    /// `procedure_type_id` change to the linked `OverpaymentRefund` procedure atomically.
    pub async fn update_procedure(
        &self,
        procedure: Procedure,
    ) -> Result<Procedure, ProcedureOrchestrationError> {
        let updated = self
            .context_procedure_service
            .update_procedure(procedure.clone())
            .await?;

        // REF-170: propagate procedure_type_id to the linked refund procedure
        if updated.payment_status == ProcedureStatus::Overpaid {
            if let Some(refund_record) = self
                .procedure_refund_repository
                .find_by_source_procedure_id(&updated.id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "update_procedure: find refund record failed");
                    ProcedureOrchestrationTask::DatabaseError
                })?
            {
                if let Some(refund_proc) = self
                    .context_procedure_service
                    .read_procedure(&refund_record.refund_procedure_id)
                    .await?
                {
                    if refund_proc.procedure_type_id != updated.procedure_type_id {
                        let updated_refund = Procedure::restore(
                            refund_proc.id,
                            refund_proc.patient_id,
                            refund_proc.fund_id,
                            updated.procedure_type_id.clone(),
                            refund_proc.procedure_date,
                            refund_proc.billed_amount,
                            refund_proc.payment_method,
                            refund_proc.fund_reconciliation_date,
                            refund_proc.confirmed_payment_date,
                            refund_proc.paid_amount,
                            refund_proc.payment_status,
                        );
                        self.context_procedure_service
                            .update_procedure(updated_refund)
                            .await?;
                        tracing::info!(
                            target: BACKEND,
                            source_procedure_id = %updated.id,
                            refund_procedure_id = %refund_record.refund_procedure_id,
                            new_procedure_type_id = %updated.procedure_type_id,
                            "REF-170: propagated procedure_type_id to refund procedure"
                        );
                    }
                }
            }
        }

        Ok(updated)
    }

    /// Delete a healthcare procedure with patient tracking cleanup
    ///
    /// Orchestration responsibilities:
    /// 1. Rejects deletion of a procedure a payment status or record holds (PRO-030A–C)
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

        if procedure.payment_status.is_blocking() {
            tracing::warn!(
                target: BACKEND,
                procedure_id = %id,
                status = ?procedure.payment_status,
                "Delete blocked: procedure is linked to a payment"
            );
            return Err(ProcedureOrchestrationTask::ProcedureDeleteBlocked.into());
        }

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
            .map(|patient| {
                let mut updated = patient;
                if remaining.is_empty() {
                    updated.latest_date = None;
                    updated.latest_procedure_type = None;
                    updated.latest_fund = None;
                    updated.latest_procedure_amount = None;
                } else if let Some(new_latest) = remaining
                    .iter()
                    .max_by(|a, b| a.procedure_date.cmp(&b.procedure_date))
                {
                    updated.latest_date = Some(new_latest.procedure_date);
                    updated.latest_procedure_type = Some(new_latest.procedure_type_id.clone());
                    updated.latest_fund = new_latest.fund_id.clone();
                    updated.latest_procedure_amount = Some(new_latest.billed_amount);
                }
                updated
            });

        // #705 — the delete and the patient's tracking are written as one (ADR-003).
        // PRO-030 — a payment record still referring to it refuses the delete as
        // its status would.
        let procedure_id = id.to_string();
        let to_track = tracked_patient.clone();
        self.tracking
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    if !uow.delete_procedure(&procedure_id).await? {
                        // Gone since the read above, or still referred to.
                        if !uow.procedure_exists(&procedure_id).await? {
                            return Err(ProcedureError::ProcedureNotFound { procedure_id }.into());
                        }
                        tracing::warn!(target: BACKEND, procedure_id = %procedure_id, "Delete blocked: a payment record refers to the procedure");
                        return Err(ProcedureOrchestrationTask::ProcedureDeleteBlocked.into());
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
        if tracked_patient.is_some() {
            // #606 — the tracking fields changed: the patient cache must follow (PRO-270).
            self.patient_service.notify_patients_updated();
        }

        Ok(())
    }

    /// The procedures a batch of candidates becomes, each with its status and payment
    /// method. An invalid candidate is left out. Nothing is written: a unit of work does.
    pub fn prepare_batch(candidates: Vec<ProcedureCandidate>) -> Vec<Procedure> {
        let mut procedures = Vec::new();

        for candidate in candidates {
            // Map payment method string to enum based on confirmed_payment_date
            let payment_method = Self::determine_payment_method(
                candidate.payment_method.as_deref(),
                candidate.confirmed_payment_date,
            );

            // Determine status based on payment completeness
            let status = Self::determine_procedure_status(
                candidate.billed_amount,
                candidate.paid_amount,
                candidate.confirmed_payment_date,
                candidate.payment_method.as_deref(),
                candidate.fund_id.as_deref(),
            );

            // Create domain object (generates ID and validates)
            match Procedure::new(
                candidate.patient_id,
                candidate.fund_id,
                candidate.procedure_type_id,
                candidate.procedure_date,
                candidate.billed_amount,
                payment_method,
                None,
                candidate.confirmed_payment_date,
                candidate.paid_amount,
                status,
            ) {
                Ok(procedure) => procedures.push(procedure),
                Err(e) => {
                    tracing::warn!(target: BACKEND, error = %e, "Skipping invalid procedure candidate in batch");
                }
            }
        }

        procedures
    }

    /// The patients whose tracking fields (latest_date, latest_procedure_type, ...) a batch
    /// of procedures moves, as they should be stored. `new_patients` are about to be written
    /// in the same unit of work, so they are not read from the database.
    pub async fn patient_tracking_updates(
        &self,
        procedures: &[Procedure],
        new_patients: &[Patient],
    ) -> Result<Vec<Patient>, ProcedureOrchestrationError> {
        // Same logic as create_procedure but batched: find the most recent procedure per patient
        let mut latest_per_patient: std::collections::HashMap<&str, &Procedure> =
            std::collections::HashMap::new();
        for procedure in procedures {
            let entry = latest_per_patient
                .entry(procedure.patient_id.as_str())
                .or_insert(procedure);
            if procedure.procedure_date > entry.procedure_date {
                *entry = procedure;
            }
        }

        let mut updates = Vec::new();
        for (patient_id, latest) in latest_per_patient {
            let patient = match new_patients.iter().find(|p| p.id == patient_id) {
                Some(new_patient) => Some(new_patient.clone()),
                None => self
                    .patient_repository
                    .read_patient(patient_id)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, err = ?e, "patient_tracking_updates: read_patient failed");
                        ProcedureOrchestrationTask::DatabaseError
                    })?,
            };
            let Some(mut patient) = patient else {
                continue;
            };

            let should_update = patient
                .latest_date
                .as_ref()
                .map(|existing_latest| latest.procedure_date > *existing_latest)
                .unwrap_or(true);

            if should_update {
                patient.latest_date = Some(latest.procedure_date);
                patient.latest_procedure_type = Some(latest.procedure_type_id.clone());
                patient.latest_procedure_amount = Some(latest.billed_amount);
                patient.latest_fund = latest.fund_id.clone();
                updates.push(patient);
            }
        }

        Ok(updates)
    }

    /// Get unpaid procedures by fund (delegates to context service)
    pub async fn get_unpaid_by_fund(
        &self,
        fund_id: &str,
    ) -> Result<Vec<Procedure>, ProcedureOrchestrationError> {
        Ok(self
            .context_procedure_service
            .find_unpaid_by_fund(fund_id)
            .await?)
    }

    /// Determine procedure status based on payment completeness and metadata.
    ///
    /// Import-specific statuses (non-blocking re-import):
    /// - ImportDirectlyPaid: payment confirmed (date + amount) AND (method is ES/CH OR no fund)
    /// - ImportFundPaid: payment confirmed AND method is not ES/CH AND fund is present
    fn determine_procedure_status(
        billed_amount: i64,
        paid_amount: Option<i64>,
        confirmed_payment_date: Option<chrono::NaiveDate>,
        payment_method: Option<&str>,
        fund_id: Option<&str>,
    ) -> ProcedureStatus {
        let is_paid = (confirmed_payment_date.is_some() && paid_amount.unwrap_or(0) > 0)
            || Self::is_fully_paid(billed_amount, paid_amount);

        if !is_paid {
            // NEVER return None here, Created is the minimum state for a valid procedure
            return ProcedureStatus::Created;
        }

        let is_direct_method = matches!(payment_method, Some("ES") | Some("CH"));
        if is_direct_method || fund_id.is_none() {
            ProcedureStatus::ImportDirectlyPaid
        } else {
            ProcedureStatus::ImportFundPaid
        }
    }

    /// Check if a procedure is fully paid (amount >= required).
    /// A required amount of `0` is treated as "no amount expected" and never
    /// triggers the paid classification — pairing it with `paid_amount = Some(0)`
    /// would otherwise misclassify a procedure with no billed value as paid.
    fn is_fully_paid(required: i64, paid: Option<i64>) -> bool {
        required > 0 && paid.is_some_and(|p| p >= required)
    }

    /// Determine payment method from Excel import data
    ///
    /// Rules:
    /// - If confirmed_payment_date is empty → None (no payment info)
    /// - If confirmed_payment_date exists:
    ///   - If payment_method is "ES" → Cash
    ///   - If payment_method is "CH" → Check
    ///   - Otherwise → BankEntry (inferred from presence of date)
    fn determine_payment_method(
        payment_method: Option<&str>,
        confirmed_payment_date: Option<chrono::NaiveDate>,
    ) -> PaymentMethod {
        // If no confirmed payment date, payment method is None
        if confirmed_payment_date.is_none() {
            return PaymentMethod::None;
        }

        // If confirmed payment date exists, map the explicit payment method
        match payment_method {
            Some("ES") => PaymentMethod::Cash,
            Some("CH") => PaymentMethod::Check,
            _ => PaymentMethod::BankTransfer, // Infer from date
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::fund::MockFundRepository;
    use crate::context::patient::{MockPatientRepository, Patient};
    use crate::context::procedure::{
        MockProcedureRefundRepository, MockProcedureRepository, MockProcedureTypeRepository,
        Procedure, ProcedureRefund, ProcedureService as ContextProcedureService, ProcedureStatus,
        ProcedureType,
    };
    use crate::shared::event_bus::{EventBus, PatientUpdated};
    use chrono::NaiveDate;
    use std::sync::{Arc, Mutex};

    use crate::use_cases::procedure_orchestration::uow::{
        ProcedureTrackingOperation, ProcedureTrackingUnitOfWork,
    };

    /// #705 — the tracking unit of work replayed on the test's repositories, with no
    /// transaction: each mock still asserts its write. Atomicity itself is proven on
    /// SQLite (`sqlx_uow.rs`, `tracking`).
    struct RepositoryTracking {
        procedures: Arc<ContextProcedureService>,
        patients: Arc<dyn PatientRepository>,
    }

    #[async_trait::async_trait]
    impl ProcedureTrackingUnitOfWork for RepositoryTracking {
        async fn insert_procedure(&mut self, p: &Procedure) -> anyhow::Result<()> {
            self.procedures
                .create_procedure(
                    p.patient_id.clone(),
                    p.fund_id.clone(),
                    p.procedure_type_id.clone(),
                    p.procedure_date,
                    p.billed_amount,
                    p.payment_method,
                    p.fund_reconciliation_date,
                    p.confirmed_payment_date,
                    p.paid_amount,
                    p.payment_status,
                )
                .await?;
            Ok(())
        }

        async fn delete_procedure(&mut self, procedure_id: &str) -> anyhow::Result<bool> {
            Ok(self.procedures.delete_procedure(procedure_id).await?)
        }

        async fn procedure_exists(&mut self, procedure_id: &str) -> anyhow::Result<bool> {
            Ok(self
                .procedures
                .read_procedure(procedure_id)
                .await?
                .is_some())
        }

        async fn update_patient(&mut self, patient: &Patient) -> anyhow::Result<()> {
            self.patients
                .update_patient(patient.clone())
                .await
                .map(|_| ())
        }
    }

    struct RepositoryTrackingManager {
        procedures: Arc<ContextProcedureService>,
        patients: Arc<dyn PatientRepository>,
    }

    #[async_trait::async_trait]
    impl ProcedureTrackingTransactionManager for RepositoryTrackingManager {
        async fn run(&self, operation: ProcedureTrackingOperation) -> anyhow::Result<()> {
            let mut uow = RepositoryTracking {
                procedures: self.procedures.clone(),
                patients: self.patients.clone(),
            };
            operation(&mut uow).await
        }
    }

    /// The service as the tests build it, its tracking replayed on their repositories.
    fn with_repository_tracking(
        procedures: Arc<ContextProcedureService>,
        patients: Arc<dyn PatientRepository>,
        procedure_types: Arc<dyn ProcedureTypeRepository>,
        funds: Arc<dyn FundRepository>,
        refunds: Arc<dyn ProcedureRefundRepository>,
        patient_service: Arc<PatientService>,
    ) -> ProcedureOrchestrationService {
        let tracking = Arc::new(RepositoryTrackingManager {
            procedures: procedures.clone(),
            patients: patients.clone(),
        });
        ProcedureOrchestrationService::new(
            procedures,
            patients,
            procedure_types,
            funds,
            refunds,
            patient_service,
            tracking,
        )
    }

    /// Refund-repo mock with all methods returning their no-op default
    /// (no refund record present, no-op writes). Used when the test exercises
    /// a code path that doesn't depend on the refund repo's state.
    fn refund_repo_noop() -> MockProcedureRefundRepository {
        let mut mock = MockProcedureRefundRepository::new();
        mock.expect_create_procedure_refund().returning(|_| Ok(()));
        mock.expect_find_by_source_procedure_id()
            .returning(|_| Ok(None));
        mock.expect_find_by_refund_procedure_id()
            .returning(|_| Ok(None));
        mock.expect_delete_procedure_refund().returning(|_| Ok(()));
        mock
    }

    /// Build a MockProcedureRepository that stubs all methods as unimplemented
    /// except update_procedure (pass-through).
    fn mock_proc_repo_passthrough() -> MockProcedureRepository {
        let mut mock = MockProcedureRepository::new();
        mock.expect_create_procedure()
            .returning(|_, _, _, _, _, _, _, _, _, _| {
                panic!("create_procedure not expected in this test")
            });
        mock.expect_read_all_procedures().returning(|| Ok(vec![]));
        mock.expect_read_procedure()
            .returning(|_| panic!("read_procedure not expected in this test"));
        mock.expect_read_procedures_by_ids()
            .returning(|_| panic!("read_procedures_by_ids not expected in this test"));
        mock.expect_read_procedures_by_patient_id()
            .returning(|_| panic!("read_procedures_by_patient_id not expected in this test"));
        mock.expect_update_procedure().returning(Ok);
        mock.expect_delete_procedure()
            .returning(|_| panic!("delete_procedure not expected in this test"));
        mock.expect_find_procedures_by_ssn_and_date_range()
            .returning(|_, _, _| panic!("not expected"));
        mock.expect_find_procedures_by_ssns_and_date_range_with_ssn()
            .returning(|_, _, _| panic!("not expected"));
        mock.expect_find_procedure_exact()
            .returning(|_, _, _, _| panic!("not expected"));
        mock.expect_update_batch()
            .returning(|_| panic!("not expected"));
        mock.expect_find_unpaid_by_fund()
            .returning(|_| panic!("not expected"));
        mock.expect_has_blocking_procedures_in_month()
            .returning(|_| panic!("not expected"));
        mock.expect_find_unreconciled_by_date_range()
            .returning(|_, _| panic!("not expected"));
        mock.expect_find_created_in_date_range()
            .returning(|_, _| panic!("not expected"));
        mock.expect_find_created_by_fund_before_date()
            .returning(|_, _| panic!("not expected"));
        mock
    }

    /// Build a patient mock that returns `patient` from read_patient / read_all_patients
    /// and captures any update into `updated_capture`.
    fn mock_patient_repo(
        patient: Option<Patient>,
        updated_capture: Arc<Mutex<Option<Patient>>>,
    ) -> MockPatientRepository {
        let patient_for_read = patient.clone();
        let patient_for_all = patient.clone();
        let cap = updated_capture;
        let mut mock = MockPatientRepository::new();
        mock.expect_read_patient()
            .returning(move |_| Ok(patient_for_read.clone()));
        mock.expect_read_all_patients()
            .returning(move || Ok(patient_for_all.clone().map(|p| vec![p]).unwrap_or_default()));
        mock.expect_update_patient().returning(move |p| {
            *cap.lock().unwrap() = Some(p.clone());
            Ok(p)
        });
        mock.expect_create_patient()
            .returning(|_| panic!("not expected"));
        mock.expect_find_patient_by_ssn()
            .returning(|_| panic!("not expected"));
        mock
    }

    /// Build a ProcedureTypeRepository mock that always returns a found type
    fn mock_type_repo_with_type() -> MockProcedureTypeRepository {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|id| {
            Ok(Some(ProcedureType::restore(
                id.to_string(),
                "Test Type".to_string(),
                10000,
                None,
            )))
        });
        mock.expect_read_all_procedure_types()
            .returning(|| Ok(vec![]));
        mock
    }

    /// Build a ProcedureTypeRepository mock that always returns None (not found)
    fn mock_type_repo_not_found() -> MockProcedureTypeRepository {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|_| Ok(None));
        mock.expect_read_all_procedure_types()
            .returning(|| Ok(vec![]));
        mock
    }

    /// Build a ProcedureTypeRepository stub (read_procedure_type never called)
    fn mock_type_repo_stub() -> MockProcedureTypeRepository {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_all_procedure_types()
            .returning(|| Ok(vec![]));
        mock
    }

    /// Build a FundRepository mock that returns None on read_fund
    fn mock_fund_repo_not_found() -> MockFundRepository {
        let mut mock = MockFundRepository::new();
        mock.expect_read_fund().returning(|_| Ok(None));
        mock.expect_read_all_funds().returning(|| Ok(vec![]));
        mock
    }

    /// Build a FundRepository stub (read_fund never called)
    fn mock_fund_repo_stub() -> MockFundRepository {
        let mut mock = MockFundRepository::new();
        mock.expect_read_all_funds().returning(|| Ok(vec![]));
        mock
    }

    /// Build a ProcedureRepository mock that creates a procedure with id "new-proc-id"
    fn mock_proc_repo_creating() -> MockProcedureRepository {
        let mut mock = MockProcedureRepository::new();
        mock.expect_create_procedure().returning(
            |patient_id,
             fund_id,
             procedure_type_id,
             procedure_date,
             billed_amount,
             payment_method,
             fund_reconciliation_date,
             confirmed_payment_date,
             paid_amount,
             payment_status| {
                Procedure::with_id(
                    "new-proc-id".to_string(),
                    patient_id,
                    fund_id,
                    procedure_type_id,
                    procedure_date,
                    billed_amount,
                    payment_method,
                    fund_reconciliation_date,
                    confirmed_payment_date,
                    paid_amount,
                    payment_status,
                )
                .map_err(|e| anyhow::anyhow!("{}", e))
            },
        );
        mock.expect_read_all_procedures().returning(|| Ok(vec![]));
        mock.expect_update_procedure().returning(Ok);
        mock
    }

    /// Build a ProcedureRepository mock that returns `procedure` from read_procedure,
    /// returns empty vec from read_procedures_by_patient_id.
    fn mock_proc_repo_with_procedure(procedure: Procedure) -> MockProcedureRepository {
        let proc_for_read = procedure.clone();
        let proc_for_all = procedure;
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_procedure()
            .returning(move |_| Ok(Some(proc_for_read.clone())));
        mock.expect_read_all_procedures()
            .returning(move || Ok(vec![proc_for_all.clone()]));
        mock.expect_read_procedures_by_patient_id()
            .returning(|_| Ok(vec![]));
        mock.expect_update_procedure().returning(Ok);
        mock.expect_delete_procedure().returning(|_| Ok(true));
        mock
    }

    /// Build a ProcedureRepository mock for the WithRemainingAfterDelete pattern:
    /// - read_procedure returns `to_delete`
    /// - read_procedures_by_patient_id returns `remaining` filtered by patient_id
    /// - delete_procedure and update_procedure are pass-throughs
    fn mock_proc_repo_with_remaining(
        to_delete: Procedure,
        remaining: Vec<Procedure>,
    ) -> MockProcedureRepository {
        let proc_for_read = to_delete;
        let remaining_for_filter = remaining;
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_procedure()
            .returning(move |_| Ok(Some(proc_for_read.clone())));
        mock.expect_read_procedures_by_patient_id()
            .returning(move |patient_id| {
                Ok(remaining_for_filter
                    .iter()
                    .filter(|p| p.patient_id == patient_id)
                    .cloned()
                    .collect())
            });
        mock.expect_update_procedure().returning(Ok);
        mock.expect_delete_procedure().returning(|_| Ok(true));
        mock.expect_read_all_procedures().returning(|| Ok(vec![]));
        mock
    }

    fn make_procedure_with_status(status: ProcedureStatus) -> Procedure {
        Procedure::with_id(
            "proc-id-1".to_string(),
            "patient-id-1".to_string(),
            None,
            "type-id-1".to_string(),
            chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            100000,
            PaymentMethod::None,
            None,
            None,
            None,
            status,
        )
        .expect("valid procedure")
    }

    fn make_orchestrator_with_procedure(procedure: Procedure) -> ProcedureOrchestrationService {
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_procedure(procedure)),
            event_bus,
        ));
        let updated_capture = Arc::new(Mutex::new(None));
        let patient_repo = Arc::new(mock_patient_repo(None, updated_capture));
        with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        )
    }

    fn make_orchestrator_with_repos(
        patient_repo: Arc<dyn PatientRepository>,
        type_repo: Arc<dyn ProcedureTypeRepository>,
        fund_repo: Arc<dyn FundRepository>,
    ) -> ProcedureOrchestrationService {
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_passthrough()),
            event_bus,
        ));
        with_repository_tracking(
            context_service,
            patient_repo,
            type_repo,
            fund_repo,
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        )
    }

    /// A patient service whose `PatientUpdated` nobody listens to.
    fn silent_patient_service() -> Arc<PatientService> {
        Arc::new(PatientService::new(
            Arc::new(MockPatientRepository::new()),
            Arc::new(EventBus::new()),
        ))
    }

    fn make_valid_patient() -> Patient {
        Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            None,
            None,
            None,
            None,
        )
    }

    fn make_patient_repo(patient: Option<Patient>) -> Arc<MockPatientRepository> {
        let updated_capture = Arc::new(Mutex::new(None));
        Arc::new(mock_patient_repo(patient, updated_capture))
    }

    #[tokio::test]
    async fn test_patient_tracking_updates_latest_xx() {
        let patient = Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            None,
            None,
            None,
            None,
        );

        let patient_repo = make_patient_repo(Some(patient));

        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_passthrough()),
            event_bus,
        ));

        let orchestrator = with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );

        let candidate = ProcedureCandidate {
            patient_id: "patient-id-1".to_string(),
            fund_id: Some("fund-id-1".to_string()),
            procedure_type_id: "type-id-1".to_string(),
            procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            billed_amount: 100000,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
        };

        let procedures = ProcedureOrchestrationService::prepare_batch(vec![candidate]);
        let updates = orchestrator
            .patient_tracking_updates(&procedures, &[])
            .await
            .expect("the tracking is computed");

        assert_eq!(
            updates.len(),
            1,
            "Patient should have been updated with latest_xx fields"
        );
        let updated_patient = updates[0].clone();

        assert_eq!(
            updated_patient.latest_date,
            Some(NaiveDate::from_ymd_opt(2024, 6, 15).unwrap())
        );
        assert_eq!(
            updated_patient.latest_procedure_type,
            Some("type-id-1".to_string())
        );
        assert_eq!(updated_patient.latest_fund, Some("fund-id-1".to_string()));
        assert_eq!(updated_patient.latest_procedure_amount, Some(100000));
    }

    #[tokio::test]
    async fn test_patient_tracking_does_not_update_if_older_procedure() {
        // Patient already has a more recent procedure
        let existing_date = NaiveDate::from_ymd_opt(2024, 12, 1).unwrap();
        let patient = Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            Some("old-type-id".to_string()),
            Some("old-fund-id".to_string()),
            Some(existing_date),
            Some(200000),
        );

        let patient_repo = make_patient_repo(Some(patient));

        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_passthrough()),
            event_bus,
        ));

        let orchestrator = with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );

        // Older procedure date (2024-06-15 < 2024-12-01)
        let candidate = ProcedureCandidate {
            patient_id: "patient-id-1".to_string(),
            fund_id: Some("fund-id-1".to_string()),
            procedure_type_id: "type-id-1".to_string(),
            procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            billed_amount: 100000,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
        };

        let procedures = ProcedureOrchestrationService::prepare_batch(vec![candidate]);
        let updates = orchestrator
            .patient_tracking_updates(&procedures, &[])
            .await
            .expect("the tracking is computed");

        // Patient should NOT have been updated (existing date is newer)
        assert!(
            updates.is_empty(),
            "Patient should NOT be updated when batch procedure is older"
        );
    }

    #[tokio::test]
    async fn test_delete_procedure_blocked_for_reconciliated() {
        let proc = make_procedure_with_status(ProcedureStatus::Reconciled);
        let orchestrator = make_orchestrator_with_procedure(proc);
        let result = orchestrator.delete_procedure("proc-id-1").await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::ProcedureDeleteBlocked
            ))
        ));
    }

    #[tokio::test]
    async fn test_delete_procedure_blocked_for_partially_reconciliated() {
        let proc = make_procedure_with_status(ProcedureStatus::PartiallyReconciled);
        let orchestrator = make_orchestrator_with_procedure(proc);
        let result = orchestrator.delete_procedure("proc-id-1").await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::ProcedureDeleteBlocked
            ))
        ));
    }

    #[tokio::test]
    async fn test_delete_procedure_blocked_for_fund_payed() {
        let proc = make_procedure_with_status(ProcedureStatus::FundPaid);
        let orchestrator = make_orchestrator_with_procedure(proc);
        let result = orchestrator.delete_procedure("proc-id-1").await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::ProcedureDeleteBlocked
            ))
        ));
    }

    #[tokio::test]
    async fn test_delete_procedure_blocked_for_partially_fund_payed() {
        let proc = make_procedure_with_status(ProcedureStatus::PartiallyFundPaid);
        let orchestrator = make_orchestrator_with_procedure(proc);
        let result = orchestrator.delete_procedure("proc-id-1").await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::ProcedureDeleteBlocked
            ))
        ));
    }

    #[tokio::test]
    async fn test_delete_procedure_blocked_for_directly_payed() {
        let proc = make_procedure_with_status(ProcedureStatus::DirectlyPaid);
        let orchestrator = make_orchestrator_with_procedure(proc);
        let result = orchestrator.delete_procedure("proc-id-1").await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::ProcedureDeleteBlocked
            ))
        ));
    }

    #[tokio::test]
    async fn test_delete_procedure_allowed_for_created() {
        let proc = make_procedure_with_status(ProcedureStatus::Created);
        let orchestrator = make_orchestrator_with_procedure(proc);
        let result = orchestrator.delete_procedure("proc-id-1").await;
        assert!(result.is_ok(), "Created procedure should be deletable");
    }

    #[tokio::test]
    async fn test_delete_procedure_allowed_for_import_statuses() {
        for status in [
            ProcedureStatus::ImportDirectlyPaid,
            ProcedureStatus::ImportFundPaid,
            ProcedureStatus::None,
        ] {
            let proc = make_procedure_with_status(status);
            let orchestrator = make_orchestrator_with_procedure(proc);
            let result = orchestrator.delete_procedure("proc-id-1").await;
            assert!(result.is_ok(), "Status {:?} should be deletable", status);
        }
    }

    // --- R20: patient tracking recalculated when latest procedure is deleted ---

    #[tokio::test]
    async fn test_delete_procedure_recalculates_tracking_when_older_procedures_remain() {
        // Patient has two procedures: older (2024-01-15) and newer (2024-06-15, the one being deleted).
        // After deleting the newer one, tracking should reflect the older procedure.
        let newer = Procedure::with_id(
            "proc-newer".to_string(),
            "patient-id-1".to_string(),
            Some("fund-newer".to_string()),
            "type-newer".to_string(),
            chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            200000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .unwrap();

        let older = Procedure::with_id(
            "proc-older".to_string(),
            "patient-id-1".to_string(),
            Some("fund-older".to_string()),
            "type-older".to_string(),
            chrono::NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
            100000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .unwrap();

        let patient = Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            Some("type-newer".to_string()),
            Some("fund-newer".to_string()),
            Some(NaiveDate::from_ymd_opt(2024, 6, 15).unwrap()),
            Some(200000),
        );

        let updated_capture: Arc<Mutex<Option<Patient>>> = Arc::new(Mutex::new(None));
        let patient_repo = Arc::new(mock_patient_repo(Some(patient), updated_capture.clone()));

        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_remaining(newer, vec![older])),
            event_bus,
        ));

        let patient_bus = Arc::new(EventBus::new());
        let mut patient_updates = patient_bus
            .subscribe::<PatientUpdated>()
            .expect("subscribe");
        let orchestrator = with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            Arc::new(PatientService::new(
                Arc::new(MockPatientRepository::new()),
                patient_bus.clone(),
            )),
        );

        orchestrator.delete_procedure("proc-newer").await.unwrap();

        let updated = updated_capture.lock().unwrap().clone().unwrap();
        assert_eq!(
            updated.latest_date,
            Some(NaiveDate::from_ymd_opt(2024, 1, 15).unwrap())
        );
        assert_eq!(
            updated.latest_procedure_type,
            Some("type-older".to_string())
        );
        assert_eq!(updated.latest_fund, Some("fund-older".to_string()));
        assert_eq!(updated.latest_procedure_amount, Some(100000));
        assert!(
            patient_updates.try_recv().is_ok(),
            "PatientUpdated is published (PRO-270)"
        );
    }

    #[tokio::test]
    async fn test_delete_procedure_clears_tracking_when_no_procedures_remain() {
        let proc = Procedure::with_id(
            "proc-only".to_string(),
            "patient-id-1".to_string(),
            Some("fund-1".to_string()),
            "type-1".to_string(),
            chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            100000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .unwrap();

        let patient = Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            Some("type-1".to_string()),
            Some("fund-1".to_string()),
            Some(NaiveDate::from_ymd_opt(2024, 6, 15).unwrap()),
            Some(100000),
        );

        let updated_capture: Arc<Mutex<Option<Patient>>> = Arc::new(Mutex::new(None));
        let patient_repo = Arc::new(mock_patient_repo(Some(patient), updated_capture.clone()));

        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_remaining(proc, vec![])),
            event_bus,
        ));

        // #606 — the tracking write is published for the patient cache.
        let patient_bus = Arc::new(EventBus::new());
        let mut patient_updates = patient_bus
            .subscribe::<PatientUpdated>()
            .expect("subscribe");
        let orchestrator = with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            Arc::new(PatientService::new(
                Arc::new(MockPatientRepository::new()),
                patient_bus.clone(),
            )),
        );

        orchestrator.delete_procedure("proc-only").await.unwrap();

        let updated = updated_capture.lock().unwrap().clone().unwrap();
        assert_eq!(updated.latest_date, None);
        assert_eq!(updated.latest_procedure_type, None);
        assert_eq!(updated.latest_fund, None);
        assert_eq!(updated.latest_procedure_amount, None);
        assert!(
            patient_updates.try_recv().is_ok(),
            "PatientUpdated is published"
        );
    }

    // --- R19: latest_fund cleared when newest single procedure has no fund ---

    #[tokio::test]
    async fn test_create_procedure_clears_latest_fund_when_no_fund() {
        let patient = Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            Some("old-type-id".to_string()),
            Some("old-fund-id".to_string()),
            Some(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
            Some(50000),
        );

        let updated_capture: Arc<Mutex<Option<Patient>>> = Arc::new(Mutex::new(None));
        let patient_repo = Arc::new(mock_patient_repo(Some(patient), updated_capture.clone()));

        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_creating()),
            event_bus,
        ));

        // #606 — the tracking write is published for the patient cache.
        let patient_bus = Arc::new(EventBus::new());
        let mut patient_updates = patient_bus
            .subscribe::<PatientUpdated>()
            .expect("subscribe");
        let orchestrator = with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            Arc::new(PatientService::new(
                Arc::new(MockPatientRepository::new()),
                patient_bus.clone(),
            )),
        );

        orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "patient-id-1".to_string(),
                fund_id: None,
                procedure_type_id: "new-type-id".to_string(),
                procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
                billed_amount: 100000,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await
            .unwrap();

        let updated = updated_capture.lock().unwrap().clone().unwrap();
        assert_eq!(
            updated.latest_date,
            Some(NaiveDate::from_ymd_opt(2024, 6, 15).unwrap())
        );
        assert_eq!(
            updated.latest_procedure_type,
            Some("new-type-id".to_string())
        );
        assert_eq!(
            updated.latest_fund, None,
            "latest_fund must be cleared when newest single procedure has no fund (R19)"
        );
        assert_eq!(updated.latest_procedure_amount, Some(100000));
        assert!(
            patient_updates.try_recv().is_ok(),
            "PatientUpdated is published"
        );
    }

    #[tokio::test]
    async fn test_606_an_older_creation_leaves_tracking_alone_and_raises_no_patient_updated() {
        let patient = Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            Some("old-type-id".to_string()),
            Some("old-fund-id".to_string()),
            Some(NaiveDate::from_ymd_opt(2024, 12, 1).unwrap()),
            Some(50000),
        );

        let updated_capture: Arc<Mutex<Option<Patient>>> = Arc::new(Mutex::new(None));
        let patient_repo = Arc::new(mock_patient_repo(Some(patient), updated_capture.clone()));

        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_creating()),
            event_bus,
        ));

        // #606 — an older procedure leaves the tracking, and says nothing.
        let patient_bus = Arc::new(EventBus::new());
        let mut patient_updates = patient_bus
            .subscribe::<PatientUpdated>()
            .expect("subscribe");
        let orchestrator = with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            Arc::new(PatientService::new(
                Arc::new(MockPatientRepository::new()),
                patient_bus.clone(),
            )),
        );

        orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "patient-id-1".to_string(),
                fund_id: None,
                procedure_type_id: "new-type-id".to_string(),
                procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
                billed_amount: 100000,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await
            .unwrap();

        assert!(
            updated_capture.lock().unwrap().is_none(),
            "no tracking write"
        );
        assert!(
            patient_updates.try_recv().is_err(),
            "no PatientUpdated (PRO-260)"
        );
    }

    // --- R19: latest_fund cleared when newest batch procedure has no fund ---

    #[tokio::test]
    async fn test_patient_tracking_clears_latest_fund_when_newest_has_no_fund() {
        let patient = Patient::restore(
            "patient-id-1".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            Some("old-type-id".to_string()),
            Some("old-fund-id".to_string()),
            Some(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
            Some(50000),
        );

        let patient_repo = make_patient_repo(Some(patient));

        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_passthrough()),
            event_bus,
        ));

        let orchestrator = with_repository_tracking(
            context_service,
            patient_repo,
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );

        let candidate = ProcedureCandidate {
            patient_id: "patient-id-1".to_string(),
            fund_id: None, // no fund on this new procedure
            procedure_type_id: "new-type-id".to_string(),
            procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            billed_amount: 100000,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
        };

        let procedures = ProcedureOrchestrationService::prepare_batch(vec![candidate]);
        let updates = orchestrator
            .patient_tracking_updates(&procedures, &[])
            .await
            .expect("the tracking is computed");

        let updated = updates[0].clone();
        assert_eq!(
            updated.latest_date,
            Some(NaiveDate::from_ymd_opt(2024, 6, 15).unwrap())
        );
        assert_eq!(
            updated.latest_procedure_type,
            Some("new-type-id".to_string())
        );
        assert_eq!(
            updated.latest_fund, None,
            "latest_fund must be cleared when newest procedure has no fund"
        );
        assert_eq!(updated.latest_procedure_amount, Some(100000));
    }

    // --- determine_payment_method ---

    #[test]
    fn determine_payment_method_no_date_returns_none() {
        assert_eq!(
            ProcedureOrchestrationService::determine_payment_method(Some("ES"), None),
            PaymentMethod::None
        );
    }

    #[test]
    fn determine_payment_method_es_returns_cash() {
        assert_eq!(
            ProcedureOrchestrationService::determine_payment_method(
                Some("ES"),
                Some(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap())
            ),
            PaymentMethod::Cash
        );
    }

    #[test]
    fn determine_payment_method_ch_returns_check() {
        assert_eq!(
            ProcedureOrchestrationService::determine_payment_method(
                Some("CH"),
                Some(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap())
            ),
            PaymentMethod::Check
        );
    }

    #[test]
    fn determine_payment_method_other_infers_bank_transfer() {
        assert_eq!(
            ProcedureOrchestrationService::determine_payment_method(
                Some("VIR"),
                Some(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap())
            ),
            PaymentMethod::BankTransfer
        );
    }

    // --- determine_procedure_status ---

    #[test]
    fn determine_procedure_status_no_payment_returns_created() {
        assert_eq!(
            ProcedureOrchestrationService::determine_procedure_status(
                100_000, None, None, None, None
            ),
            ProcedureStatus::Created
        );
    }

    #[test]
    fn determine_procedure_status_paid_es_no_fund_returns_import_directly_paid() {
        assert_eq!(
            ProcedureOrchestrationService::determine_procedure_status(
                100_000,
                Some(100_000),
                Some(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
                Some("ES"),
                Some("fund-1")
            ),
            ProcedureStatus::ImportDirectlyPaid
        );
    }

    #[test]
    fn determine_procedure_status_paid_no_fund_returns_import_directly_paid() {
        assert_eq!(
            ProcedureOrchestrationService::determine_procedure_status(
                100_000,
                Some(100_000),
                Some(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
                Some("VIR"),
                None
            ),
            ProcedureStatus::ImportDirectlyPaid
        );
    }

    #[test]
    fn determine_procedure_status_paid_with_fund_returns_import_fund_paid() {
        assert_eq!(
            ProcedureOrchestrationService::determine_procedure_status(
                100_000,
                Some(100_000),
                Some(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
                Some("VIR"),
                Some("fund-1")
            ),
            ProcedureStatus::ImportFundPaid
        );
    }

    #[test]
    fn determine_procedure_status_date_present_zero_paid_returns_created() {
        assert_eq!(
            ProcedureOrchestrationService::determine_procedure_status(
                100_000,
                Some(0),
                Some(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
                Some("VIR"),
                Some("fund-1")
            ),
            ProcedureStatus::Created
        );
    }

    // --- is_fully_paid ---

    #[test]
    fn is_fully_paid_true_when_paid_equals_required() {
        assert!(ProcedureOrchestrationService::is_fully_paid(
            100_000,
            Some(100_000)
        ));
    }

    #[test]
    fn is_fully_paid_true_when_paid_exceeds_required() {
        assert!(ProcedureOrchestrationService::is_fully_paid(
            100_000,
            Some(110_000)
        ));
    }

    #[test]
    fn is_fully_paid_false_when_paid_less_than_required() {
        assert!(!ProcedureOrchestrationService::is_fully_paid(
            100_000,
            Some(50_000)
        ));
    }

    #[test]
    fn is_fully_paid_false_when_required_is_zero() {
        assert!(!ProcedureOrchestrationService::is_fully_paid(0, Some(0)));
        assert!(!ProcedureOrchestrationService::is_fully_paid(
            0,
            Some(100_000)
        ));
    }

    #[test]
    fn is_fully_paid_false_when_paid_is_none() {
        assert!(!ProcedureOrchestrationService::is_fully_paid(100_000, None));
    }

    // --- edit_procedure (PRO-255) ---

    /// An orchestrator for an edit: `stored` is the procedure on file, the
    /// patient lookup answers `patient`, the type and fund lookups find one;
    /// `writes` is how many updates the edit may write.
    fn make_edit_orchestrator(
        stored: Procedure,
        patient: Option<Patient>,
        writes: usize,
    ) -> ProcedureOrchestrationService {
        let mut repo = MockProcedureRepository::new();
        repo.expect_read_procedure()
            .returning(move |_| Ok(Some(stored.clone())));
        repo.expect_update_procedure().times(writes).returning(Ok);
        with_repository_tracking(
            Arc::new(ContextProcedureService::new(
                Arc::new(repo),
                Arc::new(EventBus::new()),
            )),
            Arc::new(mock_patient_repo(patient, Arc::new(Mutex::new(None)))),
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        )
    }

    #[tokio::test]
    async fn pro_255_edit_with_the_stored_values_is_unchanged_and_writes_nothing() {
        let stored = make_procedure_with_status(ProcedureStatus::Created);
        let orchestrator = make_edit_orchestrator(stored.clone(), Some(make_valid_patient()), 0);
        let edit = orchestrator.edit_procedure(stored).await.unwrap();
        assert_eq!(edit, ProcedureEdit::Unchanged);
    }

    #[tokio::test]
    async fn pro_255_edit_with_a_changed_field_is_updated() {
        let stored = make_procedure_with_status(ProcedureStatus::Created);
        let mut changed = stored.clone();
        changed.billed_amount += 1_000;
        let orchestrator = make_edit_orchestrator(stored, Some(make_valid_patient()), 1);
        let edit = orchestrator.edit_procedure(changed.clone()).await.unwrap();
        assert_eq!(edit, ProcedureEdit::Updated { procedure: changed });
    }

    #[tokio::test]
    async fn pro_342b_an_edit_keeps_the_stored_write_off_while_it_holds() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let stored = make_procedure_with_status(ProcedureStatus::Created)
            .write_off(today)
            .expect("awaits its billed amount");
        // The form sends no write-off: the edit is read without one.
        let sent_back = Procedure::with_id(
            stored.id.clone(),
            stored.patient_id.clone(),
            stored.fund_id.clone(),
            stored.procedure_type_id.clone(),
            stored.procedure_date,
            stored.billed_amount,
            stored.payment_method,
            stored.fund_reconciliation_date,
            stored.confirmed_payment_date,
            stored.paid_amount,
            stored.payment_status,
        )
        .unwrap();
        let mut changed = sent_back.clone();
        changed.billed_amount += 1_000;

        let unchanged = make_edit_orchestrator(stored.clone(), Some(make_valid_patient()), 0)
            .edit_procedure(sent_back)
            .await
            .unwrap();
        let updated = make_edit_orchestrator(stored, Some(make_valid_patient()), 1)
            .edit_procedure(changed)
            .await
            .unwrap();

        assert_eq!(unchanged, ProcedureEdit::Unchanged);
        let ProcedureEdit::Updated { procedure } = updated else {
            panic!("expected Updated, got {updated:?}");
        };
        assert_eq!(procedure.written_off_on(), Some(today));
    }

    #[tokio::test]
    async fn pro_252_edit_of_an_unknown_procedure_is_refused_and_writes_nothing() {
        let mut repo = MockProcedureRepository::new();
        repo.expect_read_procedure().returning(|_| Ok(None));
        repo.expect_update_procedure().times(0);
        let orchestrator = with_repository_tracking(
            Arc::new(ContextProcedureService::new(
                Arc::new(repo),
                Arc::new(EventBus::new()),
            )),
            Arc::new(mock_patient_repo(
                Some(make_valid_patient()),
                Arc::new(Mutex::new(None)),
            )),
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let err = orchestrator
            .edit_procedure(make_procedure_with_status(ProcedureStatus::Created))
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            ProcedureOrchestrationError::Procedure(ProcedureError::ProcedureNotFound { .. })
        ));
    }

    #[tokio::test]
    async fn pro_251_edit_keeping_a_since_deleted_fund_is_saved() {
        let mut stored = make_procedure_with_status(ProcedureStatus::Reconciled);
        stored.fund_id = Some("deleted-fund".to_string());
        let mut changed = stored.clone();
        changed.procedure_type_id = "type-id-2".to_string();
        let mut repo = MockProcedureRepository::new();
        let for_read = stored.clone();
        repo.expect_read_procedure()
            .returning(move |_| Ok(Some(for_read.clone())));
        repo.expect_update_procedure().times(1).returning(Ok);
        let orchestrator = with_repository_tracking(
            Arc::new(ContextProcedureService::new(
                Arc::new(repo),
                Arc::new(EventBus::new()),
            )),
            Arc::new(mock_patient_repo(None, Arc::new(Mutex::new(None)))),
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_not_found()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let edit = orchestrator.edit_procedure(changed.clone()).await.unwrap();
        assert_eq!(edit, ProcedureEdit::Updated { procedure: changed });
    }

    #[tokio::test]
    async fn pro_251_edit_changing_to_an_unknown_fund_is_refused_and_writes_nothing() {
        let stored = make_procedure_with_status(ProcedureStatus::Created);
        let mut changed = stored.clone();
        changed.fund_id = Some("unknown-fund".to_string());
        let mut repo = MockProcedureRepository::new();
        let for_read = stored.clone();
        repo.expect_read_procedure()
            .returning(move |_| Ok(Some(for_read.clone())));
        repo.expect_update_procedure().times(0);
        let orchestrator = with_repository_tracking(
            Arc::new(ContextProcedureService::new(
                Arc::new(repo),
                Arc::new(EventBus::new()),
            )),
            Arc::new(mock_patient_repo(None, Arc::new(Mutex::new(None)))),
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_not_found()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let err = orchestrator.edit_procedure(changed).await.unwrap_err();
        assert!(matches!(
            err,
            ProcedureOrchestrationError::Task(ProcedureOrchestrationTask::FundNotFound { .. })
        ));
    }

    #[tokio::test]
    async fn pro_251_edit_naming_an_unknown_patient_is_refused_and_writes_nothing() {
        let stored = make_procedure_with_status(ProcedureStatus::Created);
        let mut changed = stored.clone();
        changed.patient_id = "unknown-patient".to_string();
        let orchestrator = make_edit_orchestrator(stored, None, 0);
        let err = orchestrator.edit_procedure(changed).await.unwrap_err();
        assert!(matches!(
            err,
            ProcedureOrchestrationError::Task(ProcedureOrchestrationTask::PatientNotFound { .. })
        ));
    }

    // --- update_procedure ---

    #[tokio::test]
    async fn update_procedure_non_overpaid_status_succeeds() {
        let proc = make_procedure_with_status(ProcedureStatus::Created);
        let orchestrator = make_orchestrator_with_procedure(proc.clone());
        let updated = orchestrator.update_procedure(proc).await.unwrap();
        assert_eq!(updated.payment_status, ProcedureStatus::Created);
    }

    #[tokio::test]
    async fn update_procedure_overpaid_no_refund_record_succeeds() {
        let proc = make_procedure_with_status(ProcedureStatus::Overpaid);
        let orchestrator = make_orchestrator_with_procedure(proc.clone());
        // refund_repo_noop returns None → no propagation path taken
        let updated = orchestrator.update_procedure(proc).await.unwrap();
        assert_eq!(updated.payment_status, ProcedureStatus::Overpaid);
    }

    // --- create_procedure error paths ---

    #[tokio::test]
    async fn create_procedure_patient_not_found_returns_error() {
        let orchestrator = make_orchestrator_with_repos(
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
        );
        let result = orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "p1".into(),
                fund_id: None,
                procedure_type_id: "t1".into(),
                procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                billed_amount: 0,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::PatientNotFound { .. }
            ))
        ));
    }

    #[tokio::test]
    async fn create_procedure_type_not_found_returns_error() {
        let orchestrator = make_orchestrator_with_repos(
            make_patient_repo(Some(make_valid_patient())),
            Arc::new(mock_type_repo_not_found()),
            Arc::new(mock_fund_repo_stub()),
        );
        let result = orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "patient-id-1".into(),
                fund_id: None,
                procedure_type_id: "missing-type".into(),
                procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                billed_amount: 0,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ProcedureTypeNotFound { .. }
            ))
        ));
    }

    #[tokio::test]
    async fn create_procedure_fund_not_found_returns_error() {
        let orchestrator = make_orchestrator_with_repos(
            make_patient_repo(Some(make_valid_patient())),
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_not_found()),
        );
        let result = orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "patient-id-1".into(),
                fund_id: Some("missing-fund".into()),
                procedure_type_id: "t1".into(),
                procedure_date: chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                billed_amount: 0,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::FundNotFound { .. }
            ))
        ));
    }

    // --- delete_procedure not found ---

    fn mock_proc_repo_read_none() -> MockProcedureRepository {
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_procedure().returning(|_| Ok(None));
        mock.expect_update_procedure().returning(Ok);
        mock.expect_read_all_procedures().returning(|| Ok(vec![]));
        mock
    }

    /// PRO-030 — a procedure whose status allows the delete but that a payment
    /// record still refers to is refused with the named error, never a database one.
    #[tokio::test]
    async fn test_588_delete_refused_by_a_reference_is_delete_blocked() {
        let procedure = make_procedure_with_status(ProcedureStatus::Created);
        let mut repo = MockProcedureRepository::new();
        repo.expect_read_procedure()
            .returning(move |_| Ok(Some(procedure.clone())));
        repo.expect_delete_procedure().returning(|_| Ok(false));
        repo.expect_read_procedures_by_patient_id()
            .returning(|_| Ok(vec![]));
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(repo),
            Arc::new(EventBus::new()),
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );

        let result = orchestrator.delete_procedure("proc-id-1").await;

        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::ProcedureDeleteBlocked
            ))
        ));
    }

    /// A procedure gone between the guard's read and the delete is answered as not
    /// found, not as a blocked delete.
    #[tokio::test]
    async fn test_588_delete_of_a_procedure_gone_meanwhile_is_not_found() {
        let procedure = make_procedure_with_status(ProcedureStatus::Created);
        let mut repo = MockProcedureRepository::new();
        let mut reads = 0;
        repo.expect_read_procedure().returning(move |_| {
            reads += 1;
            Ok((reads == 1).then(|| procedure.clone()))
        });
        repo.expect_delete_procedure().returning(|_| Ok(false));
        repo.expect_read_procedures_by_patient_id()
            .returning(|_| Ok(vec![]));
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(repo),
            Arc::new(EventBus::new()),
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );

        let result = orchestrator.delete_procedure("proc-id-1").await;

        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ProcedureNotFound { .. }
            ))
        ));
    }

    #[tokio::test]
    async fn delete_procedure_not_found_returns_error() {
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_read_none()),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let result = orchestrator.delete_procedure("non-existent").await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Procedure(
                ProcedureError::ProcedureNotFound { .. }
            ))
        ));
    }

    // --- REF-170: update_procedure propagation paths ---

    fn make_refund_record(
        source_id: &str,
        refund_proc_id: &str,
    ) -> crate::context::procedure::ProcedureRefund {
        crate::context::procedure::ProcedureRefund::restore(
            "refund-rec-1".to_string(),
            source_id.to_string(),
            refund_proc_id.to_string(),
            "group-1".to_string(),
            "transfer-1".to_string(),
            NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
            None,
            ProcedureStatus::FundPaid,
        )
    }

    /// Refund-repo mock that surfaces `record` via `find_by_source_procedure_id`.
    /// Used by tests exercising the "refund record exists" branch of
    /// `update_procedure` overpaid handling.
    fn refund_repo_returning(record: ProcedureRefund) -> MockProcedureRefundRepository {
        let mut mock = MockProcedureRefundRepository::new();
        mock.expect_create_procedure_refund().returning(|_| Ok(()));
        mock.expect_find_by_source_procedure_id()
            .returning(move |_| Ok(Some(record.clone())));
        mock.expect_find_by_refund_procedure_id()
            .returning(|_| Ok(None));
        mock.expect_delete_procedure_refund().returning(|_| Ok(()));
        mock
    }

    #[tokio::test]
    async fn update_procedure_overpaid_refund_record_found_but_proc_not_in_db() {
        let source_proc = make_procedure_with_status(ProcedureStatus::Overpaid);
        let refund_record = make_refund_record(&source_proc.id, "refund-proc-999");
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_read_none()),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_returning(refund_record)),
            silent_patient_service(),
        );
        let result = orchestrator.update_procedure(source_proc).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn update_procedure_overpaid_refund_proc_same_type_no_propagation() {
        let source_proc = make_procedure_with_status(ProcedureStatus::Overpaid);
        let refund_proc = Procedure::with_id(
            "refund-proc-1".to_string(),
            "patient-id-1".to_string(),
            None,
            source_proc.procedure_type_id.clone(),
            chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            -50000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::OverpaymentRefund,
        )
        .unwrap();
        let refund_record = make_refund_record(&source_proc.id, "refund-proc-1");
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_procedure(refund_proc)),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_returning(refund_record)),
            silent_patient_service(),
        );
        let result = orchestrator.update_procedure(source_proc).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn update_procedure_overpaid_refund_proc_different_type_propagates() {
        let source_proc = make_procedure_with_status(ProcedureStatus::Overpaid);
        let refund_proc = Procedure::with_id(
            "refund-proc-1".to_string(),
            "patient-id-1".to_string(),
            None,
            "type-DIFFERENT".to_string(),
            chrono::NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            -50000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::OverpaymentRefund,
        )
        .unwrap();
        let refund_record = make_refund_record(&source_proc.id, "refund-proc-1");
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_procedure(refund_proc)),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_returning(refund_record)),
            silent_patient_service(),
        );
        let result = orchestrator.update_procedure(source_proc).await;
        assert!(result.is_ok());
    }

    // --- DB-error translation arms (orchestrator infra paths) ---
    //
    // Each repository call inside create/update/delete translates a
    // repo failure into `ProcedureOrchestrationTask::DatabaseError`. The tests
    // below drive one such arm apiece so a future logic change that drops or
    // mis-routes a translation is caught rather than silently uncovered.

    /// Patient repo whose read succeeds (returns `patient`) but whose write
    /// fails. Exercises the `update_patient` tracking error arms.
    fn mock_patient_repo_read_ok_update_err(patient: Patient) -> Arc<MockPatientRepository> {
        let mut mock = MockPatientRepository::new();
        mock.expect_read_patient()
            .returning(move |_| Ok(Some(patient.clone())));
        mock.expect_update_patient()
            .returning(|_| Err(anyhow::anyhow!("DB error")));
        Arc::new(mock)
    }

    /// Refund repo whose source lookup fails. Exercises the `update_procedure`
    /// find-refund-record error arm.
    fn refund_repo_find_err() -> MockProcedureRefundRepository {
        let mut mock = MockProcedureRefundRepository::new();
        mock.expect_find_by_source_procedure_id()
            .returning(|_| Err(anyhow::anyhow!("DB error")));
        mock
    }

    fn mock_patient_repo_db_error() -> Arc<MockPatientRepository> {
        let mut mock = MockPatientRepository::new();
        mock.expect_read_patient()
            .returning(|_| Err(anyhow::anyhow!("DB error")));
        Arc::new(mock)
    }

    fn mock_type_repo_db_error() -> MockProcedureTypeRepository {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type()
            .returning(|_| Err(anyhow::anyhow!("DB error")));
        mock
    }

    fn mock_fund_repo_db_error() -> MockFundRepository {
        let mut mock = MockFundRepository::new();
        mock.expect_read_fund()
            .returning(|_| Err(anyhow::anyhow!("DB error")));
        mock
    }

    #[tokio::test]
    async fn create_procedure_read_patient_db_error_returns_database_error() {
        let orchestrator = make_orchestrator_with_repos(
            mock_patient_repo_db_error(),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
        );
        let result = orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "p1".into(),
                fund_id: None,
                procedure_type_id: "t1".into(),
                procedure_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                billed_amount: 0,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }

    #[tokio::test]
    async fn create_procedure_read_type_db_error_returns_database_error() {
        let orchestrator = make_orchestrator_with_repos(
            make_patient_repo(Some(make_valid_patient())),
            Arc::new(mock_type_repo_db_error()),
            Arc::new(mock_fund_repo_stub()),
        );
        let result = orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "patient-id-1".into(),
                fund_id: None,
                procedure_type_id: "t1".into(),
                procedure_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                billed_amount: 0,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }

    #[tokio::test]
    async fn create_procedure_read_fund_db_error_returns_database_error() {
        let orchestrator = make_orchestrator_with_repos(
            make_patient_repo(Some(make_valid_patient())),
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_db_error()),
        );
        let result = orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "patient-id-1".into(),
                fund_id: Some("fund-1".into()),
                procedure_type_id: "t1".into(),
                procedure_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                billed_amount: 0,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }

    #[tokio::test]
    async fn create_procedure_update_tracking_db_error_returns_database_error() {
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_creating()),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            mock_patient_repo_read_ok_update_err(make_valid_patient()),
            Arc::new(mock_type_repo_with_type()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let result = orchestrator
            .create_procedure(CreateProcedureRequest {
                patient_id: "patient-id-1".into(),
                fund_id: None,
                procedure_type_id: "type-1".into(),
                procedure_date: NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
                billed_amount: 100_000,
                payment_method: None,
                confirmed_payment_date: None,
                paid_amount: None,
            })
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }

    #[tokio::test]
    async fn update_procedure_find_refund_db_error_returns_database_error() {
        let source_proc = make_procedure_with_status(ProcedureStatus::Overpaid);
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_procedure(source_proc.clone())),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            make_patient_repo(None),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_find_err()),
            silent_patient_service(),
        );
        let result = orchestrator.update_procedure(source_proc).await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }

    #[tokio::test]
    async fn delete_procedure_recalc_read_patient_db_error_returns_database_error() {
        let to_delete = make_procedure_with_status(ProcedureStatus::Created);
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_remaining(to_delete.clone(), vec![])),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            mock_patient_repo_db_error(),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let result = orchestrator.delete_procedure(&to_delete.id).await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }

    #[tokio::test]
    async fn delete_procedure_recalc_update_patient_db_error_returns_database_error() {
        let to_delete = make_procedure_with_status(ProcedureStatus::Created);
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_with_remaining(to_delete.clone(), vec![])),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            mock_patient_repo_read_ok_update_err(make_valid_patient()),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let result = orchestrator.delete_procedure(&to_delete.id).await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }

    #[tokio::test]
    async fn patient_tracking_read_patient_db_error_returns_database_error() {
        let event_bus = Arc::new(EventBus::new());
        let context_service = Arc::new(ContextProcedureService::new(
            Arc::new(mock_proc_repo_creating()),
            event_bus,
        ));
        let orchestrator = with_repository_tracking(
            context_service,
            mock_patient_repo_db_error(),
            Arc::new(mock_type_repo_stub()),
            Arc::new(mock_fund_repo_stub()),
            Arc::new(refund_repo_noop()),
            silent_patient_service(),
        );
        let candidates = vec![ProcedureCandidate {
            patient_id: "patient-id-1".to_string(),
            fund_id: None,
            procedure_type_id: "type-1".to_string(),
            procedure_date: NaiveDate::from_ymd_opt(2024, 6, 15).unwrap(),
            billed_amount: 100_000,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
        }];
        let procedures = ProcedureOrchestrationService::prepare_batch(candidates);
        let result = orchestrator
            .patient_tracking_updates(&procedures, &[])
            .await;
        assert!(matches!(
            result,
            Err(ProcedureOrchestrationError::Task(
                ProcedureOrchestrationTask::DatabaseError
            ))
        ));
    }
}
