use std::sync::Arc;

use chrono::NaiveDate;

use super::domain::{
    unpaid_in, Procedure, ProcedureRepository, ProcedureType, ProcedureTypeRepository,
    UnpaidPeriod, UnpaidProcedure,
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

    /// PRO-330 to PRO-333 — the unpaid procedures from one `YYYY-MM` month to another.
    pub async fn read_unpaid_procedures(
        &self,
        from_month: &str,
        to_month: &str,
    ) -> Result<Vec<UnpaidProcedure>, ProcedureError> {
        // PRO-333 — the period is checked before anything is read.
        let period = UnpaidPeriod::read(from_month, to_month)?;
        Ok(unpaid_in(self.read_all_procedures().await?, period))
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
    pub async fn read_written_off_procedures(&self) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository.find_written_off().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_written_off_procedures: repository failed");
            ProcedureError::DatabaseError
        })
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

    /// Create a new procedure (basic CRUD, no cross-context logic)
    #[allow(clippy::too_many_arguments)]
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

    /// Update a batch of procedures in a single transaction
    pub async fn update_procedures_batch(
        &self,
        procedures: Vec<Procedure>,
        is_silent: bool,
    ) -> Result<Vec<Procedure>, ProcedureError> {
        let result = self.repository.update_batch(procedures).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "update_procedures_batch: repository failed");
            ProcedureError::DatabaseError
        })?;

        if !is_silent {
            let _ = self.event_bus.publish::<ProcedureUpdated>(ProcedureUpdated);
        }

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

    /// Get unpaid procedures by fund
    pub async fn find_unpaid_by_fund(
        &self,
        fund_id: &str,
    ) -> Result<Vec<Procedure>, ProcedureError> {
        self.repository.find_unpaid_by_fund(fund_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "find_unpaid_by_fund: repository failed");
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

    /// Find Created procedures for a given fund with procedure_date <= date (R19).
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

    /// Check if a month (YYYY-MM) has a procedure with a blocking status
    /// (`ProcedureStatus::is_blocking`, EXI-160) or named by a fund payment line, a bank
    /// entry or a procedure refund (EXI-161), which prevents its re-import.
    pub async fn has_blocking_procedures_in_month(&self, month: &str) -> anyhow::Result<bool> {
        self.repository
            .has_blocking_procedures_in_month(month)
            .await
    }

    /// Find procedures by SSN and date range (for reconciliation)
    pub async fn find_procedures_by_ssn_and_date_range(
        &self,
        ssn: &str,
        start_date: chrono::NaiveDate,
        end_date: chrono::NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>> {
        self.repository
            .find_procedures_by_ssn_and_date_range(ssn, start_date, end_date)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::procedure::{MockProcedureTypeRepository, PaymentMethod, ProcedureStatus};
    use anyhow::anyhow;

    /// What the update command receives for this procedure type.
    fn raw(pt: ProcedureType) -> RawProcedureType {
        RawProcedureType {
            id: pt.id,
            name: pt.name,
            default_amount: pt.default_amount,
            category: pt.category,
        }
    }

    /// Mock that fails on every repository call exercised by the service-error tests.
    fn proc_type_repo_failing() -> MockProcedureTypeRepository {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_find_by_name()
            .returning(|_| Err(anyhow!("Mock repository error")));
        mock
    }

    /// Mock with no existing types: `find_by_name` returns None, mutating
    /// methods return their input.
    fn proc_type_repo_no_existing() -> MockProcedureTypeRepository {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_find_by_name().returning(|_| Ok(None));
        mock.expect_create_procedure_type()
            .returning(|name, default_amount, category| {
                Ok(ProcedureType::restore(
                    "test-type-id-12345".to_string(),
                    name,
                    default_amount,
                    category,
                ))
            });
        mock.expect_read_procedure_type().returning(|id| {
            Ok(Some(ProcedureType::restore(
                id.to_string(),
                "Stored".to_string(),
                1,
                None,
            )))
        });
        mock.expect_update_procedure_type().returning(Ok);
        mock
    }

    /// Mock with one existing type identifiable by case-insensitive name match.
    fn proc_type_repo_with_existing(
        existing_name: &str,
        existing_id: &str,
    ) -> MockProcedureTypeRepository {
        let mut mock = MockProcedureTypeRepository::new();
        let existing_name = existing_name.to_string();
        let existing_id = existing_id.to_string();
        mock.expect_find_by_name().returning(move |query| {
            if query.to_lowercase() == existing_name.to_lowercase() {
                Ok(Some(ProcedureType::restore(
                    existing_id.clone(),
                    existing_name.clone(),
                    100000,
                    None,
                )))
            } else {
                Ok(None)
            }
        });
        mock.expect_read_procedure_type().returning(|id| {
            Ok(Some(ProcedureType::restore(
                id.to_string(),
                "Stored".to_string(),
                1,
                None,
            )))
        });
        mock.expect_update_procedure_type().returning(Ok);
        mock
    }

    #[tokio::test]
    async fn test_add_procedure_type_error_propagates() {
        let service = ProcedureTypeService::new(
            Arc::new(proc_type_repo_failing()),
            Arc::new(EventBus::new()),
        );
        let result = service
            .add_procedure_type("Test Type".to_string(), 150000, None)
            .await;
        assert!(matches!(result, Err(ProcedureError::DatabaseError)));
    }

    #[tokio::test]
    async fn test_add_procedure_type_rejects_empty_name() {
        let service = ProcedureTypeService::new(
            Arc::new(MockProcedureTypeRepository::new()),
            Arc::new(EventBus::new()),
        );
        let result = service
            .add_procedure_type("   ".to_string(), 100000, None)
            .await;
        assert!(matches!(
            result,
            Err(ProcedureError::ProcedureTypeNameEmpty)
        ));
    }

    #[tokio::test]
    async fn test_add_procedure_type_rejects_negative_amount() {
        let service = ProcedureTypeService::new(
            Arc::new(MockProcedureTypeRepository::new()),
            Arc::new(EventBus::new()),
        );
        let result = service
            .add_procedure_type("Valid Name".to_string(), -1, None)
            .await;
        assert!(matches!(result, Err(ProcedureError::DefaultAmountNegative)));
    }

    #[tokio::test]
    async fn test_add_procedure_type_rejects_duplicate_name() {
        let service = ProcedureTypeService::new(
            Arc::new(proc_type_repo_with_existing("Consultation", "existing-id")),
            Arc::new(EventBus::new()),
        );
        let result = service
            .add_procedure_type("consultation".to_string(), 100000, None)
            .await;
        assert!(matches!(
            result,
            Err(ProcedureError::ProcedureTypeNameDuplicate)
        ));
    }

    #[tokio::test]
    async fn test_add_procedure_type_normalizes_empty_category() {
        let service = ProcedureTypeService::new(
            Arc::new(proc_type_repo_no_existing()),
            Arc::new(EventBus::new()),
        );
        let result = service
            .add_procedure_type("Test".to_string(), 100000, Some("  ".to_string()))
            .await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap().category, None);
    }

    #[tokio::test]
    async fn test_update_procedure_type_rejects_import_pdf() {
        let service = ProcedureTypeService::new(
            Arc::new(MockProcedureTypeRepository::new()),
            Arc::new(EventBus::new()),
        );
        let pt = ProcedureType::restore("import-pdf".to_string(), "Import".to_string(), 0, None);
        let result = service.update_procedure_type(raw(pt)).await;
        assert!(matches!(
            result,
            Err(ProcedureError::ReservedTypeNotMutable)
        ));
    }

    #[tokio::test]
    async fn test_update_procedure_type_rejects_duplicate_name() {
        let service = ProcedureTypeService::new(
            Arc::new(proc_type_repo_with_existing("Consultation", "other-id")),
            Arc::new(EventBus::new()),
        );
        let pt = ProcedureType::restore(
            "my-id".to_string(),
            "CONSULTATION".to_string(),
            100000,
            None,
        );
        let result = service.update_procedure_type(raw(pt)).await;
        assert!(matches!(
            result,
            Err(ProcedureError::ProcedureTypeNameDuplicate)
        ));
    }

    #[tokio::test]
    async fn update_procedure_type_refuses_a_blank_name_and_saves_nothing() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|id| {
            Ok(Some(ProcedureType::restore(
                id.to_string(),
                "Stored".to_string(),
                1,
                None,
            )))
        });
        mock.expect_update_procedure_type().never();
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let pt = ProcedureType::restore("my-id".to_string(), "  ".to_string(), 100000, None);

        let result = service.update_procedure_type(raw(pt)).await;

        assert!(matches!(
            result,
            Err(ProcedureError::ProcedureTypeNameEmpty)
        ));
    }

    #[tokio::test]
    async fn update_procedure_type_of_an_unknown_type_is_not_found() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|_| Ok(None));
        mock.expect_update_procedure_type().never();
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let pt = ProcedureType::restore("gone".to_string(), "Bilan".to_string(), 100000, None);

        let result = service.update_procedure_type(raw(pt)).await;

        assert!(matches!(
            result,
            Err(ProcedureError::ProcedureTypeNotFound { procedure_type_id }) if procedure_type_id == "gone"
        ));
    }

    #[tokio::test]
    async fn update_procedure_type_trims_the_name_it_saves() {
        let service = ProcedureTypeService::new(
            Arc::new(proc_type_repo_no_existing()),
            Arc::new(EventBus::new()),
        );
        let pt = ProcedureType::restore("my-id".to_string(), " Bilan ".to_string(), 100000, None);

        let saved = service
            .update_procedure_type(raw(pt))
            .await
            .expect("a padded name is valid input");

        assert_eq!(saved.name, "Bilan");
    }

    #[tokio::test]
    async fn test_update_procedure_type_allows_same_name_same_id() {
        let service = ProcedureTypeService::new(
            Arc::new(proc_type_repo_with_existing("Consultation", "my-id")),
            Arc::new(EventBus::new()),
        );
        let pt = ProcedureType::restore(
            "my-id".to_string(),
            "Consultation".to_string(),
            100000,
            None,
        );
        let result = service.update_procedure_type(raw(pt)).await;
        assert!(result.is_ok());
    }

    /// `read_procedure_type` translates a `None` from the repository into a
    /// not-found error whose message references the requested id. Without this
    /// translation the API would silently return success on a missing id.
    #[tokio::test]
    async fn test_read_procedure_type_bails_when_not_found() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|_| Ok(None));
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let err = service
            .read_procedure_type("missing-id")
            .await
            .expect_err("missing id must surface as error");
        match err {
            ProcedureError::ProcedureTypeNotFound { procedure_type_id } => {
                assert_eq!(procedure_type_id, "missing-id");
            }
            other => panic!("expected ProcedureTypeNotFound, got {other:?}"),
        }
    }

    /// `read_procedure_type` returns the repository's type unchanged when found.
    #[tokio::test]
    async fn test_read_procedure_type_returns_type_when_found() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|id| {
            Ok(Some(ProcedureType::restore(
                id.to_string(),
                "Consultation".to_string(),
                100000,
                Some("Medical".to_string()),
            )))
        });
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service
            .read_procedure_type("type-1")
            .await
            .expect("read_procedure_type should succeed for a known id");
        assert_eq!(result.id, "type-1");
        assert_eq!(result.name, "Consultation");
        assert_eq!(result.default_amount, 100000);
    }

    /// `add_procedure_type` calls `find_by_name` BEFORE `create_procedure_type`.
    /// A `find_by_name` failure must short-circuit and never call `create`.
    #[tokio::test]
    async fn test_add_procedure_type_does_not_create_when_find_by_name_fails() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_find_by_name()
            .returning(|_| Err(anyhow!("Mock repository error")));
        // mockall enforces .times(0) at drop; no .returning() needed.
        mock.expect_create_procedure_type().times(0);
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service
            .add_procedure_type("Test".to_string(), 100000, None)
            .await;
        assert!(result.is_err());
    }

    // --- ProcedureService ---

    use crate::context::procedure::MockProcedureRepository;

    fn make_mock_proc_repo() -> MockProcedureRepository {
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
                Procedure::new(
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
                .map_err(Into::into)
            },
        );
        mock.expect_update_procedure().returning(Ok);
        mock.expect_delete_procedure().returning(|_| Ok(true));
        mock.expect_has_blocking_procedures_in_month()
            .returning(|_| Ok(false));
        mock
    }

    #[tokio::test]
    async fn test_procedure_service_create_procedure_succeeds() {
        let service =
            ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
        let result = service
            .create_procedure(
                "patient-1".to_string(),
                None,
                "type-1".to_string(),
                chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                10000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_procedure_service_delete_succeeds() {
        let service =
            ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
        assert!(service.delete_procedure("proc-1").await.is_ok());
    }

    #[tokio::test]
    async fn test_procedure_service_has_blocking_returns_false() {
        let service =
            ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
        assert!(!service
            .has_blocking_procedures_in_month("2026-01")
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn test_procedure_service_update_procedure_succeeds() {
        let service =
            ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
        let p = Procedure::new(
            "p1".to_string(),
            None,
            "t1".to_string(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::None,
        )
        .unwrap();
        let result = service.update_procedure(p).await;
        assert!(result.is_ok());
    }

    // ------------------------------------------------------------------
    // ProcedureTypeService — repo-failure branch coverage.
    // Invariant: every `map_err` arm maps a repository `anyhow::Error` to
    // `ProcedureError::DatabaseError` and never leaks the raw error.
    // ------------------------------------------------------------------

    #[tokio::test]
    async fn read_all_procedure_types_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_all_procedure_types()
            .returning(|| Err(anyhow!("conn refused")));
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service.read_all_procedure_types().await;
        assert!(matches!(result, Err(ProcedureError::DatabaseError)));
    }

    #[tokio::test]
    async fn read_procedure_type_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service.read_procedure_type("any-id").await;
        assert!(matches!(result, Err(ProcedureError::DatabaseError)));
    }

    #[tokio::test]
    async fn add_procedure_type_translates_find_by_name_failure_to_database_error() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_find_by_name()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service
            .add_procedure_type("Consultation".to_string(), 100_000, None)
            .await;
        assert!(matches!(result, Err(ProcedureError::DatabaseError)));
    }

    #[tokio::test]
    async fn update_procedure_type_translates_find_by_name_failure_to_database_error() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|id| {
            Ok(Some(ProcedureType::restore(
                id.to_string(),
                "Stored".to_string(),
                1,
                None,
            )))
        });
        mock.expect_find_by_name()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let pt = ProcedureType::restore(
            "pt-1".to_string(),
            "Consultation".to_string(),
            100_000,
            None,
        );
        let result = service.update_procedure_type(raw(pt)).await;
        assert!(matches!(result, Err(ProcedureError::DatabaseError)));
    }

    #[tokio::test]
    async fn update_procedure_type_translates_update_failure_to_database_error() {
        let mut mock = MockProcedureTypeRepository::new();
        mock.expect_read_procedure_type().returning(|id| {
            Ok(Some(ProcedureType::restore(
                id.to_string(),
                "Stored".to_string(),
                1,
                None,
            )))
        });
        mock.expect_find_by_name().returning(|_| Ok(None));
        mock.expect_update_procedure_type()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureTypeService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let pt = ProcedureType::restore(
            "pt-1".to_string(),
            "Consultation".to_string(),
            100_000,
            None,
        );
        let result = service.update_procedure_type(raw(pt)).await;
        assert!(matches!(result, Err(ProcedureError::DatabaseError)));
    }

    // ------------------------------------------------------------------
    // ProcedureService (Procedure aggregate) — repo-failure branch coverage.
    // Invariant: every method maps a repository `anyhow::Error` to
    // `ProcedureError::DatabaseError` and never leaks the raw error.
    // Naming note: these match the sibling repo-failure tests
    // (`*_translates_repo_failure_to_database_error`, no `test_` prefix) — the
    // module's established style for error-translation tests.
    // ------------------------------------------------------------------

    fn make_proc() -> Procedure {
        Procedure::new(
            "p1".to_string(),
            None,
            "t1".to_string(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::None,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn pro_340_a_procedure_deleted_before_its_write_off_is_stored_is_not_found() {
        let awaiting = Procedure::new(
            "p1".to_string(),
            None,
            "t1".to_string(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            45_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .unwrap();
        let id = awaiting.id.clone();
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_procedure()
            .returning(move |_| Ok(Some(awaiting.clone())));
        mock.expect_update_write_off().returning(|_| Ok(false));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));

        let refused = service
            .write_off_procedure(&id, chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap())
            .await;

        assert!(matches!(
            refused,
            Err(ProcedureError::ProcedureNotFound { procedure_id }) if procedure_id == id
        ));
    }

    #[tokio::test]
    async fn procedure_read_procedure_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_procedure()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        assert!(matches!(
            service.read_procedure("any").await,
            Err(ProcedureError::DatabaseError)
        ));
    }

    #[tokio::test]
    async fn test_pro_333_a_refused_period_reads_no_procedure() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_all_procedures().never();
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));

        let refused = service.read_unpaid_procedures("2026-05", "2026-03").await;

        assert!(matches!(refused, Err(ProcedureError::UnpaidPeriodInvalid)));
    }

    #[tokio::test]
    async fn test_pro_330_a_failed_read_of_the_unpaid_procedures_is_a_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_all_procedures()
            .returning(|| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));

        let failed = service.read_unpaid_procedures("2026-03", "2026-05").await;

        assert!(matches!(failed, Err(ProcedureError::DatabaseError)));
    }

    #[tokio::test]
    async fn procedure_read_all_procedures_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_all_procedures()
            .returning(|| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        assert!(matches!(
            service.read_all_procedures().await,
            Err(ProcedureError::DatabaseError)
        ));
    }

    #[tokio::test]
    async fn procedure_read_procedures_by_ids_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_procedures_by_ids()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        assert!(matches!(
            service.read_procedures_by_ids(vec!["a".to_string()]).await,
            Err(ProcedureError::DatabaseError)
        ));
    }

    #[tokio::test]
    async fn procedure_read_procedures_by_patient_id_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_read_procedures_by_patient_id()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        assert!(matches!(
            service.read_procedures_by_patient_id("pat-1").await,
            Err(ProcedureError::DatabaseError)
        ));
    }

    #[tokio::test]
    async fn procedure_create_procedure_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_create_procedure()
            .returning(|_, _, _, _, _, _, _, _, _, _| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service
            .create_procedure(
                "patient-1".to_string(),
                None,
                "type-1".to_string(),
                chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                10000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await;
        assert!(matches!(result, Err(ProcedureError::DatabaseError)));
    }

    #[tokio::test]
    async fn procedure_update_procedure_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_update_procedure()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        assert!(matches!(
            service.update_procedure(make_proc()).await,
            Err(ProcedureError::DatabaseError)
        ));
    }

    #[tokio::test]
    async fn procedure_delete_procedure_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_delete_procedure()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        assert!(matches!(
            service.delete_procedure("proc-1").await,
            Err(ProcedureError::DatabaseError)
        ));
    }

    #[tokio::test]
    async fn procedure_find_unpaid_by_fund_translates_repo_failure_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_find_unpaid_by_fund()
            .returning(|_| Err(anyhow!("conn refused")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
        assert!(matches!(
            service.find_unpaid_by_fund("fund-1").await,
            Err(ProcedureError::DatabaseError)
        ));
    }

    #[tokio::test]
    async fn update_procedures_batch_repo_error_maps_to_database_error() {
        let mut mock = MockProcedureRepository::new();
        mock.expect_update_batch()
            .returning(|_| Err(anyhow!("db down")));
        let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));

        let result = service.update_procedures_batch(vec![], true).await;

        assert!(
            matches!(result, Err(ProcedureError::DatabaseError)),
            "got {result:?}"
        );
    }

    /// PRO-030 — a deletion publishes `ProcedureUpdated`; one a record refuses, none.
    #[tokio::test]
    async fn test_588_pro_030_a_deletion_signals_and_a_refused_one_does_not() {
        for (deleted, events) in [(true, 1), (false, 0)] {
            let mut repo = MockProcedureRepository::new();
            repo.expect_delete_procedure()
                .returning(move |_| Ok(deleted));
            let bus = Arc::new(EventBus::new());
            let mut changed = bus.subscribe::<ProcedureUpdated>().expect("subscribe");
            let service = ProcedureService::new(Arc::new(repo), bus);

            let answer = service.delete_procedure("proc-1").await.expect("delete");

            assert_eq!(answer, deleted);
            let mut received = 0;
            while changed.try_recv().is_ok() {
                received += 1;
            }
            assert_eq!(received, events, "deleted: {deleted}");
        }
    }
}
