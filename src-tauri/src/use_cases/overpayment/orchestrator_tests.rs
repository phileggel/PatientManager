use super::*;
use crate::context::bank::{
    BankAccount, BankAccountRepository, BankAccountType, BankEntry, MockBankAccountRepository,
    MockBankEntryLinkRepository, MockBankEntryRepository,
};
use crate::context::fund::{MockFundPaymentRepository, MockFundRepository};
use crate::context::procedure::{
    MockProcedureRefundRepository, MockProcedureRepository, ProcedureRefund, ProcedureStatus,
};
use crate::shared::event_bus::EventBus;
use crate::use_cases::overpayment::error::{
    OverpaymentError, OverpaymentInvalidReason, OverpaymentTask,
};
use crate::use_cases::overpayment::uow::OverpaymentOperation;
use chrono::NaiveDate;
use std::sync::Arc;

/// The transactions of a test that must write nothing: any write fails it.
struct NothingWritten;

/// Only the search for a source reads the funds (REF-251): any read here fails.
fn no_fund_read() -> Arc<FundService> {
    Arc::new(FundService::new(
        Arc::new(MockFundRepository::new()),
        Arc::new(EventBus::new()),
    ))
}

#[async_trait::async_trait]
impl OverpaymentTransactionManager for NothingWritten {
    async fn run(&self, _: OverpaymentOperation) -> anyhow::Result<()> {
        panic!("nothing is written here")
    }
}

// --- Mock repository builders ---
//
// Helpers replacing previously hand-rolled trait impls. mockall panics on
// an unconfigured method call — that matches the previous `unimplemented!()`
// semantics, so "must-not-be-called" methods are intentionally left out of
// the builder configuration.

/// `read_procedure` returns the captured option; mutating CRUD methods
/// echo their input. Other repo methods panic on call (matches the
/// previous ProcRepoReturns mock).
fn proc_repo_returns(proc_result: Option<Procedure>) -> MockProcedureRepository {
    let mut mock = MockProcedureRepository::new();
    mock.expect_read_all_procedures().returning(|| Ok(vec![]));
    mock.expect_read_procedure()
        .returning(move |_| Ok(proc_result.clone()));
    mock
}

fn fund_payment_repo_unimplemented() -> MockFundPaymentRepository {
    MockFundPaymentRepository::new()
}

fn bank_entry_repo_unimplemented() -> MockBankEntryRepository {
    MockBankEntryRepository::new()
}

fn bank_account_repo_unimplemented() -> MockBankAccountRepository {
    let mut mock = MockBankAccountRepository::new();
    // The bank-account service queries find_by_iban during
    // account update — match the previous mock's only non-unimplemented path.
    mock.expect_find_by_iban().returning(|_| Ok(None));
    mock
}

/// Bank-account repo where `read_account` returns `Ok(None)` — causes
/// `BankAccountService::read_account` to emit `BankError::BankAccountNotFound`.
fn bank_account_repo_returns_none() -> MockBankAccountRepository {
    let mut mock = MockBankAccountRepository::new();
    mock.expect_find_by_iban().returning(|_| Ok(None));
    mock.expect_read_account().returning(|_| Ok(None));
    mock
}

fn bank_entry_link_repo_unimplemented() -> MockBankEntryLinkRepository {
    MockBankEntryLinkRepository::new()
}

fn procedure_refund_repo_noop() -> MockProcedureRefundRepository {
    let mut mock = MockProcedureRefundRepository::new();
    mock.expect_find_by_source_procedure_id()
        .returning(|_| Ok(None));
    mock.expect_find_by_refund_procedure_id()
        .returning(|_| Ok(None));
    mock
}

fn bank_account_repo_returns_account() -> MockBankAccountRepository {
    let mut mock = MockBankAccountRepository::new();
    mock.expect_create_account().returning(Ok);
    mock.expect_read_all_accounts().returning(|| Ok(vec![]));
    mock.expect_read_account().returning(|id| {
        Ok(Some(BankAccount::restore(
            id.to_string(),
            "Test Account".to_string(),
            None,
        )))
    });
    mock.expect_find_by_iban().returning(|_| Ok(None));
    mock.expect_update_account().returning(Ok);
    mock.expect_delete_account().returning(|_| Ok(true));
    mock
}

