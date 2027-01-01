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
    let created = result.unwrap();
    assert_eq!(created.category, None);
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
    mock.expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    mock
}

#[tokio::test]
async fn test_procedure_service_create_procedure_succeeds() {
    let service = ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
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
    let service = ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
    assert!(service.delete_procedure("proc-1").await.is_ok());
}

#[tokio::test]
async fn test_procedure_service_finds_no_blocking_procedure() {
    let service = ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
    let months = ["2026-01".to_string()];
    let found = service.find_blocking_in_months(&months).await.unwrap();
    assert!(found.is_empty());
}

#[tokio::test]
async fn test_procedure_service_update_procedure_succeeds() {
    let service = ProcedureService::new(Arc::new(make_mock_proc_repo()), Arc::new(EventBus::new()));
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

/// The types answer; the procedures as `procedures` answers.
async fn yearly_metrics(
    types: anyhow::Result<Vec<ProcedureType>>,
    procedures: anyhow::Result<Vec<Procedure>>,
) -> Result<YearlyMetrics, ProcedureError> {
    let mut type_repo = MockProcedureTypeRepository::new();
    type_repo
        .expect_read_all_procedure_types()
        .return_once(move || types);
    let mut repo = MockProcedureRepository::new();
    repo.expect_read_all_procedures()
        .return_once(move || procedures);
    let bus = Arc::new(EventBus::new());
    let types = ProcedureTypeService::new(Arc::new(type_repo), bus.clone());
    ProcedureService::new(Arc::new(repo), bus)
        .read_yearly_metrics(&types)
        .await
}

#[tokio::test]
async fn test_426_the_yearly_metrics_carry_the_categories_of_the_types() {
    let care = ProcedureType::new("Visit".into(), 0, Some("Care".into())).unwrap();

    let metrics = yearly_metrics(Ok(vec![care]), Ok(vec![])).await.unwrap();

    assert_eq!(metrics.categories, [Some("Care".to_string())]);
}

#[tokio::test]
async fn test_426_a_failed_read_of_the_types_or_the_procedures_is_a_database_error() {
    for failed in [
        yearly_metrics(Err(anyhow!("conn refused")), Ok(vec![])).await,
        yearly_metrics(Ok(vec![]), Err(anyhow!("conn refused"))).await,
    ] {
        assert!(matches!(failed, Err(ProcedureError::DatabaseError)));
    }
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
async fn procedure_read_procedures_by_patient_ids_translates_repo_failure_to_database_error() {
    let mut mock = MockProcedureRepository::new();
    mock.expect_read_procedures_by_patient_ids()
        .returning(|_| Err(anyhow!("conn refused")));
    let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
    assert!(matches!(
        service
            .read_procedures_by_patient_ids(&["pat-1".to_string()])
            .await,
        Err(ProcedureError::DatabaseError)
    ));
}

#[tokio::test]
async fn pro_350_a_failed_read_of_the_day_is_a_database_error() {
    let mut mock = MockProcedureRepository::new();
    mock.expect_read_procedures_by_patient_id()
        .returning(|_| Err(anyhow!("conn refused")));
    let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
    let procedure = make_proc();

    let result = service.ensure_first_of_its_day(&procedure).await;

    assert!(matches!(result, Err(ProcedureError::DatabaseError)));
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
async fn procedure_find_created_by_fund_translates_repo_failure_to_database_error() {
    let mut mock = MockProcedureRepository::new();
    mock.expect_find_created_by_fund()
        .returning(|_| Err(anyhow!("conn refused")));
    let service = ProcedureService::new(Arc::new(mock), Arc::new(EventBus::new()));
    assert!(matches!(
        service.find_created_by_fund("fund-1").await,
        Err(ProcedureError::DatabaseError)
    ));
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
