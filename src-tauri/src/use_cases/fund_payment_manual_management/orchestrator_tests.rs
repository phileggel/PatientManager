use super::*;

use crate::context::fund::MockFundPaymentRepository;
use crate::context::procedure::{MockProcedureRepository, ProcedureRepository};

/// Build an orchestrator wired with two repository mocks. Each test
/// configures only the methods it expects to hit — mockall panics on any
/// unconfigured call, which keeps the contract between orchestrator and
/// repositories explicit.
fn make_orchestrator(
    fund_payment_repo: MockFundPaymentRepository,
    procedure_repo: MockProcedureRepository,
) -> FundPaymentManualManagementOrchestrator {
    let bus = Arc::new(EventBus::new());
    let fund_payment_service = Arc::new(FundPaymentService::new(
        Arc::new(fund_payment_repo),
        bus.clone(),
    ));
    let procedure_repo_arc: Arc<dyn ProcedureRepository> = Arc::new(procedure_repo);
    let procedure_service = Arc::new(ProcedureService::new(procedure_repo_arc, bus.clone()));
    FundPaymentManualManagementOrchestrator::new(procedure_service, fund_payment_service, bus)
}

/// `get_group_edit_data` surfaces a domain error (not a panic) when the
/// group does not exist.
#[tokio::test]
async fn get_group_edit_data_not_found_returns_error() {
    let mut fund_payment_repo = MockFundPaymentRepository::new();
    fund_payment_repo
        .expect_read_group()
        .returning(|_| Ok(None));

    let orchestrator = make_orchestrator(fund_payment_repo, MockProcedureRepository::new());
    let result = orchestrator
        .get_group_edit_data("nonexistent-group", "nonexistent-fund")
        .await;
    assert!(
        matches!(
            result,
            Err(FundPaymentManualManagementError::Fund(
                FundError::PaymentGroupNotFound { .. }
            ))
        ),
        "expected PaymentGroupNotFound for nonexistent group, got: {result:?}"
    );
}

/// `update_group` surfaces a domain error (not a panic) when the group
/// does not exist.
#[tokio::test]
async fn update_group_not_found_returns_error() {
    let mut fund_payment_repo = MockFundPaymentRepository::new();
    fund_payment_repo
        .expect_read_group()
        .returning(|_| Ok(None));

    let orchestrator = make_orchestrator(fund_payment_repo, MockProcedureRepository::new());
    let result = orchestrator
        .update_group(
            "nonexistent-group".to_string(),
            "2026-01-15".to_string(),
            vec!["proc-1".to_string()],
        )
        .await;
    assert!(
        matches!(
            result,
            Err(FundPaymentManualManagementError::Fund(
                FundError::PaymentGroupNotFound { .. }
            ))
        ),
        "expected PaymentGroupNotFound for nonexistent group, got: {result:?}"
    );
}
