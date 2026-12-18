use super::*;
use crate::context::fund::{FundPaymentGroupStatus, FundPaymentLine, MockFundRepository};
use anyhow::anyhow;

fn fund_repo_create_ok() -> MockFundRepository {
    let mut mock = MockFundRepository::new();
    mock.expect_find_fund_by_identifier()
        .returning(|_| Ok(None));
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
    mock.expect_find_fund_by_identifier()
        .returning(|_| Ok(None));
    mock.expect_create_fund()
        .returning(|_, _| Err(anyhow!("Mock repository error")));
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
    mock.expect_find_fund_by_identifier().returning(|_| {
        Ok(Some(Fund::restore(
            "f1".into(),
            "75".into(),
            "CPAM 75".into(),
        )))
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
    mock.expect_find_fund_by_identifier()
        .returning(|identifier| {
            Ok(match identifier {
                "75" => Some(Fund::restore("f1".into(), "75".into(), "CPAM 75".into())),
                "93" => Some(Fund::restore("f2".into(), "93".into(), "CPAM 93".into())),
                _ => None,
            })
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

#[tokio::test]
async fn test_add_fund_repository_error_propagates() {
    let service = FundService::new(Arc::new(fund_repo_failing()), Arc::new(EventBus::new()));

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
    mock.expect_create_group()
        .returning(|fund_id, payment_date, total_amount, procedure_ids| {
            let lines = procedure_ids
                .iter()
                .map(|id| FundPaymentLine::new("group-id".to_string(), id.clone()).unwrap())
                .collect();
            let date = chrono::NaiveDate::parse_from_str(&payment_date, "%Y-%m-%d").unwrap();
            Ok(FundPaymentGroup::restore(
                "group-id".to_string(),
                fund_id,
                date,
                total_amount,
                lines,
                FundPaymentGroupStatus::Active,
                crate::context::fund::GroupOrigin::Payment,
            ))
        });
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
    mock.expect_update_group().returning(Ok);
    mock.expect_delete_lines_by_group().returning(|_| Ok(()));
    mock.expect_create_lines().returning(Ok);
    mock.expect_delete_group().returning(|_| Ok(()));
    mock.expect_exists_group().returning(|_, _, _| Ok(false));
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
async fn fund_payment_service_create_group_success() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    let result = service
        .create_group(
            "fund-1".to_string(),
            "2026-01-15".to_string(),
            10000,
            vec![],
            false,
        )
        .await;
    assert!(result.is_ok());
    assert_eq!(result.unwrap().fund_id, "fund-1");
}

#[tokio::test]
async fn fund_payment_service_delete_group_success() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    assert!(service.delete_group("group-1".to_string()).await.is_ok());
}

#[tokio::test]
async fn fund_payment_service_exists_group_returns_false() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    let result = service
        .exists_group("fund-1", "2026-01-15", 10000)
        .await
        .unwrap();
    assert!(!result);
}

#[tokio::test]
async fn fund_payment_service_update_group_not_found_returns_error() {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_read_group().returning(|_| Ok(None));
    let service = FundPaymentService::new(Arc::new(mock), Arc::new(EventBus::new()));
    let result = service
        .update_group("g1".to_string(), "2026-01-15".to_string(), vec![], 10000)
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn fund_payment_service_update_group_success() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    let result = service
        .update_group(
            "group-1".to_string(),
            "2026-01-20".to_string(),
            vec!["p1".to_string()],
            20000,
        )
        .await;
    assert!(result.is_ok());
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
async fn fund_service_find_fund_by_identifier_delegates() {
    let mut mock = MockFundRepository::new();
    mock.expect_find_fund_by_identifier()
        .returning(|_| Ok(None));
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));
    assert!(service
        .find_fund_by_identifier("93")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn fund_service_update_fund_returns_updated() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| Ok(Some(make_fund())));
    mock.expect_find_fund_by_identifier()
        .returning(|_| Ok(None));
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
async fn fund_payment_service_delete_lines_by_group_delegates() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    assert!(service.delete_lines_by_group("group-1").await.is_ok());
}

#[tokio::test]
async fn fund_payment_service_read_group_returns_some() {
    let service =
        FundPaymentService::new(Arc::new(make_payment_repo_ok()), Arc::new(EventBus::new()));
    let result = service.read_group("group-1").await.unwrap();
    assert!(result.is_some());
}

/// The `is_silent = true` branch of `create_group` must succeed without
/// emitting a `FundPaymentGroupUpdated` event — that suppression IS the
/// invariant the silent flag exists for. A regression that drops the
/// `if !is_silent` guard would still pass an "is_ok()" smoke check.
#[tokio::test]
async fn fund_payment_service_create_group_silent_suppresses_event() {
    let event_bus = Arc::new(EventBus::new());
    let mut rx = event_bus.subscribe::<FundPaymentGroupUpdated>().unwrap();
    let service = FundPaymentService::new(Arc::new(make_payment_repo_ok()), event_bus);

    service
        .create_group(
            "fund-1".to_string(),
            "2026-01-15".to_string(),
            10000,
            vec![],
            true,
        )
        .await
        .expect("silent create_group should succeed");

    assert!(
        rx.try_recv().is_err(),
        "is_silent=true must NOT publish FundPaymentGroupUpdated"
    );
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
async fn fund_service_find_fund_by_identifier_repository_error_translates() {
    let mut mock = MockFundRepository::new();
    mock.expect_find_fund_by_identifier()
        .returning(|_| Err(anyhow!("Mock repository error")));
    let service = FundService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.find_fund_by_identifier("93").await;

    assert!(matches!(result, Err(FundError::DatabaseError)));
}

#[tokio::test]
async fn fund_service_update_fund_repository_error_translates() {
    let mut mock = MockFundRepository::new();
    mock.expect_read_fund().returning(|_| Ok(Some(make_fund())));
    mock.expect_find_fund_by_identifier()
        .returning(|_| Ok(None));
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
async fn create_group_repo_error_maps_to_database_error() {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_create_group()
        .returning(|_, _, _, _| Err(anyhow!("db down")));
    let service = FundPaymentService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service
        .create_group("fund-1".into(), "2026-01-15".into(), 10000, vec![], true)
        .await;

    assert!(
        matches!(result, Err(FundError::DatabaseError)),
        "got {result:?}"
    );
}

#[tokio::test]
async fn exists_group_repo_error_maps_to_database_error() {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_exists_group()
        .returning(|_, _, _| Err(anyhow!("db down")));
    let service = FundPaymentService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let result = service.exists_group("fund-1", "2026-01-15", 10000).await;

    assert!(
        matches!(result, Err(FundError::DatabaseError)),
        "got {result:?}"
    );
}
