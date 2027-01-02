use super::*;
use crate::context::fund::{FundPaymentGroupStatus, MockFundRepository};
use anyhow::anyhow;

fn fund_repo_create_ok() -> MockFundRepository {
    let mut mock = MockFundRepository::new();
    mock.expect_read_all_funds().returning(|| Ok(vec![]));
    mock.expect_create_fund()
        .returning(|fund_identifier, fund_name| {
            Ok(Fund::restore(
                "test-fund-id-12345".to_string(),
                fund_identifier.to_string(),
                fund_name.to_string(),
            ))
        });
    mock
}

fn fund_repo_read_all_ok() -> MockFundRepository {
    let mut mock = MockFundRepository::new();
    mock.expect_read_all_funds().returning(|| {
        Ok(vec![
            Fund::restore("f1".into(), "75".into(), "CPAM 75".into()),
            Fund::restore("f2".into(), "93".into(), "CPAM 93".into()),
        ])
    });
    mock
}

fn fund_repo_failing() -> MockFundRepository {
    let mut mock = MockFundRepository::new();
    mock.expect_read_all_funds()
        .returning(|| Err(anyhow!("Mock repository error")));
    mock
}

#[tokio::test]
async fn test_add_fund_success() {
    let service = FundService::new(Arc::new(fund_repo_create_ok()), Arc::new(EventBus::new()));

    let result = service
        .create_fund("FUND-001".to_string(), "Healthcare Fund".to_string())
        .await;

    assert!(result.is_ok());
    let fund = result.unwrap();
    assert_eq!(fund.fund_identifier, "FUND-001");
    assert_eq!(fund.name, "Healthcare Fund");
}

#[tokio::test]
async fn test_debt_039_add_fund_with_an_identifier_in_use_is_refused_by_name() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_all_funds().returning(|| {
        Ok(vec![Fund::restore(
            "f1".into(),
            "75".into(),
            "CPAM 75".into(),
        )])
    });
    // Never reached: the refusal comes before the write.
    mock.expect_create_fund().never();
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service
        .create_fund(" 75 ".to_string(), "Other".to_string())
        .await;

    assert!(matches!(result, Err(FundError::IdentifierAlreadyUsed)));
}

#[tokio::test]
async fn test_debt_039_update_fund_refuses_another_fund_identifier_and_keeps_its_own() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| {
        Ok(Some(Fund::restore(
            "f1".into(),
            "75".into(),
            "CPAM 75".into(),
        )))
    });
    mock.expect_read_all_funds().returning(|| {
        Ok(vec![
            Fund::restore("f1".into(), "75".into(), "CPAM 75".into()),
            Fund::restore("f2".into(), "93".into(), "CPAM 93".into()),
        ])
    });
    mock.expect_update_fund().returning(Ok);
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let onto_another = service
        .update_fund(Fund::restore("f1".into(), "93".into(), "CPAM 75".into()))
        .await;
    assert!(matches!(
        onto_another,
        Err(FundError::IdentifierAlreadyUsed)
    ));

    let renamed = service
        .update_fund(Fund::restore("f1".into(), "75".into(), "CPAM Paris".into()))
        .await
        .expect("a fund keeps its own identifier");
    assert_eq!(renamed.name, "CPAM Paris");
}

/// Edits the fund `id` of these recorded ones, giving it an identifier.
async fn edit_identifier(
    recorded: &[(&'static str, &'static str)],
    id: &str,
    identifier: &str,
) -> Result<Fund, FundError> {
    let funds: Vec<Fund> = recorded
        .iter()
        .map(|(id, identifier)| Fund::restore((*id).into(), (*identifier).into(), "Name".into()))
        .collect();
    let stored = funds.iter().find(|fund| fund.id == id).cloned();
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund()
        .returning(move |_| Ok(stored.clone()));
    mock.expect_read_all_funds()
        .returning(move || Ok(funds.clone()));
    mock.expect_update_fund().returning(Ok);
    FundService::new(Arc::new(mock), Arc::new(EventBus::new()))
        .update_fund(Fund::restore(id.into(), identifier.into(), "Name".into()))
        .await
}

#[tokio::test]
async fn pro_292b_an_edit_onto_another_spelling_of_another_fund_is_refused() {
    let recorded = [("f1", "MUTUELLE GENERALE"), ("f2", "75")];

    let edit = edit_identifier(&recorded, "f2", "Mutuelle générale").await;

    assert!(matches!(edit, Err(FundError::IdentifierAlreadyUsed)));
}

#[tokio::test]
async fn pro_292c_a_fund_recorded_twice_changes_its_spelling_but_never_takes_the_others() {
    let recorded = [("f1", "MUTUELLE GENERALE"), ("f2", "Mutuelle générale")];

    let respelled = edit_identifier(&recorded, "f2", "Mutuelle Générale")
        .await
        .expect("its own words");
    assert_eq!(respelled.fund_identifier, "Mutuelle Générale");

    let taken = edit_identifier(&recorded, "f2", "MUTUELLE GENERALE").await;
    assert!(matches!(taken, Err(FundError::IdentifierAlreadyUsed)));
}

#[tokio::test]
async fn test_add_fund_repository_error_propagates() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_all_funds().returning(|| Ok(vec![]));
    mock.expect_create_fund()
        .returning(|_, _| Err(anyhow!("Mock repository error")));
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service
        .create_fund("FUND-003".to_string(), "Fund".to_string())
        .await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

