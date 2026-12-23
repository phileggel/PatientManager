use serde::Serialize;
use specta::Type;
use std::sync::Arc;

use crate::context::fund::FundRepository;
use crate::context::patient::{Patient, PatientRepository, PatientService};
use crate::context::procedure::{
    PaymentMethod, Procedure, ProcedureError, ProcedureRefundRepository,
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
    /// REF-170: an `Overpaid` procedure and its refund procedure, which takes its
    /// type, are written in one transaction.
    pub async fn update_procedure(
        &self,
        procedure: Procedure,
    ) -> Result<Procedure, ProcedureOrchestrationError> {
        let Some(refund) = self.refund_to_retype(&procedure).await? else {
            return Ok(self
                .context_procedure_service
                .update_procedure(procedure)
                .await?);
        };
        tracing::info!(
            target: BACKEND,
            source_procedure_id = %procedure.id,
            refund_procedure_id = %refund.id,
            new_procedure_type_id = %procedure.procedure_type_id,
            "REF-170: the refund procedure takes its source's type"
        );
        let refund = refund.take_type_of(&procedure);
        self.context_procedure_service
            .update_procedures_batch(vec![procedure.clone(), refund], false)
            .await?;
        Ok(procedure)
    }

    /// REF-170 — the refund procedure of an `Overpaid` source whose type is no
    /// longer its own, if any.
    async fn refund_to_retype(
        &self,
        source: &Procedure,
    ) -> Result<Option<Procedure>, ProcedureOrchestrationError> {
        if source.payment_status != ProcedureStatus::Overpaid {
            return Ok(None);
        }
        let record = self
            .procedure_refund_repository
            .find_by_source_procedure_id(&source.id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_procedure: find refund record failed");
                ProcedureOrchestrationTask::DatabaseError
            })?;
        let Some(record) = record else {
            return Ok(None);
        };
        let refund = self
            .context_procedure_service
            .read_procedure(&record.refund_procedure_id)
            .await?;
        Ok(refund.filter(|r| r.procedure_type_id != source.procedure_type_id))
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
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