/// `read_transfer` returns a canned negative-amount PatientCheck entry;
/// `update`/`delete`/`persist` echo their input.
fn bank_entry_repo_persist_ok() -> MockBankEntryRepository {
    let mut mock = MockBankEntryRepository::new();
    mock.expect_read_transfer().returning(|id| {
        Ok(Some(BankEntry::restore(
            id.to_string(),
            "2024-03-01".to_string(),
            -100_000,
            BankEntryType::PatientCheck,
            BankAccount::restore("account-1".to_string(), "Test Account".to_string(), None),
        )))
    });
    mock.expect_read_all_transfers().returning(|| Ok(vec![]));
    mock
}

/// Refund-repo that surfaces `record` from both `find_by_source_procedure_id`
/// and `find_by_refund_procedure_id`, and reports refund-group as true.
fn procedure_refund_repo_with_record(record: ProcedureRefund) -> MockProcedureRefundRepository {
    let mut mock = MockProcedureRefundRepository::new();
    let record_for_source = record.clone();
    mock.expect_find_by_source_procedure_id()
        .returning(move |_| Ok(Some(record_for_source.clone())));
    mock.expect_find_by_refund_procedure_id()
        .returning(move |_| Ok(Some(record.clone())));
    mock
}

fn make_orchestrator(proc_result: Option<Procedure>) -> OverpaymentOrchestrator {
    make_orchestrator_with(proc_result, procedure_refund_repo_noop())
}

/// The orchestrator of a source that has a refund.
fn make_refunded_orchestrator() -> OverpaymentOrchestrator {
    make_orchestrator_with(
        Some(fund_paid_procedure()),
        procedure_refund_repo_with_record(ProcedureRefund::restore(
            "refund-id-1".to_string(),
            "source-proc-1".to_string(),
            "refund-proc-1".to_string(),
            "group-1".to_string(),
            Some("transfer-1".to_string()),
            NaiveDate::from_ymd_opt(2024, 3, 1).unwrap(),
            None,
            ProcedureStatus::FundPaid,
        )),
    )
}

fn make_orchestrator_with(
    proc_result: Option<Procedure>,
    refund_repo: MockProcedureRefundRepository,
) -> OverpaymentOrchestrator {
    let event_bus = Arc::new(EventBus::new());
    let procedure_service = Arc::new(ProcedureService::new(
        Arc::new(proc_repo_returns(proc_result)),
        event_bus.clone(),
    ));
    let fund_payment_service = Arc::new(FundPaymentService::new(
        Arc::new(fund_payment_repo_unimplemented()),
        event_bus.clone(),
    ));
    let bank_account_repo: Arc<dyn BankAccountRepository> =
        Arc::new(bank_account_repo_unimplemented());
    let bank_transfer_service = Arc::new(BankEntryService::new(
        Arc::new(bank_entry_repo_unimplemented()),
        bank_account_repo.clone(),
        event_bus.clone(),
    ));
    let bank_account_service = Arc::new(BankAccountService::new(
        bank_account_repo,
        event_bus.clone(),
    ));
    OverpaymentOrchestrator::new(
        procedure_service,
        no_fund_read(),
        fund_payment_service,
        bank_transfer_service,
        bank_account_service,
        Arc::new(bank_entry_link_repo_unimplemented()),
        Arc::new(refund_repo),
        Arc::new(NothingWritten),
    )
}

fn fund_paid_procedure() -> Procedure {
    Procedure::restore(
        "source-proc-1".to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
        100_000,
        PaymentMethod::None,
        // Stage 1 set first (FPM-320), then Stage 2 confirmed below.
        // A FundPaid procedure always has both stages populated.
        Some(NaiveDate::from_ymd_opt(2024, 1, 5).unwrap()),
        Some(NaiveDate::from_ymd_opt(2024, 1, 10).unwrap()),
        Some(100_000),
        ProcedureStatus::FundPaid,
    )
}

