//! Edits a procedure from the form: the refusals, then one write with its patients'
//! tracking and its own cash payment, or the payment the edit is saved with (PRO-257).

use chrono::NaiveDate;
use serde::Serialize;
use specta::Type;

use crate::context::patient::{LatestProcedure, Patient};
use crate::context::procedure::{Procedure, ProcedureError, ProcedureStatus};
use crate::shared::logger::BACKEND;

use super::direct_payment::{payment_of_edit, PaymentWrite};
use super::error::{ProcedureOrchestrationError, ProcedureOrchestrationTask};
use super::service::{as_latest, ProcedureOrchestrationService};

/// What an edit from the form did (PRO-255).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "outcome")]
pub enum ProcedureEdit {
    /// The procedure was written.
    Updated { procedure: Procedure },
    /// The procedure sent equals the stored one: nothing written.
    Unchanged,
}

impl ProcedureOrchestrationService {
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
        let stored = self.read_edited(&procedure.id).await?;
        let payment_id = self.own_cash_payment_id(&stored.id).await?;
        let edit = stored.edited_as(procedure, payment_id.is_some())?;
        let procedure = edit.procedure;
        self.ensure_references_exist(&stored, &procedure).await?;
        if edit.is_unchanged {
            return Ok(ProcedureEdit::Unchanged);
        }
        let payment = self
            .plan_payment(edit.cash_payment, &procedure, payment_id)
            .await?;
        self.update_procedure(&stored, &procedure, payment).await?;
        Ok(ProcedureEdit::Updated { procedure })
    }

    /// PRO-257 — an edit saved with the direct payment of the procedure, dated `paid_on`.
    /// Refusals in PRO-257A's order, its fields read before; written together (PRO-257B),
    /// even when the edit changes nothing.
    pub async fn edit_and_pay_procedure(
        &self,
        procedure: Procedure,
        paid_on: NaiveDate,
    ) -> Result<(), ProcedureOrchestrationError> {
        let (method, entry_type) = payment_of_edit(procedure.expected_payment_method())?;
        let stored = self.read_edited(&procedure.id).await?;
        let is_paid_by_own_cash = self.own_cash_payment_id(&stored.id).await?.is_some();
        let edited = stored.edited_as(procedure, is_paid_by_own_cash)?.procedure;
        self.ensure_references_exist(&stored, &edited).await?;
        // BSM-039 — its edit reads it as `Created` (PRO-362), and it is paid all the same.
        if is_paid_by_own_cash {
            return Err(ProcedureError::ProcedureStatusNotCreated {
                procedure_id: stored.id,
            }
            .into());
        }
        let paid = edited.pay_directly(method, paid_on)?;
        let payment = self.plan_payment_of_edit(&paid, entry_type).await?;
        self.update_procedure(&stored, &paid, Some(payment)).await
    }

    /// PRO-252 — the recorded procedure an edit is for.
    async fn read_edited(&self, id: &str) -> Result<Procedure, ProcedureOrchestrationError> {
        let stored = self.context_procedure_service.read_procedure(id).await?;
        stored.ok_or_else(|| {
            ProcedureError::ProcedureNotFound {
                procedure_id: id.to_string(),
            }
            .into()
        })
    }

    /// PRO-251 — what the edit changes exists; a patient, type or fund kept stays valid.
    async fn ensure_references_exist(
        &self,
        stored: &Procedure,
        procedure: &Procedure,
    ) -> Result<(), ProcedureOrchestrationError> {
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
        Ok(())
    }

    /// Write an accepted edit with the tracking of its patients, all of it or none
    /// (PRO-264A, PRO-367). REF-170: the refund procedure of an `Overpaid` one takes its type with it.
    pub(super) async fn update_procedure(
        &self,
        stored: &Procedure,
        edited: &Procedure,
        payment: Option<PaymentWrite>,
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
        let is_payment_written = payment.is_some();
        let procedure_id = edited.id.clone();

        self.tracking
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    for procedure in &to_update {
                        uow.update_procedure(procedure).await?;
                    }
                    if let Some(payment) = payment {
                        payment.apply(uow, &procedure_id).await?;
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
        self.notify_payment(is_payment_written);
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
}
