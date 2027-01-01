use serde::Serialize;
use specta::Type;
use std::sync::Arc;

use crate::context::fund::FundRepository;
use crate::context::patient::{LatestProcedure, Patient, PatientRepository, PatientService};
use crate::context::procedure::{
    ExpectedPaymentMethod, ListedProcedure, PaymentMethod, Procedure, ProcedureError,
    ProcedureRefundRepository, ProcedureService as ContextProcedureService, ProcedureStatistics,
    ProcedureStatus, ProcedureTypeRepository,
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

    /// PRO-170, PRO-310 — every procedure as the list shows it.
    pub async fn list_procedures(
        &self,
    ) -> Result<Vec<ListedProcedure>, ProcedureOrchestrationError> {
        Ok(self.context_procedure_service.list_procedures().await?)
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
    /// 4. Has the patient keep it as their latest procedure when it is (PRO-260)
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

        // The patient's latest procedure moves with it (cross-context side effect, PRO-260)
        let mut updated = patient;
        let tracked_patient = updated
            .record_procedure(as_latest(&procedure))
            .then_some(updated);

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
    /// procedure (PRO-252), then a refund, or more than the type of a paid one
    /// (REF-200, PRO-190), or the expected payment method of a paid one (PRO-253),
    /// then a changed patient, type or fund that does not exist (PRO-251; a kept one
    /// stays valid); then a procedure identical to the stored one is answered
    /// `Unchanged`, nothing written (PRO-255); any other is updated as
    /// `update_procedure` does. The stored status decides.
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
        let procedure = stored.edited_as(procedure)?;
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
        if stored == procedure {
            return Ok(ProcedureEdit::Unchanged);
        }
        self.update_procedure(&stored, &procedure).await?;
        Ok(ProcedureEdit::Updated { procedure })
    }

    /// Write an accepted edit with the tracking of its patients, all of it or none
    /// (PRO-264A). REF-170: the refund procedure of an `Overpaid` one takes its type with it.
    async fn update_procedure(
        &self,
        stored: &Procedure,
        edited: &Procedure,
    ) -> Result<(), ProcedureOrchestrationError> {
        let mut to_update = vec![edited.clone()];
        if let Some(refund) = self.refund_to_retype(edited).await? {
            tracing::info!(
                target: BACKEND,
                source_procedure_id = %edited.id,
                refund_procedure_id = %refund.id,
                new_procedure_type_id = %edited.procedure_type_id,
                "REF-170: the refund procedure takes its source's type"
            );
            to_update.push(refund.take_type_of(edited));
        }
        let to_track = self.track_edit(stored, edited).await?;
        let is_tracking = !to_track.is_empty();

        self.tracking
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    for procedure in &to_update {
                        uow.update_procedure(procedure).await?;
                    }
                    for patient in &to_track {
                        uow.update_patient(patient).await?;
                    }
                    Ok(())
                })
            }))
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_procedure: unit of work failed");
                ProcedureOrchestrationTask::DatabaseError
            })?;

        self.context_procedure_service.notify_procedures_updated();
        if is_tracking {
            self.patient_service.notify_patients_updated();
        }
        Ok(())
    }

    /// PRO-264 — the patients whose latest procedure an edit makes worth finding again, as
    /// it is then: the procedure's, and the one it leaves. None when what they keep of it
    /// does not change.
    async fn track_edit(
        &self,
        stored: &Procedure,
        edited: &Procedure,
    ) -> Result<Vec<Patient>, ProcedureOrchestrationError> {
        let mut patient_ids = vec![edited.patient_id.clone()];
        if stored.patient_id != edited.patient_id {
            patient_ids.push(stored.patient_id.clone());
        } else if as_latest(stored) == as_latest(edited) {
            return Ok(Vec::new());
        }
        let mut procedures = self
            .context_procedure_service
            .read_procedures_by_patient_ids(&patient_ids)
            .await?;
        for procedure in procedures.iter_mut().filter(|p| p.id == edited.id) {
            *procedure = edited.clone();
        }
        let mut patients = self
            .patient_repository
            .read_patients_by_ids(&patient_ids)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "track_edit: read_patients_by_ids failed");
                ProcedureOrchestrationTask::DatabaseError
            })?;
        for patient in &mut patients {
            let own = (procedures.iter().filter(|p| p.patient_id == patient.id)).map(as_latest);
            let own: Vec<LatestProcedure> = own.collect();
            patient.recompute_latest_procedure(own);
        }
        Ok(patients)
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

        procedure.ensure_deletable().inspect_err(|_| {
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
fn as_latest(procedure: &Procedure) -> LatestProcedure {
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