/// The reasons of a REF-045 refusal.
fn refused(err: &OverpaymentError) -> Vec<OverpaymentInvalidReason> {
    match err {
        OverpaymentError::Task(OverpaymentTask::OverpaymentInvalid { reasons }) => reasons.clone(),
        other => panic!("expected OverpaymentInvalid, got {other:?}"),
    }
}

fn base_request() -> CreateOverpaymentRequest {
    CreateOverpaymentRequest {
        source_procedure_id: "source-proc-1".to_string(),
        refund_date: "2024-03-01".to_string(),
        transfer_type: "Check".to_string(),
        bank_account_id: "account-1".to_string(),
        reason: None,
    }
}

// --- create_overpayment validation tests ---

#[tokio::test]
async fn create_overpayment_source_procedure_not_found_returns_error() {
    let orchestrator = make_orchestrator(None);
    let err = orchestrator
        .create_overpayment(base_request())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            OverpaymentError::Task(OverpaymentTask::SourceProcedureNotFound { .. })
        ),
        "expected SourceProcedureNotFound, got: {err}"
    );
}

#[tokio::test]
async fn create_overpayment_wrong_status_returns_ref_010() {
    let created_proc = Procedure::restore(
        "source-proc-1".to_string(),
        "patient-1".to_string(),
        None,
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
        100_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    );
    let orchestrator = make_orchestrator(Some(created_proc));
    let err = orchestrator
        .create_overpayment(base_request())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            OverpaymentError::Task(OverpaymentTask::SourceNotRefundable)
        ),
        "expected SourceNotRefundable (REF-010), got: {err}"
    );
}

#[tokio::test]
async fn create_overpayment_a_date_that_does_not_exist_is_refused_ref_045() {
    let orchestrator = make_orchestrator(Some(fund_paid_procedure()));
    let mut req = base_request();
    req.refund_date = "not-a-date".to_string();
    let err = orchestrator.create_overpayment(req).await.unwrap_err();
    assert!(
        refused(&err) == [OverpaymentInvalidReason::DateInvalid],
        "expected DateInvalid (REF-045), got: {err}"
    );
}

#[tokio::test]
async fn create_overpayment_a_future_date_is_refused_ref_045() {
    let orchestrator = make_orchestrator(Some(fund_paid_procedure()));
    let mut req = base_request();
    req.refund_date = "2099-01-01".to_string();
    let err = orchestrator.create_overpayment(req).await.unwrap_err();
    assert!(
        refused(&err) == [OverpaymentInvalidReason::DateInFuture],
        "expected DateInFuture (REF-045), got: {err}"
    );
}

#[tokio::test]
async fn create_overpayment_a_date_before_the_payment_is_refused_ref_045() {
    let orchestrator = make_orchestrator(Some(fund_paid_procedure()));
    let mut req = base_request();
    req.refund_date = "2024-01-05".to_string(); // before confirmed_payment_date 2024-01-10
    let err = orchestrator.create_overpayment(req).await.unwrap_err();
    assert!(
        refused(&err) == [OverpaymentInvalidReason::DateBeforePayment],
        "expected DateBeforePayment (REF-045), got: {err}"
    );
}

/// The orchestrator of a `get_source_bank_account` read: `group` is the source's
/// fund group, `transfer` the transfer linked to it, `account` whether its account
/// still exists.
fn source_account_orchestrator(
    group: Option<&'static str>,
    transfer: Option<&'static str>,
    account: bool,
) -> OverpaymentOrchestrator {
    let event_bus = Arc::new(EventBus::new());
    let mut fund_repo = MockFundPaymentRepository::new();
    fund_repo
        .expect_find_group_id_by_procedure()
        .returning(move |_| Ok(group.map(str::to_string)));
    let mut link_repo = MockBankEntryLinkRepository::new();
    link_repo
        .expect_get_transfer_for_fund_group()
        .returning(move |_| Ok(transfer.map(str::to_string)));
    let account_repo: Arc<dyn BankAccountRepository> = Arc::new(if account {
        bank_account_repo_returns_account()
    } else {
        bank_account_repo_returns_none()
    });
    OverpaymentOrchestrator::new(
        Arc::new(ProcedureService::new(
            Arc::new(MockProcedureRepository::new()),
            event_bus.clone(),
        )),
        no_fund_read(),
        Arc::new(FundPaymentService::new(
            Arc::new(fund_repo),
            event_bus.clone(),
        )),
        Arc::new(BankEntryService::new(
            Arc::new(bank_entry_repo_persist_ok()),
            account_repo.clone(),
            event_bus.clone(),
        )),
        Arc::new(BankAccountService::new(account_repo, event_bus)),
        Arc::new(link_repo),
        Arc::new(MockProcedureRefundRepository::new()),
        Arc::new(NothingWritten),
    )
}

