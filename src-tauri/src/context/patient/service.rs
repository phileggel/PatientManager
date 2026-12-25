use std::sync::Arc;

use crate::{
    context::patient::*,
    shared::{
        event_bus::{EventBus, PatientUpdated},
        logger::BACKEND,
    },
};

/// Application service for patient operations
///
/// Handles business logic and coordinates between API and repository layers.
/// Depends on PatientRepository trait, not concrete implementations.
pub struct PatientService {
    repository: Arc<dyn PatientRepository>,
    event_bus: Arc<EventBus>,
}

impl PatientService {
    /// Create a new patient service
    pub fn new(repository: Arc<dyn PatientRepository>, event_bus: Arc<EventBus>) -> Self {
        PatientService {
            repository,
            event_bus,
        }
    }

    /// Record a patient typed by hand: never anonymous (PAT-020).
    pub async fn create_patient(
        &self,
        name: Option<String>,
        ssn: Option<String>,
    ) -> Result<Patient, PatientError> {
        let patient = Patient::new(false, name, ssn)?;
        if let Some(ssn) = &patient.ssn {
            self.refuse_held_ssn(ssn, &patient.id).await?;
        }

        let result = self.repository.create_patient(patient).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "create_patient: repository failed");
            PatientError::DatabaseError
        })?;
        let _ = self.event_bus.publish::<PatientUpdated>(PatientUpdated);
        Ok(result)
    }

    /// Get a single patient by ID
    pub async fn read_patient(&self, id: &str) -> Result<Option<Patient>, PatientError> {
        self.repository.read_patient(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_patient: repository failed");
            PatientError::DatabaseError
        })
    }

    /// The patients of these ids, in no order; an unknown id is left out.
    pub async fn read_patients_by_ids(&self, ids: &[String]) -> Result<Vec<Patient>, PatientError> {
        self.repository.read_patients_by_ids(ids).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_patients_by_ids: repository failed");
            PatientError::DatabaseError
        })
    }

    /// The patients holding any of these SSNs, in one read (BE-28).
    pub async fn find_patients_by_ssns(
        &self,
        ssns: &[String],
    ) -> Result<Vec<Patient>, PatientError> {
        self.repository.find_patients_by_ssns(ssns).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "find_patients_by_ssns: repository failed");
            PatientError::DatabaseError
        })
    }

    /// Get a patient by SSN
    pub async fn find_patient_by_ssn(&self, ssn: &str) -> Result<Option<Patient>, PatientError> {
        self.repository.find_patient_by_ssn(ssn).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "find_patient_by_ssn: repository failed");
            PatientError::DatabaseError
        })
    }

    /// Look up a patient by name (case-insensitive). SSN-bearing rows win
    /// over blank-SSN rows when multiple names match. See EXI-080.
    pub async fn find_patient_by_name(&self, name: &str) -> Result<Option<Patient>, PatientError> {
        self.repository.find_patient_by_name(name).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "find_patient_by_name: repository failed");
            PatientError::DatabaseError
        })
    }

    /// Get all patients
    pub async fn get_all_patients(&self) -> Result<Vec<Patient>, PatientError> {
        self.repository.read_all_patients().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "get_all_patients: repository failed");
            PatientError::DatabaseError
        })
    }

    /// Save a user's edit of a patient's name and SSN (the `update_patient`
    /// command). The stored patient decides what the edit becomes
    /// (`Patient::edit`): nothing else of what the caller sent is written.
    pub async fn edit_patient(&self, patient: Patient) -> Result<Patient, PatientError> {
        let stored = self.read_patient(&patient.id).await?.ok_or_else(|| {
            tracing::warn!(target: BACKEND, patient_id = %patient.id, "edit_patient: no such patient");
            PatientError::PatientNotFound
        })?;
        let edited = stored.edit(patient.name, patient.ssn)?;
        if let Some(ssn) = edited.changed_ssn_from(&stored) {
            self.refuse_held_ssn(ssn, &stored.id).await?;
        }
        self.update_patient(edited).await
    }

    /// PAT-015 — refuses an SSN a patient other than this one holds.
    async fn refuse_held_ssn(&self, ssn: &str, patient_id: &str) -> Result<(), PatientError> {
        let holders = self.find_patients_by_ssns(&[ssn.to_string()]).await?;
        match other_ssn_holder(holders.iter().map(|holder| &holder.id), patient_id) {
            Some(holder_id) => {
                tracing::warn!(target: BACKEND, %holder_id, "refuse_held_ssn: SSN already used");
                Err(PatientError::SsnAlreadyUsed {
                    patient_id: holder_id.clone(),
                })
            }
            None => Ok(()),
        }
    }

    /// Write a patient as given: the tracking fields the procedure flows
    /// maintain. A user's edit goes through `edit_patient`.
    pub async fn update_patient(&self, patient: Patient) -> Result<Patient, PatientError> {
        let result = self.repository.update_patient(patient).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "update_patient: repository failed");
            PatientError::DatabaseError
        })?;
        let _ = self.event_bus.publish::<PatientUpdated>(PatientUpdated);
        Ok(result)
    }

    /// Tell listeners patients changed, after a unit of work that wrote them
    /// committed (ADR-003).
    pub fn notify_patients_updated(&self) {
        let _ = self.event_bus.publish::<PatientUpdated>(PatientUpdated);
    }

    /// PDU-030 — the dismissed pairs, smaller identifier first.
    pub async fn read_duplicate_dismissals(&self) -> Result<Vec<(String, String)>, PatientError> {
        self.repository
            .read_duplicate_dismissals()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "read_duplicate_dismissals: repository failed");
                PatientError::DatabaseError
            })
    }

    /// PDU-030 — record that two patients are different people. No event:
    /// no patient changes.
    pub async fn dismiss_duplicate(
        &self,
        first_id: &str,
        second_id: &str,
    ) -> Result<(), PatientError> {
        self.repository
            .save_duplicate_dismissal(first_id, second_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "dismiss_duplicate: repository failed");
                PatientError::DatabaseError
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::patient::test_helpers::make_patient_with_id;
    use crate::context::patient::MockPatientRepository;

    fn make_repo_ok() -> Arc<MockPatientRepository> {
        let mut mock = MockPatientRepository::new();
        mock.expect_create_patient().returning(|mut p| {
            p.id = "test-uuid-12345".to_string();
            Ok(p)
        });
        mock.expect_read_all_patients()
            .returning(|| Ok(vec![make_patient_with_id("test-id")]));
        mock.expect_read_patient()
            .returning(|_| Err(anyhow::anyhow!("Not implemented in mock")));
        mock.expect_update_patient().returning(Ok);
        mock.expect_find_patient_by_ssn().returning(|_| Ok(None));
        mock.expect_find_patient_by_name().returning(|_| Ok(None));
        Arc::new(mock)
    }

    fn make_repo_fail() -> Arc<MockPatientRepository> {
        let mut mock = MockPatientRepository::new();
        mock.expect_create_patient()
            .returning(|_| Err(anyhow::anyhow!("Mock repository error")));
        mock.expect_read_all_patients()
            .returning(|| Err(anyhow::anyhow!("Mock repository error")));
        mock.expect_read_patient()
            .returning(|_| Err(anyhow::anyhow!("Mock repository error")));
        mock.expect_update_patient()
            .returning(|_| Err(anyhow::anyhow!("Update failed")));
        mock.expect_find_patient_by_ssn()
            .returning(|_| Err(anyhow::anyhow!("Mock repository error")));
        mock.expect_find_patient_by_name()
            .returning(|_| Err(anyhow::anyhow!("Mock repository error")));
        Arc::new(mock)
    }

    #[tokio::test]
    async fn test_add_patient_with_name_success() {
        let repo = make_repo_ok();
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(repo, event_bus);

        let result = service
            .create_patient(Some("Marie Dupont".to_string()), None)
            .await;

        assert!(result.is_ok());
        let patient = result.unwrap();
        assert_eq!(patient.name, Some("Marie Dupont".to_string()));
        assert_eq!(patient.id, "test-uuid-12345");
    }

    #[tokio::test]
    async fn test_add_patient_repository_error_propagates() {
        let repo = make_repo_fail();
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(repo, event_bus);

        let result = service
            .create_patient(Some("Marie Dupont".to_string()), None)
            .await;

        assert!(matches!(result, Err(PatientError::DatabaseError)));
    }

    #[tokio::test]
    async fn test_get_all_patients_success() {
        let repo = make_repo_ok();
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(repo, event_bus);

        let result = service.get_all_patients().await;

        assert!(result.is_ok());
        let patients = result.unwrap();
        assert_eq!(patients.len(), 1);
        assert_eq!(patients[0].name, Some("Marie Dupont".to_string()));
    }

    #[tokio::test]
    async fn test_get_all_patients_repository_error() {
        let mut mock = MockPatientRepository::new();
        mock.expect_read_all_patients()
            .returning(|| Err(anyhow::anyhow!("Database error")));

        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(Arc::new(mock), event_bus);
        let result = service.get_all_patients().await;

        assert!(matches!(result, Err(PatientError::DatabaseError)));
    }

    // --- read_patient ---

    #[tokio::test]
    async fn read_patient_returns_patient_from_repository() {
        let mut mock = MockPatientRepository::new();
        mock.expect_read_patient()
            .returning(|id| Ok(Some(make_patient_with_id(id))));
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(Arc::new(mock), event_bus);
        let result = service.read_patient("patient-42").await.unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap().id, "patient-42");
    }

    // --- find_patient_by_ssn ---

    #[tokio::test]
    async fn find_patient_by_ssn_returns_none_when_not_found() {
        let repo = make_repo_ok();
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(repo, event_bus);
        let result = service.find_patient_by_ssn("1234567890123").await.unwrap();
        assert!(result.is_none());
    }

    // --- find_patient_by_name ---

    #[tokio::test]
    async fn find_patient_by_name_returns_none_when_not_found() {
        let repo = make_repo_ok();
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(repo, event_bus);
        let result = service.find_patient_by_name("Marie Dupont").await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn find_patient_by_name_propagates_repository_match() {
        let mut mock = MockPatientRepository::new();
        mock.expect_find_patient_by_name()
            .returning(|_| Ok(Some(make_patient_with_id("patient-77"))));
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(Arc::new(mock), event_bus);
        let result = service.find_patient_by_name("Marie Dupont").await.unwrap();
        assert_eq!(result.map(|p| p.id), Some("patient-77".to_string()));
    }

    // --- edit_patient ---

    fn stored_patient() -> Patient {
        Patient::restore(
            "patient-42".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            Some("1234567890123".to_string()),
            None,
            None,
            None,
            Some(4200),
        )
    }

    fn service_with_stored(patient: Option<Patient>, saves: usize) -> PatientService {
        let mut mock = MockPatientRepository::new();
        mock.expect_read_patient()
            .returning(move |_| Ok(patient.clone()));
        mock.expect_update_patient().times(saves).returning(Ok);
        PatientService::new(Arc::new(mock), Arc::new(EventBus::new()))
    }

    #[tokio::test]
    async fn edit_patient_refuses_an_invalid_ssn_and_saves_nothing() {
        let service = service_with_stored(Some(stored_patient()), 0);
        let mut edit = stored_patient();
        edit.ssn = Some("12345".to_string());

        let result = service.edit_patient(edit).await;

        assert!(matches!(result, Err(PatientError::InvalidSsn)));
    }

    #[tokio::test]
    async fn edit_patient_saves_the_name_and_ssn_onto_the_stored_patient() {
        let service = service_with_stored(Some(stored_patient()), 1);
        let mut edit = stored_patient();
        edit.name = Some(" Marie Durand ".to_string());
        edit.latest_procedure_amount = Some(1); // a stale copy from the screen

        let saved = service.edit_patient(edit).await.unwrap();

        assert_eq!(saved.name.as_deref(), Some("Marie Durand"));
        assert_eq!(saved.latest_procedure_amount, Some(4200));
    }

    #[tokio::test]
    async fn pat_033_edit_patient_of_an_unknown_patient_is_not_found() {
        let service = service_with_stored(None, 0);

        let result = service.edit_patient(stored_patient()).await;

        assert!(matches!(result, Err(PatientError::PatientNotFound)));
    }

    /// The outcome of adding, then of editing, and how many events each raised.
    async fn events_raised(name: &str) -> [(bool, usize); 2] {
        let mut mock = MockPatientRepository::new();
        mock.expect_create_patient().returning(Ok);
        mock.expect_read_patient()
            .returning(|_| Ok(Some(stored_patient())));
        mock.expect_find_patients_by_ssns()
            .returning(|_| Ok(vec![]));
        mock.expect_update_patient().returning(Ok);
        let bus = Arc::new(EventBus::new());
        let mut events = bus.subscribe::<PatientUpdated>().unwrap();
        let service = PatientService::new(Arc::new(mock), bus);

        let mut edit = stored_patient();
        edit.name = Some(name.to_string());
        let added = service.create_patient(edit.name.clone(), None).await;
        let on_add = std::iter::from_fn(|| events.try_recv().ok()).count();
        let edited = service.edit_patient(edit).await;
        let on_edit = std::iter::from_fn(|| events.try_recv().ok()).count();
        [(added.is_ok(), on_add), (edited.is_ok(), on_edit)]
    }

    #[tokio::test]
    async fn pat_051_an_add_and_an_edit_that_changes_nothing_raise_one_event_each() {
        assert_eq!(events_raised("Marie Dupont").await, [(true, 1), (true, 1)]);
    }

    #[tokio::test]
    async fn pat_050_a_refused_add_or_edit_raises_no_event() {
        assert_eq!(events_raised(" ").await, [(false, 0), (false, 0)]);
    }

    #[tokio::test]
    async fn pat_050_a_failed_search_of_the_ssn_or_a_holder_saves_nothing() {
        for holder in [None, Some(make_patient_with_id("claire"))] {
            let mut mock = MockPatientRepository::new();
            mock.expect_create_patient().never();
            mock.expect_update_patient().never();
            mock.expect_read_patient()
                .returning(|_| Ok(Some(stored_patient())));
            let found = holder.clone();
            mock.expect_find_patients_by_ssns().returning(move |_| {
                let holder = found
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("conn refused"))?;
                Ok(vec![holder])
            });
            let bus = Arc::new(EventBus::new());
            let mut events = bus.subscribe::<PatientUpdated>().unwrap();
            let service = PatientService::new(Arc::new(mock), bus);
            let mut edit = stored_patient();
            edit.ssn = Some("2234567890123".to_string());

            let added = service
                .create_patient(edit.name.clone(), edit.ssn.clone())
                .await;
            let edited = service.edit_patient(edit).await;

            for result in [added, edited] {
                match holder {
                    None => assert!(matches!(result, Err(PatientError::DatabaseError))),
                    Some(_) => assert!(matches!(
                        result,
                        Err(PatientError::SsnAlreadyUsed { patient_id }) if patient_id == "claire"
                    )),
                }
            }
            assert!(events.try_recv().is_err());
        }
    }

    // --- update_patient ---

    #[tokio::test]
    async fn update_patient_returns_updated_patient() {
        let repo = make_repo_ok();
        let event_bus = Arc::new(EventBus::new());
        let service = PatientService::new(repo, event_bus);
        let patient = make_patient_with_id("patient-42");
        let updated = service.update_patient(patient.clone()).await.unwrap();
        assert_eq!(updated.id, "patient-42");
    }

    // ------------------------------------------------------------------
    // Repo-failure branch coverage: every `map_err` arm in PatientService
    // translates an `anyhow::Error` from the repository into
    // `PatientError::DatabaseError`. Existing tests cover the well-known
    // create/get/delete arms; these close the read / find_by_ssn /
    // find_by_name / update arms.
    // ------------------------------------------------------------------

    #[tokio::test]
    async fn read_patient_translates_repo_failure_to_database_error() {
        let mut mock = MockPatientRepository::new();
        mock.expect_read_patient()
            .returning(|_| Err(anyhow::anyhow!("conn refused")));
        let service = PatientService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service.read_patient("any-id").await;
        assert!(matches!(result, Err(PatientError::DatabaseError)));
    }

    #[tokio::test]
    async fn find_patient_by_ssn_translates_repo_failure_to_database_error() {
        let mut mock = MockPatientRepository::new();
        mock.expect_find_patient_by_ssn()
            .returning(|_| Err(anyhow::anyhow!("conn refused")));
        let service = PatientService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service.find_patient_by_ssn("1234567890123").await;
        assert!(matches!(result, Err(PatientError::DatabaseError)));
    }

    #[tokio::test]
    async fn find_patient_by_name_translates_repo_failure_to_database_error() {
        let mut mock = MockPatientRepository::new();
        mock.expect_find_patient_by_name()
            .returning(|_| Err(anyhow::anyhow!("conn refused")));
        let service = PatientService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let result = service.find_patient_by_name("Marie Dupont").await;
        assert!(matches!(result, Err(PatientError::DatabaseError)));
    }

    #[tokio::test]
    async fn update_patient_translates_repo_failure_to_database_error() {
        let mut mock = MockPatientRepository::new();
        mock.expect_update_patient()
            .returning(|_| Err(anyhow::anyhow!("conn refused")));
        let service = PatientService::new(Arc::new(mock), Arc::new(EventBus::new()));
        let patient = make_patient_with_id("p-1");
        let result = service.update_patient(patient).await;
        assert!(matches!(result, Err(PatientError::DatabaseError)));
    }
}