#[tokio::test]
async fn test_get_all_funds_propagates_repository_results() {
    let service = FundService::new(Arc::new(fund_repo_read_all_ok()), Arc::new(EventBus::new()));

    let result = service.read_all_funds().await.expect("read_all_funds");

    assert_eq!(result.len(), 2);
    assert_eq!(result[0].fund_identifier, "75");
    assert_eq!(result[0].name, "CPAM 75");
    assert_eq!(result[1].fund_identifier, "93");
    assert_eq!(result[1].name, "CPAM 93");
}

#[tokio::test]
async fn test_get_all_funds_repository_error_propagates() {
    let service = FundService::new(Arc::new(fund_repo_failing()), Arc::new(EventBus::new()));

    let result = service.read_all_funds().await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

// --- FundPaymentService ---

use crate::context::fund::MockFundPaymentRepository;

fn make_payment_repo_ok() -> MockFundPaymentRepository {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_read_all_groups().returning(|| Ok(vec![]));
    mock.expect_read_group().returning(|id| {
        Ok(Some(FundPaymentGroup::restore(
            id.to_string(),
            "fund-1".to_string(),
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec![],
            FundPaymentGroupStatus::Active,
            crate::context::fund::GroupOrigin::Payment,
        )))
    });
    mock.expect_find_equal_group_ids()
        .returning(|_, _, _| Ok(vec![]));
    mock.expect_update_group_status().returning(|_, _| Ok(()));
    mock
}

#[tokio::test]
async fn fund_payment_service_read_all_groups_returns_empty() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    let result = service.read_all_groups().await.unwrap();
    assert!(result.is_empty());
}

#[tokio::test]
async fn fund_payment_service_finds_no_equal_group() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    let result = service
        .find_equal_group_ids("fund-1", "2026-01-15", 10000)
        .await
        .unwrap();
    assert!(result.is_empty());
}

// --- FundService: uncovered paths ---
fn make_fund() -> Fund {
    Fund::restore("f1".into(), "93".into(), "CPAM 93".into())
}

#[tokio::test]
async fn fund_service_read_fund_delegates_to_repo() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| {
        Ok(Some(Fund::restore(
            "f1".into(),
            "93".into(),
            "CPAM 93".into(),
        )))
    });
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));
    let result = service.read_fund("f1").await.unwrap();
    assert!(result.is_some());
}

#[tokio::test]
async fn fund_service_update_fund_returns_updated() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| Ok(Some(make_fund())));
    mock.expect_read_all_funds().returning(|| Ok(vec![]));
    mock.expect_update_fund().returning(Ok);
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));
    let result = service.update_fund(make_fund()).await.unwrap();
    assert_eq!(result.id, "f1");
}

#[tokio::test]
async fn update_fund_refuses_empty_fields_and_saves_nothing() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| Ok(Some(make_fund())));
    mock.expect_update_fund().never();
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));
    let edit = Fund::restore("f1".to_string(), " ".to_string(), "".to_string());

    let result = service.update_fund(edit).await;

    assert!(matches!(
        result,
        Err(FundError::FundInvalid { reasons }) if reasons.len() == 2
    ));
}

#[tokio::test]
async fn update_fund_of_an_unknown_fund_is_not_found() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| Ok(None));
    mock.expect_update_fund().never();
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.update_fund(make_fund()).await;

    assert!(matches!(result, Err(FundError::FundNotFound)));
}

#[tokio::test]
async fn create_fund_refuses_empty_fields_with_their_reasons() {
    let mut mock = MockFundRepository::new();
    mock.expect_create_fund().never();
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.create_fund("75".to_string(), " ".to_string()).await;

    assert!(matches!(
        result,
        Err(FundError::FundInvalid { reasons }) if reasons.len() == 1
    ));
}

#[tokio::test]
async fn fund_payment_service_read_group_returns_some() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    let result = service.read_group("group-1").await.unwrap();
    assert!(result.is_some());
}

// --- DatabaseError translation arms ---
// Each service method translates a repository failure into
// `FundError::DatabaseError` via `.map_err(…)`. These tests exercise the
// `Err` branch of every such closure not already covered above.

#[tokio::test]
async fn fund_service_read_fund_repository_error_translates_to_database_error() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund()
        .returning(|_| Err(anyhow!("Mock repository error")));
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.read_fund("f1").await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

#[tokio::test]
async fn a_fund_is_not_created_when_the_recorded_ones_cannot_be_read() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_all_funds()
        .returning(|| Err(anyhow!("Mock repository error")));
    mock.expect_create_fund().never();
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service
        .create_fund("93".to_string(), "CPAM 93".to_string())
        .await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

#[tokio::test]
async fn fund_service_update_fund_repository_error_translates() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| Ok(Some(make_fund())));
    mock.expect_read_all_funds().returning(|| Ok(vec![]));
    mock.expect_update_fund()
        .returning(|_| Err(anyhow!("Mock repository error")));
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.update_fund(make_fund()).await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

#[tokio::test]
async fn fund_payment_service_read_all_groups_repository_error_translates() {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_read_all_groups()
        .returning(|| Err(anyhow!("Mock repository error")));
    let service = FundPaymentService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.read_all_groups().await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

#[tokio::test]
async fn fund_payment_service_read_groups_repository_error_translates() {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_read_groups()
        .returning(|_| Err(anyhow!("Mock repository error")));
    let service = FundPaymentService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.read_groups(&["group-1".to_string()]).await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

#[tokio::test]
async fn find_equal_group_ids_repo_error_maps_to_database_error() {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_find_equal_group_ids()
        .returning(|_, _, _| Err(anyhow!("db down")));
    let service = FundPaymentService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service
        .find_equal_group_ids("fund-1", "2026-01-15", 10000)
        .await;

    assert!(
        matches!(result, Err(FundError::DatabaseError)),
        "got {result:?}"
    );
}