#[tokio::test]
async fn ref_075_the_source_account_comes_from_its_original_transfer() {
    let account = source_account_orchestrator(Some("group-1"), Some("transfer-1"), true)
        .get_source_bank_account("source-1")
        .await
        .unwrap();
    assert_eq!(account.as_deref(), Some("account-1"));
}

#[tokio::test]
async fn ref_075_a_source_without_a_group_or_a_transfer_resolves_to_nothing() {
    for orchestrator in [
        source_account_orchestrator(None, None, true),
        source_account_orchestrator(Some("group-1"), None, true),
    ] {
        let account = orchestrator
            .get_source_bank_account("source-1")
            .await
            .unwrap();
        assert_eq!(account, None);
    }
}

/// The orchestrator of a `get_source_bank_account` read, on the given repositories.
fn source_lookup_orchestrator(
    fund_repo: MockFundPaymentRepository,
    link_repo: MockBankEntryLinkRepository,
    entry_repo: MockBankEntryRepository,
    account_repo: MockBankAccountRepository,
) -> OverpaymentOrchestrator {
    let event_bus = Arc::new(EventBus::new());
    let account_repo: Arc<dyn BankAccountRepository> = Arc::new(account_repo);
    OverpaymentOrchestrator::new(
        Arc::new(ProcedureService::new(
            Arc::new(MockProcedureRepository::new()),
            event_bus.clone(),
        )),
        no_fund_read(),
        Arc::new(FundPaymentService::new(
            Arc::new(fund_repo),
            event_bus.clone(),
        )),
        Arc::new(BankEntryService::new(
            Arc::new(entry_repo),
            account_repo.clone(),
            event_bus.clone(),
        )),
        Arc::new(BankAccountService::new(account_repo, event_bus)),
        Arc::new(link_repo),
        Arc::new(MockProcedureRefundRepository::new()),
        Arc::new(NothingWritten),
    )
}

fn fund_repo_finds_group() -> MockFundPaymentRepository {
    let mut mock = MockFundPaymentRepository::new();
    mock.expect_find_group_id_by_procedure()
        .returning(|_| Ok(Some("group-1".to_string())));
    mock
}

fn link_repo_finds_transfer() -> MockBankEntryLinkRepository {
    let mut mock = MockBankEntryLinkRepository::new();
    mock.expect_get_transfer_for_fund_group()
        .returning(|_| Ok(Some("transfer-1".to_string())));
    mock
}

/// The transfer's read joins its account and filters deleted ones, so a deleted
/// account reaches the orchestrator as no transfer at all.
#[tokio::test]
async fn ref_075_a_transfer_read_that_finds_nothing_resolves_to_nothing() {
    let mut entry_repo = MockBankEntryRepository::new();
    entry_repo.expect_read_transfer().returning(|_| Ok(None));
    let orchestrator = source_lookup_orchestrator(
        fund_repo_finds_group(),
        link_repo_finds_transfer(),
        entry_repo,
        bank_account_repo_returns_account(),
    );
    let account = orchestrator
        .get_source_bank_account("source-1")
        .await
        .unwrap();
    assert_eq!(account, None);
}

