use std::collections::HashSet;
use std::sync::Arc;

use chrono::NaiveDate;

use super::domain::{
    listed, unpaid_in, ListedProcedure, Procedure, ProcedureRepository, ProcedureStatistics,
    ProcedureType, ProcedureTypeRepository, UnpaidPeriod, YearlyMetrics,
};
use super::dto::RawProcedureType;
use super::error::ProcedureError;
use crate::shared::event_bus::{EventBus, ProcedureTypeUpdated, ProcedureUpdated};
use crate::shared::logger::BACKEND;

/// Application service for procedure type operations
///
/// Handles business logic and coordinates between API and repository layers.
/// Depends on ProcedureTypeRepository trait, not concrete implementations.
pub struct ProcedureTypeService {
    repository: Arc<dyn ProcedureTypeRepository>,
    event_bus: Arc<EventBus>,
}

impl ProcedureTypeService {
    /// Create a new procedure type service
    pub fn new(repository: Arc<dyn ProcedureTypeRepository>, event_bus: Arc<EventBus>) -> Self {
        ProcedureTypeService {
            repository,
            event_bus,
        }
    }

    pub async fn read_all_procedure_types(&self) -> Result<Vec<ProcedureType>, ProcedureError> {
        self.repository.read_all_procedure_types().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_all_procedure_types: repository failed");
            ProcedureError::DatabaseError
        })
    }

    pub async fn read_procedure_type(&self, id: &str) -> Result<ProcedureType, ProcedureError> {
        let row = self.repository.read_procedure_type(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_procedure_type: repository failed");
            ProcedureError::DatabaseError
        })?;
        row.ok_or_else(|| ProcedureError::ProcedureTypeNotFound {
            procedure_type_id: id.to_string(),
        })
    }

    pub async fn add_procedure_type(
        &self,
        name: String,
        default_amount: i64,
        category: Option<String>,
    ) -> Result<ProcedureType, ProcedureError> {
        tracing::info!(target: BACKEND, "Adding procedure type");
        let candidate = ProcedureType::new(name, default_amount, category)?;
        let existing = self.repository.find_by_name(&candidate.name).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "add_procedure_type: find_by_name failed");
            ProcedureError::DatabaseError
        })?;
        if existing.is_some() {
            return Err(ProcedureError::ProcedureTypeNameDuplicate);
        }
        let result = self
            .repository
            .create_procedure_type(candidate.name, candidate.default_amount, candidate.category)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "add_procedure_type: create failed");
                ProcedureError::DatabaseError
            })?;
        let _ = self
            .event_bus
            .publish::<ProcedureTypeUpdated>(ProcedureTypeUpdated);
        Ok(result)
    }

    /// A user's edit of a procedure type: it goes through the aggregate
    /// (`ProcedureType::edit`) onto the stored one.
    pub async fn update_procedure_type(
        &self,
        raw: RawProcedureType,
    ) -> Result<ProcedureType, ProcedureError> {
        tracing::info!(target: BACKEND, id = %raw.id, "Updating procedure type");
        ProcedureType::ensure_mutable(&raw.id)?;
        let stored = self.read_procedure_type(&raw.id).await?;
        let procedure_type = stored.edit(raw.name, raw.default_amount, raw.category)?;
        let conflict = self
            .repository
            .find_by_name(&procedure_type.name)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_procedure_type: find_by_name failed");
                ProcedureError::DatabaseError
            })?;
        if let Some(existing) = conflict {
            if existing.id != procedure_type.id {
                return Err(ProcedureError::ProcedureTypeNameDuplicate);
            }
        }
        let result = self
            .repository
            .update_procedure_type(procedure_type)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_procedure_type: update failed");
                ProcedureError::DatabaseError
            })?;
        let _ = self
            .event_bus
            .publish::<ProcedureTypeUpdated>(ProcedureTypeUpdated);
        Ok(result)
    }

    /// Tell the screens the procedure types changed — after a write a unit of
    /// work committed (B20).
    pub fn notify_procedure_types_updated(&self) {
        let _ = self
            .event_bus
            .publish::<ProcedureTypeUpdated>(ProcedureTypeUpdated);
    }
}

// ============ Healthcare Procedure Service ============

/// Application service for healthcare procedure operations (basic CRUD)
///
/// Handles basic state management of Procedure entities without cross-context logic.
/// Cross-context concerns (FK validation, patient tracking) are handled by orchestration layer.
/// Publishes ProcedureUpdated events on state changes.
pub struct ProcedureService {
    repository: Arc<dyn ProcedureRepository>,
    event_bus: Arc<EventBus>,
}

impl ProcedureService {
    /// Create a new procedure service
    pub fn new(repository: Arc<dyn ProcedureRepository>, event_bus: Arc<EventBus>) -> Self {
        ProcedureService {
            repository,
            event_bus,
        }
    }

