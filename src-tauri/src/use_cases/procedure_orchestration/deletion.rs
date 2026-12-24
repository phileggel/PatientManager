//! PRO-280, PRO-290 — deleting a procedure type or a fund clears it from every
//! patient's latest-procedure defaults, in the same transaction; PRO-296 — a
//! patient goes with its duplicate dismissals.

use std::sync::Arc;

use crate::context::fund::FundService;
use crate::context::patient::PatientService;
use crate::context::procedure::{ProcedureType, ProcedureTypeService};
use crate::shared::logger::BACKEND;

use super::error::{ProcedureOrchestrationError, ProcedureOrchestrationTask};
use super::uow::DeletionTransactionManager;

pub struct DeletionOrchestrator {
    procedure_type_service: Arc<ProcedureTypeService>,
    fund_service: Arc<FundService>,
    patient_service: Arc<PatientService>,
    deletion: Arc<dyn DeletionTransactionManager>,
}

impl DeletionOrchestrator {
    pub fn new(
        procedure_type_service: Arc<ProcedureTypeService>,
        fund_service: Arc<FundService>,
        patient_service: Arc<PatientService>,
        deletion: Arc<dyn DeletionTransactionManager>,
    ) -> Self {
        Self {
            procedure_type_service,
            fund_service,
            patient_service,
            deletion,
        }
    }

    /// R6, PRO-280 — delete a procedure type; the patients whose latest type it
    /// is lose that default and its date. The reserved type is refused, and so is
    /// a type procedures use (R24).
    pub async fn delete_procedure_type(&self, id: &str) -> Result<(), ProcedureOrchestrationError> {
        ProcedureType::ensure_mutable(id)?;
        let id = id.to_string();
        self.deletion
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    if !uow.delete_procedure_type(&id).await? {
                        let procedure_count = uow.count_procedures_of_type(&id).await?;
                        if procedure_count > 0 {
                            return Err(ProcedureOrchestrationTask::ProcedureTypeInUse { procedure_count }.into());
                        }
                        if uow.procedure_type_exists(&id).await? {
                            anyhow::bail!("procedure type refused by a reference nothing counts");
                        }
                        // An unknown id changes nothing.
                        return Ok(());
                    }
                    uow.clear_procedure_type_defaults(&id).await
                })
            }))
            .await
            .map_err(|e| match e.downcast::<ProcedureOrchestrationTask>() {
                Ok(refusal) => refusal,
                Err(e) => {
                    tracing::error!(target: BACKEND, err = ?e, "delete_procedure_type: unit of work failed");
                    ProcedureOrchestrationTask::DatabaseError
                }
            })?;

        self.procedure_type_service.notify_procedure_types_updated();
        self.patient_service.notify_patients_updated();
        Ok(())
    }

    /// PRO-290, PRO-291 — delete a fund; the patients whose latest fund it is lose
    /// that default. A fund procedures or fund payment groups use is refused.
    pub async fn delete_fund(&self, id: &str) -> Result<(), ProcedureOrchestrationError> {
        let id = id.to_string();
        self.deletion
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    if !uow.delete_fund(&id).await? {
                        let (procedure_count, payment_group_count) =
                            uow.count_fund_uses(&id).await?;
                        if procedure_count + payment_group_count > 0 {
                            return Err(ProcedureOrchestrationTask::FundInUse {
                                procedure_count,
                                payment_group_count,
                            }
                            .into());
                        }
                        if uow.fund_exists(&id).await? {
                            anyhow::bail!("fund refused by a reference nothing counts");
                        }
                        // An unknown id changes nothing.
                        return Ok(());
                    }
                    uow.clear_fund_defaults(&id).await
                })
            }))
            .await
            .map_err(|e| match e.downcast::<ProcedureOrchestrationTask>() {
                Ok(refusal) => refusal,
                Err(e) => {
                    tracing::error!(target: BACKEND, err = ?e, "delete_fund: unit of work failed");
                    ProcedureOrchestrationTask::DatabaseError
                }
            })?;

        self.fund_service.notify_funds_updated();
        self.patient_service.notify_patients_updated();
        Ok(())
    }

    /// PRO-296 to PRO-298 — delete a patient with its duplicate dismissals. A patient
    /// that procedures reference is refused with their count; nothing changes.
    pub async fn delete_patient(&self, id: &str) -> Result<(), ProcedureOrchestrationError> {
        let id = id.to_string();
        self.deletion
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    uow.delete_patient_dismissals(&id).await?;
                    if !uow.delete_patient(&id).await? {
                        let procedure_count = uow.count_procedures_of_patient(&id).await?;
                        if procedure_count > 0 {
                            return Err(
                                ProcedureOrchestrationTask::PatientInUse { procedure_count }.into()
                            );
                        }
                        if uow.patient_exists(&id).await? {
                            anyhow::bail!("patient refused by a reference nothing counts");
                        }
                    }
                    // An unknown id changes nothing.
                    Ok(())
                })
            }))
            .await
            .map_err(|e| match e.downcast::<ProcedureOrchestrationTask>() {
                Ok(refusal) => refusal,
                Err(e) => {
                    tracing::error!(target: BACKEND, err = ?e, "delete_patient: unit of work failed");
                    ProcedureOrchestrationTask::DatabaseError
                }
            })?;

        self.patient_service.notify_patients_updated();
        Ok(())
    }
}

#[cfg(test)]
#[path = "deletion_tests.rs"]
mod tests;