/// REF-071: a failed read at any step of the lookup is a `DatabaseError`.
#[tokio::test]
async fn ref_071_a_failed_read_at_any_step_is_a_database_error() {
    let mut fund_repo = MockFundPaymentRepository::new();
    fund_repo
        .expect_find_group_id_by_procedure()
        .returning(|_| Err(anyhow::anyhow!("db")));
    let mut link_repo = MockBankEntryLinkRepository::new();
    link_repo
        .expect_get_transfer_for_fund_group()
        .returning(|_| Err(anyhow::anyhow!("db")));
    let mut entry_repo = MockBankEntryRepository::new();
    entry_repo
        .expect_read_transfer()
        .returning(|_| Err(anyhow::anyhow!("db")));
    let mut account_repo = MockBankAccountRepository::new();
    account_repo
        .expect_read_account()
        .returning(|_| Err(anyhow::anyhow!("db")));

    for orchestrator in [
        source_lookup_orchestrator(
            fund_repo,
            MockBankEntryLinkRepository::new(),
            MockBankEntryRepository::new(),
            MockBankAccountRepository::new(),
        ),
        source_lookup_orchestrator(
            fund_repo_finds_group(),
            link_repo,
            MockBankEntryRepository::new(),
            MockBankAccountRepository::new(),
        ),
        source_lookup_orchestrator(
            fund_repo_finds_group(),
            link_repo_finds_transfer(),
            entry_repo,
            MockBankAccountRepository::new(),
        ),
        source_lookup_orchestrator(
            fund_repo_finds_group(),
            link_repo_finds_transfer(),
            bank_entry_repo_persist_ok(),
            account_repo,
        ),
    ] {
        let err = orchestrator
            .get_source_bank_account("source-1")
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            OverpaymentError::Task(OverpaymentTask::DatabaseError)
        ));
    }
}

#[tokio::test]
async fn ref_075_a_deleted_account_resolves_to_nothing() {
    let account = source_account_orchestrator(Some("group-1"), Some("transfer-1"), false)
        .get_source_bank_account("source-1")
        .await
        .unwrap();
    assert_eq!(account, None);
}

/// REF-075, BAC-055A — a transfer on a technical account gives no account to refund from.
#[tokio::test]
async fn ref_075_a_technical_account_resolves_to_nothing() {
    let mut account_repo = MockBankAccountRepository::new();
    account_repo.expect_read_account().returning(|id| {
        Ok(Some(BankAccount::restore_of_type(
            id.to_string(),
            "Checks".to_string(),
            None,
            BankAccountType::Check,
        )))
    });
    let account = source_lookup_orchestrator(
        fund_repo_finds_group(),
        link_repo_finds_transfer(),
        bank_entry_repo_persist_ok(),
        account_repo,
    )
    .get_source_bank_account("source-1")
    .await
    .unwrap();
    assert_eq!(account, None);
}

/// REF-040 counts characters: 255 accented ones pass, the 256th does not.
#[tokio::test]
async fn ref_040_the_limit_counts_characters_not_bytes() {
    let orchestrator = make_orchestrator(Some(fund_paid_procedure()));
    let mut req = base_request();
    req.reason = Some("é".repeat(256));
    let err = orchestrator.check_overpayment(req).await.unwrap_err();
    assert_eq!(refused(&err), [OverpaymentInvalidReason::ReasonTooLong]);

    let mut req = base_request();
    req.reason = Some("é".repeat(255));
    orchestrator
        .check_overpayment(req)
        .await
        .expect("255 accented characters are within the limit");
}

#[tokio::test]
async fn create_overpayment_a_long_reason_is_refused_ref_045() {
    let orchestrator = make_orchestrator(Some(fund_paid_procedure()));
    let mut req = base_request();
    req.reason = Some("x".repeat(256));
    let err = orchestrator.create_overpayment(req).await.unwrap_err();
    assert!(
        refused(&err) == [OverpaymentInvalidReason::ReasonTooLong],
        "expected ReasonTooLong (REF-045), got: {err}"
    );
}

#[tokio::test]
async fn create_overpayment_a_rejected_transfer_type_is_refused_ref_045() {
    let orchestrator = make_orchestrator(Some(fund_paid_procedure()));
    let mut req = base_request();
    req.transfer_type = "Cash".to_string();
    let err = orchestrator.create_overpayment(req).await.unwrap_err();
    assert!(
        refused(&err) == [OverpaymentInvalidReason::TransferTypeRejected],
        "expected TransferTypeRejected (REF-045), got: {err}"
    );
}