    /// Get a single procedure by ID
    pub async fn read_procedure(&self, id: &str) -> Result<Option<Procedure>, ProcedureError> {
        self.repository.read_procedure(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_procedure: repository failed");
            ProcedureError::DatabaseError
        })
    }

    /// Get all procedures
    pub async fn read_all_procedures(&self) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository.read_all_procedures().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_all_procedures: repository failed");
            ProcedureError::DatabaseError
        })
    }

    /// PRO-170, PRO-310 — every procedure as the list shows it. `paid_by_own_cash` names
    /// those a cash payment pays alone (PRO-361), which the bank context knows.
    pub async fn list_procedures(
        &self,
        paid_by_own_cash: &HashSet<String>,
    ) -> Result<Vec<ListedProcedure>, ProcedureError> {
        Ok(listed(self.read_all_procedures().await?, paid_by_own_cash))
    }

    /// PRO-060 — the statistics of the procedures `ids` names.
    pub async fn read_procedure_statistics(
        &self,
        ids: Vec<String>,
    ) -> Result<ProcedureStatistics, ProcedureError> {
        Ok(ProcedureStatistics::of(
            &self.read_procedures_by_ids(ids).await?,
        ))
    }

    /// PRO-330 to PRO-333 — the unpaid procedures from one `YYYY-MM` month to another.
    pub async fn read_unpaid_procedures(
        &self,
        from_month: &str,
        to_month: &str,
    ) -> Result<Vec<ListedProcedure>, ProcedureError> {
        // PRO-333 — the period is checked before anything is read.
        let period = UnpaidPeriod::read(from_month, to_month)?;
        // Paid in cash, a procedure is not unpaid: none is named.
        let procedures = self.list_procedures(&HashSet::new()).await?;
        Ok(unpaid_in(procedures, period))
    }

    /// #426 — the dashboard's figures of every year.
    pub async fn read_yearly_metrics(
        &self,
        types: &ProcedureTypeService,
    ) -> Result<YearlyMetrics, ProcedureError> {
        let types = types.read_all_procedure_types().await?;
        Ok(YearlyMetrics::of(
            &self.read_all_procedures().await?,
            &types,
        ))
    }

    /// PRO-340, PRO-340A — writes off the procedure `id` on `today`.
    pub async fn write_off_procedure(
        &self,
        id: &str,
        today: NaiveDate,
    ) -> Result<Procedure, ProcedureError> {
        let procedure = self.read_existing_procedure(id).await?.write_off(today)?;
        self.store_write_off(procedure).await
    }

    /// PRO-341, PRO-341A — undoes the write-off of the procedure `id`.
    pub async fn undo_procedure_write_off(&self, id: &str) -> Result<Procedure, ProcedureError> {
        let procedure = self.read_existing_procedure(id).await?.undo_write_off()?;
        self.store_write_off(procedure).await
    }

    /// PRO-344 — the written-off procedures, whatever their date.
    pub async fn read_written_off_procedures(
        &self,
    ) -> Result<Vec<ListedProcedure>, ProcedureError> {
        let written_off = self.repository.find_written_off().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_written_off_procedures: repository failed");
            ProcedureError::DatabaseError
        })?;
        // A part of the procedures is enough: a written-off one is never overdue (PRO-310), nor
        // paid in cash.
        Ok(listed(written_off, &HashSet::new()))
    }

    async fn read_existing_procedure(&self, id: &str) -> Result<Procedure, ProcedureError> {
        self.read_procedure(id)
            .await?
            .ok_or_else(|| ProcedureError::ProcedureNotFound {
                procedure_id: id.to_string(),
            })
    }

    async fn store_write_off(&self, procedure: Procedure) -> Result<Procedure, ProcedureError> {
        let stored = self
            .repository
            .update_write_off(&procedure)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, procedure_id = %procedure.id, err = ?e, "store_write_off: repository failed");
                ProcedureError::DatabaseError
            })?;
        // Deleted between its read and this write.
        if !stored {
            return Err(ProcedureError::ProcedureNotFound {
                procedure_id: procedure.id,
            });
        }
        let _ = self.event_bus.publish::<ProcedureUpdated>(ProcedureUpdated);
        Ok(procedure)
    }

    /// Get multiple procedures by their IDs
    pub async fn read_procedures_by_ids(
        &self,
        ids: Vec<String>,
    ) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository.read_procedures_by_ids(&ids).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_procedures_by_ids: repository failed");
            ProcedureError::DatabaseError
        })
    }

    /// The fund's open procedures with patient display names (BAS-112),
    /// oldest first — the bank-reconciliation candidate read (D2).
    pub async fn find_open_by_fund_with_patient(
        &self,
        fund_id: &str,
    ) -> Result<Vec<super::domain::OpenProcedureCandidate>, ProcedureError> {
        self.repository
            .find_open_by_fund_with_patient(fund_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "find_open_by_fund_with_patient: repository failed");
                ProcedureError::DatabaseError
            })
    }

    /// Get all procedures for a given patient (uses idx_procedure_patient)
    pub async fn read_procedures_by_patient_id(
        &self,
        patient_id: &str,
    ) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository
            .read_procedures_by_patient_id(patient_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "read_procedures_by_patient_id: repository failed");
                ProcedureError::DatabaseError
            })
    }

    /// The procedures of these patients, in the order they were recorded (PRO-270).
    pub async fn read_procedures_by_patient_ids(
        &self,
        patient_ids: &[String],
    ) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository
            .read_procedures_by_patient_ids(patient_ids)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "read_procedures_by_patient_ids: repository failed");
                ProcedureError::DatabaseError
            })
    }

    /// PRO-350 — refuses a new procedure whose patient has one on its day already.
    pub async fn ensure_first_of_its_day(
        &self,
        procedure: &Procedure,
    ) -> Result<(), ProcedureError> {
        let of_patient = (self.read_procedures_by_patient_id(&procedure.patient_id)).await?;
        let recorded = procedure.already_on_its_day(of_patient);
        if recorded.is_empty() {
            Ok(())
        } else {
            Err(ProcedureError::DayAlreadyHasProcedure { recorded })
        }
    }

    /// Create a new procedure (basic CRUD, no cross-context logic)
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    pub async fn create_procedure(
        &self,
        patient_id: String,
        fund_id: Option<String>,
        procedure_type_id: String,
        procedure_date: chrono::NaiveDate,
        billed_amount: i64,
        payment_method: super::domain::PaymentMethod,
        fund_reconciliation_date: Option<chrono::NaiveDate>,
        confirmed_payment_date: Option<chrono::NaiveDate>,
        paid_amount: Option<i64>,
        payment_status: super::domain::ProcedureStatus,
    ) -> Result<Procedure, ProcedureError> {
        let procedure = self
            .repository
            .create_procedure(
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
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "create_procedure: repository failed");
                ProcedureError::DatabaseError
            })?;

        let _ = self.event_bus.publish::<ProcedureUpdated>(ProcedureUpdated);

        Ok(procedure)
    }

    /// Update an existing procedure (basic CRUD, no cross-context logic)
    pub async fn update_procedure(
        &self,
        procedure: Procedure,
    ) -> Result<Procedure, ProcedureError> {
        let result = self
            .repository
            .update_procedure(procedure)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_procedure: repository failed");
                ProcedureError::DatabaseError
            })?;

        let _ = self.event_bus.publish::<ProcedureUpdated>(ProcedureUpdated);

        Ok(result)
    }

    /// Tell listeners procedures changed, after a unit of work that wrote
    /// them committed (ADR-003).
    pub fn notify_procedures_updated(&self) {
        let _ = self.event_bus.publish::<ProcedureUpdated>(ProcedureUpdated);
    }

    /// Delete a procedure (PRO-030): false when a payment record still refers to
    /// it, or no row matched; nothing is published then.
    pub async fn delete_procedure(&self, id: &str) -> Result<bool, ProcedureError> {
        let deleted = self.repository.delete_procedure(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "delete_procedure: repository failed");
            ProcedureError::DatabaseError
        })?;

        if deleted {
            let _ = self.event_bus.publish::<ProcedureUpdated>(ProcedureUpdated);
        }

        Ok(deleted)
    }

    /// Get the `Created` procedures a fund is to pay (FPM-100)
    pub async fn find_created_by_fund(
        &self,
        fund_id: &str,
    ) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository.find_created_by_fund(fund_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "find_created_by_fund: repository failed");
            ProcedureError::DatabaseError
        })
    }

    /// Find procedures eligible for direct payment (status CREATED, date in window).
    /// Used by bank_manual_match use_case for R14 (7-day window) and R20 (expanded search).
    pub async fn find_created_in_date_range(
        &self,
        date_min: chrono::NaiveDate,
        date_max: chrono::NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>> {
        self.repository
            .find_created_in_date_range(date_min, date_max)
            .await
    }

    /// Find the Created procedures a given fund is to pay with procedure_date <= date (R19).
    /// Used by the edit modal to populate the "add procedures" selector.
    pub async fn find_created_by_fund_before_date(
        &self,
        fund_id: &str,
        date: chrono::NaiveDate,
    ) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository
            .find_created_by_fund_before_date(fund_id, date)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "find_created_by_fund_before_date: repository failed");
                ProcedureError::DatabaseError
            })
    }

    /// The procedures of these months (YYYY-MM) with a blocking status
    /// (`ProcedureStatus::is_blocking`, EXI-160), named by a fund payment line, a bank
    /// entry or a procedure refund (EXI-161), or written off (EXI-162): each prevents
    /// its month's re-import.
    pub async fn find_blocking_in_months(
        &self,
        months: &[String],
    ) -> anyhow::Result<Vec<Procedure>> {
        self.repository.find_blocking_in_months(months).await
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