#[tokio::test]
async fn create_overpayment_no_bank_account_is_refused_ref_045() {
    let orchestrator = make_orchestrator(Some(fund_paid_procedure()));
    let mut req = base_request();
    req.bank_account_id = String::new();
    let err = orchestrator.create_overpayment(req).await.unwrap_err();
    assert!(
        refused(&err) == [OverpaymentInvalidReason::BankAccountMissing],
        "expected BankAccountMissing (REF-045), got: {err}"
    );
}

#[tokio::test]
async fn create_overpayment_bank_account_not_found_returns_error() {
    // bank repo returns Ok(None) → service emits BankError::BankAccountNotFound
    // → orchestrator maps to OverpaymentTask::BankAccountNotFound (REF-070)
    let event_bus = Arc::new(EventBus::new());
    let procedure_service = Arc::new(ProcedureService::new(
        Arc::new(proc_repo_returns(Some(fund_paid_procedure()))),
        event_bus.clone(),
    ));
    let fund_payment_service = Arc::new(FundPaymentService::new(
        Arc::new(fund_payment_repo_unimplemented()),
        event_bus.clone(),
    ));
    let bank_account_repo: Arc<dyn BankAccountRepository> =
        Arc::new(bank_account_repo_returns_none());
    let bank_transfer_service = Arc::new(BankEntryService::new(
        Arc::new(bank_entry_repo_unimplemented()),
        bank_account_repo.clone(),
        event_bus.clone(),
    ));
    let bank_account_service = Arc::new(BankAccountService::new(
        bank_account_repo,
        event_bus.clone(),
    ));
    let orchestrator = OverpaymentOrchestrator::new(
        procedure_service,
        no_fund_read(),
        fund_payment_service,
        bank_transfer_service,
        bank_account_service,
        Arc::new(bank_entry_link_repo_unimplemented()),
        Arc::new(procedure_refund_repo_noop()),
        Arc::new(NothingWritten),
    );
    let err = orchestrator
        .create_overpayment(base_request())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            OverpaymentError::Task(OverpaymentTask::BankAccountNotFound { .. })
        ),
        "expected BankAccountNotFound (REF-070), got: {err}"
    );
}

// --- cancel_overpayment ---

#[tokio::test]
async fn cancel_overpayment_no_record_returns_error() {
    let orchestrator = make_orchestrator(None);
    let err = orchestrator
        .cancel_overpayment("missing-proc")
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            OverpaymentError::Task(OverpaymentTask::RefundRecordNotFound)
        ),
        "expected RefundRecordNotFound, got: {err}"
    );
}

// --- get_procedure_refund_by_refund_procedure ---

#[tokio::test]
async fn get_procedure_refund_by_refund_procedure_returns_none_when_absent() {
    let orchestrator = make_orchestrator(None);
    let result = orchestrator
        .get_procedure_refund_by_refund_procedure("nonexistent")
        .await
        .unwrap();
    assert!(result.is_none());
}

// --- get_procedure_refund_by_refund_procedure with record ---

#[tokio::test]
async fn get_procedure_refund_by_refund_procedure_returns_some_when_present() {
    let orchestrator = make_refunded_orchestrator();
    let result = orchestrator
        .get_procedure_refund_by_refund_procedure("refund-proc-1")
        .await
        .unwrap();
    assert!(result.is_some());
    let info = result.unwrap();
    assert_eq!(info.refund_procedure_id, "refund-proc-1");
    assert_eq!(info.refund_date, "2024-03-01");
}

#[test]
fn a_refund_group_the_fund_refuses_is_named() {
    let day = NaiveDate::from_ymd_opt(2024, 3, 1).unwrap();
    let refused = FundPaymentGroup::refund("fund-1".into(), day, 40_000, String::new());
    assert_eq!(
        refund_group_invalid(refused.unwrap_err()),
        OverpaymentTask::RefundGroupInvalid
    );
}
