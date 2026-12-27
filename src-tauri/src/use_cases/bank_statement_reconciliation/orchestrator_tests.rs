use super::*;
use crate::context::bank::{
    BankAccount, BankEntry, BankError, MockBankAccountRepository, MockBankEntryLinkRepository,
    MockBankEntryRepository,
};
use crate::context::fund::{
    Fund, FundPaymentGroup, FundPaymentGroupStatus, MockFundPaymentRepository, MockFundRepository,
};
use crate::context::procedure::{MockProcedureRepository, Procedure};
use crate::shared::event_bus::{
    BankEntryUpdated, EventBus, FundPaymentGroupUpdated, ProcedureUpdated,
};
use crate::shared::import_memory::{BankFundLabelMapping, MockBankFundLabelMappingRepository};
use crate::use_cases::bank_statement_reconciliation::uow::RecordingValidation;
use crate::use_cases::bank_statement_reconciliation::validation::LabelAssignment;
use crate::use_cases::bank_statement_reconciliation::{
    bank_pdf_codec::BankStatementCreditLine,
    corrections::{BankStatementCorrection, FundAssignment},
    error::BankStatementReconciliationTask,
    reconciliation::BankStatementLineStatus,
};
use chrono::NaiveDate;
use std::sync::Arc;

// --- Mock repository builders ---
//
// Each helper returns a mockall-configured trait mock with the same default
// behavior the previous hand-rolled impls provided. Stateful builders take
// their dataset by value and clone into the closures.

fn fund_repo_returning(funds: Vec<Fund>) -> MockFundRepository {
    let mut mock = MockFundRepository::new();
    mock.expect_create_fund().returning(|id, name| {
        Ok(Fund::restore(
            uuid::Uuid::new_v4().to_string(),
            id.to_string(),
            name.to_string(),
        ))
    });
    mock.expect_read_all_funds()
        .returning(move || Ok(funds.clone()));
    mock.expect_read_fund().returning(|_| Ok(None));
    mock.expect_update_fund().returning(Ok);
    mock
}

fn fund_payment_repo_returning_groups(groups: Vec<FundPaymentGroup>) -> MockFundPaymentRepository {
    let mut mock = MockFundPaymentRepository::new();
    // create_group deliberately left unconfigured —
    // mockall panics on unexpected call, matching the previous unimplemented!().
    let groups_for_read_one = groups.clone();
    mock.expect_read_group()
        .returning(move |id| Ok(groups_for_read_one.iter().find(|g| g.id == id).cloned()));
    mock.expect_read_all_groups()
        .returning(move || Ok(groups.clone()));
    mock.expect_update_group_status().returning(|_, _| Ok(()));
    mock.expect_find_equal_group_ids()
        .returning(|_, _, _| Ok(vec![]));
    mock
}

fn bank_account_repo_returning(account: Option<BankAccount>) -> MockBankAccountRepository {
    let mut mock = MockBankAccountRepository::new();
    mock.expect_create_account().returning(Ok);
    mock.expect_read_all_accounts().returning(|| Ok(vec![]));
    let account_for_read = account.clone();
    mock.expect_read_account()
        .returning(move |_| Ok(account_for_read.clone()));
    mock.expect_find_by_iban()
        .returning(move |_| Ok(account.clone()));
    mock.expect_update_account().returning(Ok);
    mock.expect_delete_account().returning(|_| Ok(true));
    mock
}

fn proc_repo_noop() -> MockProcedureRepository {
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
            Ok(Procedure::restore(
                uuid::Uuid::new_v4().to_string(),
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
            ))
        },
    );
    mock.expect_read_all_procedures().returning(|| Ok(vec![]));
    mock.expect_read_procedure().returning(|_| Ok(None));
    mock.expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![]));
    mock.expect_read_procedures_by_patient_id()
        .returning(|_| Ok(vec![]));
    mock.expect_update_procedure().returning(Ok);
    mock.expect_delete_procedure().returning(|_| Ok(true));
    mock.expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(|_, _, _| Ok(vec![]));
    mock.expect_update_batch().returning(Ok);
    mock.expect_find_created_by_fund().returning(|_| Ok(vec![]));
    mock.expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    mock.expect_find_unreconciled_by_date_range()
        .returning(|_, _| Ok(vec![]));
    mock.expect_find_created_in_date_range()
        .returning(|_, _| Ok(vec![]));
    mock.expect_find_created_by_fund_before_date()
        .returning(|_, _| Ok(vec![]));
    mock.expect_find_open_by_fund_with_patient()
        .returning(|_| Ok(vec![]));
    mock
}

fn label_mapping_repo_returning(
    mappings: Vec<BankFundLabelMapping>,
) -> MockBankFundLabelMappingRepository {
    let mut mock = MockBankFundLabelMappingRepository::new();
    mock.expect_find_mappings_for_account()
        .returning(move |_| Ok(mappings.clone()));
    mock
}

/// The bank entries held, none linked to a payment.
fn bank_entry_repo_returning(entries: Vec<BankEntry>) -> MockBankEntryRepository {
    let mut mock = MockBankEntryRepository::new();
    mock.expect_read_all_transfers()
        .returning(move || Ok(entries.clone()));
    mock
}

fn bank_links_none() -> MockBankEntryLinkRepository {
    let mut mock = MockBankEntryLinkRepository::new();
    mock.expect_find_entries_of_fund_groups()
        .returning(|_| Ok(vec![]));
    mock
}

/// What the orchestrator reads, and where its writes go.
struct Doubles {
    funds: Vec<Fund>,
    groups: MockFundPaymentRepository,
    procedures: MockProcedureRepository,
    account: Option<BankAccount>,
    mappings: Vec<BankFundLabelMapping>,
    entries: MockBankEntryRepository,
    links: MockBankEntryLinkRepository,
    event_bus: Arc<EventBus>,
    writes: RecordingValidation,
}

impl Doubles {
    fn new(
        funds: Vec<Fund>,
        groups: Vec<FundPaymentGroup>,
        account: Option<BankAccount>,
        mappings: Vec<BankFundLabelMapping>,
    ) -> Self {
        Self {
            funds,
            groups: fund_payment_repo_returning_groups(groups),
            procedures: proc_repo_noop(),
            account,
            mappings,
            entries: bank_entry_repo_returning(vec![]),
            links: bank_links_none(),
            event_bus: Arc::new(EventBus::new()),
            writes: RecordingValidation::default(),
        }
    }

    fn orchestrator(self) -> BankStatementOrchestrator {
        let event_bus = self.event_bus;
        BankStatementOrchestrator::new(
            Arc::new(BankAccountService::new(
                Arc::new(bank_account_repo_returning(self.account)),
                event_bus.clone(),
            )),
            Arc::new(FundService::new(
                Arc::new(fund_repo_returning(self.funds)),
                event_bus.clone(),
            )),
            Arc::new(FundPaymentService::new(
                Arc::new(self.groups),
                event_bus.clone(),
            )),
            Arc::new(BankEntryService::new(
                Arc::new(self.entries),
                Arc::new(MockBankAccountRepository::new()),
                event_bus.clone(),
            )),
            Arc::new(ProcedureService::new(Arc::new(self.procedures), event_bus)),
            Arc::new(label_mapping_repo_returning(self.mappings)),
            Arc::new(self.links),
            Arc::new(self.writes),
        )
    }
}

/// How many events of each kind a validate raised: groups, procedures, bank entries.
fn events_of(event_bus: &EventBus) -> impl FnMut() -> [usize; 3] {
    let mut groups = event_bus
        .subscribe::<FundPaymentGroupUpdated>()
        .expect("the topic");
    let mut procedures = event_bus
        .subscribe::<ProcedureUpdated>()
        .expect("the topic");
    let mut entries = event_bus
        .subscribe::<BankEntryUpdated>()
        .expect("the topic");
    move || {
        [
            std::iter::from_fn(|| groups.try_recv().ok()).count(),
            std::iter::from_fn(|| procedures.try_recv().ok()).count(),
            std::iter::from_fn(|| entries.try_recv().ok()).count(),
        ]
    }
}

fn make_orchestrator_with(
    funds: Vec<Fund>,
    groups: Vec<FundPaymentGroup>,
    account: Option<BankAccount>,
    mappings: Vec<BankFundLabelMapping>,
) -> BankStatementOrchestrator {
    Doubles::new(funds, groups, account, mappings).orchestrator()
}

// --- resolve_bank_account_from_iban ---

#[tokio::test]
async fn resolve_bank_account_from_iban_returns_account_when_found() {
    let account = BankAccount::restore("acc-1".to_string(), "My Bank".to_string(), None);
    let orchestrator = make_orchestrator_with(vec![], vec![], Some(account.clone()), vec![]);
    let result = orchestrator
        .resolve_bank_account_from_iban("FR76...")
        .await
        .unwrap();
    assert_eq!(result.map(|account| account.id).as_deref(), Some("acc-1"));
}

#[tokio::test]
async fn resolve_bank_account_from_iban_returns_none_when_not_found() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);
    let result = orchestrator
        .resolve_bank_account_from_iban("UNKNOWN")
        .await
        .unwrap();
    assert!(result.is_none());
}

// BAS-071 — on validate, every procedure in a settled group reaches its
// terminal status: Reconciled → FundPaid (paid = billed) and
// PartiallyReconciled → PartiallyFundPaid (paid preserved), both stamped
// with the bank transfer date and BankTransfer method.
#[tokio::test]
async fn validate_reconciliation_moves_procedures_to_terminal_statuses() {
    use crate::context::procedure::{PaymentMethod, Procedure, ProcedureStatus};

    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let line_full =
        crate::context::fund::FundPaymentLine::new("group-a".to_string(), "proc-full".to_string())
            .unwrap();
    let line_partial = crate::context::fund::FundPaymentLine::new(
        "group-a".to_string(),
        "proc-partial".to_string(),
    )
    .unwrap();
    let group = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        100_000,
        vec![line_full, line_partial],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let account = crate::context::bank::BankAccount::restore(
        "acc-1".to_string(),
        "My Bank".to_string(),
        None,
    );

    let proc_full = Procedure::restore(
        "proc-full".to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2025, 12, 1).unwrap(),
        60_000,
        PaymentMethod::default(),
        None,
        None,
        None,
        ProcedureStatus::Reconciled,
    );
    let proc_partial = Procedure::restore(
        "proc-partial".to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2025, 12, 2).unwrap(),
        40_000,
        PaymentMethod::default(),
        None,
        None,
        Some(30_000),
        ProcedureStatus::PartiallyReconciled,
    );

    let mut doubles = Doubles::new(vec![], vec![group], Some(account), vec![mapping]);
    let seeded = vec![proc_full, proc_partial];
    doubles.procedures = MockProcedureRepository::new();
    doubles
        .procedures
        .expect_read_procedures_by_ids()
        .returning(move |_| Ok(seeded.clone()));
    let writes = doubles.writes.clone();
    let orchestrator = doubles.orchestrator();

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();
    assert_eq!(count, 1);

    let updated = writes.recorded().procedures;
    assert_eq!(updated.len(), 2);
    let transfer_date = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();

    let full = updated.iter().find(|p| p.id == "proc-full").unwrap();
    assert_eq!(full.payment_status, ProcedureStatus::FundPaid);
    assert_eq!(full.paid_amount, Some(60_000), "paid = billed (BAS-071)");
    assert_eq!(full.confirmed_payment_date, Some(transfer_date));
    assert_eq!(full.payment_method, PaymentMethod::BankTransfer);

    let partial = updated.iter().find(|p| p.id == "proc-partial").unwrap();
    assert_eq!(partial.payment_status, ProcedureStatus::PartiallyFundPaid);
    assert_eq!(
        partial.paid_amount,
        Some(30_000),
        "paid preserved (BAS-071)"
    );
    assert_eq!(partial.confirmed_payment_date, Some(transfer_date));
    assert_eq!(partial.payment_method, PaymentMethod::BankTransfer);
}

// --- ensure_credit_lines (R26) ---

fn empty_parse_result() -> BankStatementParseResult {
    BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![],
        total_credits: 0,
        unparsed_count: 0,
    }
}

#[test]
fn ensure_credit_lines_rejects_empty_with_no_vir_sepa_lines_sentinel() {
    let err = ensure_credit_lines(empty_parse_result())
        .expect_err("R26: empty credit lines must be rejected");
    assert!(
        matches!(
            err,
            BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::NoSepaCreditLines
            )
        ),
        "frontend keys its dedicated guidance on this code"
    );
}

// --- parse_bank_statement orchestrator error branches ---

#[tokio::test]
async fn test_1165_a_pdf_the_library_panics_on_is_answered_as_unreadable() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);
    let home = secure_path::user_home().expect("home directory");
    let dir = tempfile::tempdir_in(home).expect("tempdir in home");
    let path = dir.path().join("statement.pdf");
    std::fs::write(&path, pdf_extractor::pdf_the_library_panics_on()).expect("write file");

    let refusal = orchestrator
        .parse_bank_statement(&path.to_string_lossy())
        .await
        .expect_err("unreadable");

    assert_eq!(
        refusal.to_string(),
        BankStatementReconciliationTask::PdfExtractionFailed.to_string()
    );
}

#[tokio::test]
async fn parse_bank_statement_rejects_relative_path_with_secure_path_error() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);
    // A relative path is rejected by `secure_path::validate_user_path` before
    // any I/O, so this exercises the secure_path error mapping without
    // depending on a fixture PDF.
    let err = orchestrator
        .parse_bank_statement("relative/path/statement.pdf")
        .await
        .expect_err("relative path must be rejected by secure_path");
    let msg = err.to_string();
    assert!(
        !msg.is_empty(),
        "secure_path rejection must surface a non-empty error"
    );
}

#[tokio::test]
async fn parse_bank_statement_rejects_non_pdf_extension() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);
    // Path policy requires `.pdf`. An absolute path with a wrong extension
    // is rejected by secure_path even before checking file existence.
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let bad_path = format!("{home}/not-a-pdf.txt");
    let err = orchestrator
        .parse_bank_statement(&bad_path)
        .await
        .expect_err("wrong extension must be rejected by secure_path");
    assert!(
        !err.to_string().is_empty(),
        "extension rejection must surface a non-empty error"
    );
}

#[test]
fn ensure_credit_lines_passes_through_when_lines_present() {
    let result = BankStatementParseResult {
            credit_lines: vec![
                crate::use_cases::bank_statement_reconciliation::bank_pdf_codec::BankStatementCreditLine {
                    date: "2026-01-15".to_string(),
                    label: "CPAM93".to_string(),
                    amount: 100_000,
                },
            ],
            total_credits: 100_000,
            ..empty_parse_result()
        };
    let passed = ensure_credit_lines(result).expect("non-empty lines must pass through");
    assert_eq!(passed.credit_lines.len(), 1);
}

// =========================================================================
// compute_reconciliation — initial pass (no corrections)
// =========================================================================

// Helper — a parse result with one credit line for reuse across reconciliation tests.
fn one_line_parse_result(label: &str, amount: i64) -> BankStatementParseResult {
    BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: label.to_string(),
            amount,
        }],
        total_credits: amount,
        unparsed_count: 0,
    }
}

// BAS-050–054, BAS-061: initial reconciliation with no corrections.
// A line whose label has a saved mapping and a matching group should be
// auto-matched → status Matched.
#[tokio::test]
async fn compute_reconciliation_no_corrections_auto_matches_eligible_line() {
    let fund_id = "fund-1";
    let group = FundPaymentGroup::restore(
        "group-1".to_string(),
        fund_id.to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        100_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some(fund_id.to_string()),
    };
    let orchestrator = make_orchestrator_with(vec![], vec![group], None, vec![mapping]);
    let parse_result = one_line_parse_result("CPAM93", 100_000);

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(reconciliation.lines.len(), 1);
    assert_eq!(
        reconciliation.lines[0].status,
        BankStatementLineStatus::Matched
    );
    assert_eq!(reconciliation.lines[0].assigned_group_ids, vec!["group-1"]);
}

// BAS-061 NeedsLink: a line whose label has no saved mapping and no
// LinkFund correction should remain NeedsLink.
#[tokio::test]
async fn compute_reconciliation_no_corrections_unknown_label_is_needs_link() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "UNKNOWN_LABEL".to_string(),
            amount: 50_000,
        }],
        total_credits: 50_000,
        unparsed_count: 0,
    };

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(reconciliation.lines.len(), 1);
    assert_eq!(
        reconciliation.lines[0].status,
        BankStatementLineStatus::NeedsLink
    );
}

// BAS-061 Rejected: initial reconciliation with a saved rejection mapping → status
// Rejected (and no transfer will be created).
#[tokio::test]
async fn compute_reconciliation_saved_rejection_mapping_gives_rejected_status() {
    let mapping = BankFundLabelMapping {
        id: "m2".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "SALAIRES".to_string(),
        fund_id: None, // NULL in DB = rejected
    };
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![mapping]);
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "SALAIRES".to_string(),
            amount: 20_000,
        }],
        total_credits: 20_000,
        unparsed_count: 0,
    };

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(reconciliation.lines.len(), 1);
    assert_eq!(
        reconciliation.lines[0].status,
        BankStatementLineStatus::Rejected
    );
}

// BAS-061 NeedsGroup: label mapped to a fund but no unsettled group matches.
#[tokio::test]
async fn compute_reconciliation_fund_known_but_no_group_gives_needs_group_or_unresolved() {
    let mapping = BankFundLabelMapping {
        id: "m3".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![mapping]);
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(reconciliation.lines.len(), 1);
    // With no matching groups the line is either NeedsGroup (has candidate)
    // or Unresolved (no candidate). Either way it is NOT resolved.
    assert!(
        reconciliation.lines[0].status == BankStatementLineStatus::NeedsGroup
            || reconciliation.lines[0].status == BankStatementLineStatus::Unresolved,
        "expected NeedsGroup or Unresolved, got {:?}",
        reconciliation.lines[0].status
    );
}

// =========================================================================
// compute_reconciliation — LinkFund correction cascade (BAS-066)
// =========================================================================

// BAS-066: a LinkFund correction with FundAssignment::Fund resolves ALL
// lines sharing the label and auto-matches those that now hit an eligible
// group.
#[tokio::test]
async fn compute_reconciliation_link_fund_correction_resolves_all_lines_for_label() {
    let group = FundPaymentGroup::restore(
        "group-1".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        100_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    // No saved mapping — the label starts as NeedsLink.
    let funds = vec![Fund::restore(
        "fund-1".into(),
        "93".into(),
        "CPAM 93".into(),
    )];
    let orchestrator = make_orchestrator_with(funds, vec![group], None, vec![]);

    // Two credit lines with the same label.
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-15".to_string(),
                label: "CPAM93".to_string(),
                amount: 100_000,
            },
            BankStatementCreditLine {
                date: "2026-01-20".to_string(),
                label: "CPAM93".to_string(),
                amount: 50_000,
            },
        ],
        total_credits: 150_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::LinkFund {
        bank_label: "CPAM93".to_string(),
        assignment: FundAssignment::Fund {
            fund_id: "fund-1".to_string(),
        },
    }];

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    // Both lines must have a resolved fund.
    for line in &reconciliation.lines {
        assert_eq!(
            line.fund_id.as_deref(),
            Some("fund-1"),
            "link-fund cascade must set fund_id on all same-label lines"
        );
    }
    // The first line matches group-1 exactly → Matched.
    assert_eq!(
        reconciliation.lines[0].status,
        BankStatementLineStatus::Matched
    );
}

// BAS-030/066: LinkFund with FundAssignment::Rejected marks the line Rejected.
#[tokio::test]
async fn compute_reconciliation_link_fund_rejected_gives_rejected_status() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "SALAIRES".to_string(),
            amount: 30_000,
        }],
        total_credits: 30_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::LinkFund {
        bank_label: "SALAIRES".to_string(),
        assignment: FundAssignment::Rejected,
    }];

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(
        reconciliation.lines[0].status,
        BankStatementLineStatus::Rejected
    );
}

// =========================================================================
// compute_reconciliation — AssignGroups correction (BAS-067, BAS-090/091)
// =========================================================================

// BAS-090/091: assigning one group that exactly covers the line → Matched.
#[tokio::test]
async fn compute_reconciliation_assign_single_group_exact_amount_gives_matched() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    // Group with different amount than line so auto-match doesn't fire —
    // the explicit AssignGroups correction must be the one that resolves it.
    let group_a = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        70_000, // not equal to line amount (100_000)
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let group_b = FundPaymentGroup::restore(
        "group-b".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 12).unwrap(),
        30_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group_a, group_b], None, vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    // Assign both groups: 70_000 + 30_000 == 100_000 → Matched.
    let corrections = vec![BankStatementCorrection::AssignGroups {
        // line_id is derived by compute_reconciliation; use index-based id "line-0"
        // as a placeholder — implementation must honour whatever stable id
        // it assigns.
        line_id: "line-0".to_string(),
        group_ids: vec!["group-a".to_string(), "group-b".to_string()],
    }];

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    let line = &reconciliation.lines[0];
    assert_eq!(line.covered_amount, 100_000);
    assert_eq!(line.status, BankStatementLineStatus::Matched);
}

// BAS-091 Partial: sum of assigned groups < line amount and no remainder
// acknowledged → Partial.
#[tokio::test]
async fn compute_reconciliation_assign_group_partial_coverage_gives_partial_status() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group_a = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        60_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group_a], None, vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["group-a".to_string()],
    }];

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    let line = &reconciliation.lines[0];
    assert_eq!(line.covered_amount, 60_000);
    assert_eq!(line.status, BankStatementLineStatus::Partial);
}

// BAS-067: a group assigned to line A must no longer appear in line B's
// candidate list.
#[tokio::test]
async fn compute_reconciliation_assign_group_removes_it_from_other_lines_candidates() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group = FundPaymentGroup::restore(
        "group-shared".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 14).unwrap(),
        80_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group], None, vec![mapping]);

    // Two lines both eligible for the same group, but we assign it to
    // the first line.  The second line must NOT see it as a candidate.
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-15".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
            BankStatementCreditLine {
                date: "2026-01-15".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
        ],
        total_credits: 160_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["group-shared".to_string()],
    }];

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    let line_b = &reconciliation.lines[1];
    assert!(
        line_b
            .candidate_groups
            .iter()
            .all(|c| c.group_id != "group-shared"),
        "consumed group must not appear in the second line's candidates (BAS-067)"
    );
}

// BAS-067: attempting to assign a group already consumed by another line
// via a second AssignGroups correction returns GroupAlreadyConsumed.
#[tokio::test]
async fn compute_reconciliation_double_assign_same_group_returns_group_already_consumed() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group = FundPaymentGroup::restore(
        "group-shared".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 14).unwrap(),
        80_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group], None, vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-15".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
            BankStatementCreditLine {
                date: "2026-01-16".to_string(),
                label: "CPAM93".to_string(),
                amount: 80_000,
            },
        ],
        total_credits: 160_000,
        unparsed_count: 0,
    };
    // Assign the group to line-0, then also to line-1 → should fail.
    let corrections = vec![
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: vec!["group-shared".to_string()],
        },
        BankStatementCorrection::AssignGroups {
            line_id: "line-1".to_string(),
            group_ids: vec!["group-shared".to_string()],
        },
    ];

    let result = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::GroupAlreadyConsumed
            ))
        ),
        "double-assigning the same group must yield GroupAlreadyConsumed (BAS-067)"
    );
}

// BAS-094: assigning groups whose total exceeds the line amount is rejected.
#[tokio::test]
async fn compute_reconciliation_overflow_assignment_returns_assignment_overflow() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group_a = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        80_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let group_b = FundPaymentGroup::restore(
        "group-b".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 11).unwrap(),
        80_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group_a, group_b], None, vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    // 80_000 + 80_000 = 160_000 > 100_000 → AssignmentOverflow.
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["group-a".to_string(), "group-b".to_string()],
    }];

    let result = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::AssignmentOverflow
            ))
        ),
        "sum of group amounts exceeding line amount must yield AssignmentOverflow (BAS-094)"
    );
}

// BAS-090: assigning a locked (already-reconciled) group is rejected.
#[tokio::test]
async fn compute_reconciliation_assign_locked_group_returns_group_not_eligible() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let locked_group = FundPaymentGroup::restore(
        "group-locked".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        100_000,
        vec![],
        FundPaymentGroupStatus::BankPaid, // is_locked = true → ineligible
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![locked_group], None, vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["group-locked".to_string()],
    }];

    let result = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::GroupNotEligible
            ))
        ),
        "assigning a locked group must yield GroupNotEligible (BAS-090)"
    );
}

// =========================================================================
// compute_reconciliation — AcknowledgeRemainder (BAS-092)
// =========================================================================

// BAS-092: a Partial line where the user acknowledges the remainder
// transitions to Matched.
#[tokio::test]
async fn compute_reconciliation_acknowledge_remainder_on_partial_line_gives_matched() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group_a = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        60_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group_a], None, vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let corrections = vec![
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: vec!["group-a".to_string()],
        },
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
    ];

    let reconciliation = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    let line = &reconciliation.lines[0];
    assert!(line.remainder_acknowledged);
    assert_eq!(
        line.status,
        BankStatementLineStatus::Matched,
        "acknowledging the remainder on a partial line must give Matched (BAS-092)"
    );
}

// =========================================================================
// compute_reconciliation — a pure function of its corrections (BAS-064/065)
// =========================================================================

// BAS-064/065: compute_reconciliation is a pure function of (parse_result, corrections).
// Recomputing with the correction list minus the last entry must yield the
// prior reconciliation — same line count, same statuses.
#[tokio::test]
async fn compute_reconciliation_is_pure_function_of_parse_result_and_corrections() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group = FundPaymentGroup::restore(
        "group-1".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        100_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group], None, vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };

    // Reconciliation with no corrections (auto-match → Matched).
    let reconciliation_before = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    // Apply an AssignGroups correction that overrides the auto-match
    // (BAS-062 unassign by passing empty ids).
    let corrections_with_unassign = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec![], // unassign
    }];
    let _reconciliation_after = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections_with_unassign)
        .await;

    // The same statement without the correction — must equal reconciliation_before.
    let reconciliation_recomputed = orchestrator
        .compute_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(
        reconciliation_before.lines.len(),
        reconciliation_recomputed.lines.len()
    );
    assert_eq!(
        reconciliation_before.lines[0].status, reconciliation_recomputed.lines[0].status,
        "without the correction, the reconciliation equals the pre-correction state (BAS-064)"
    );
}

// =========================================================================
// validate_reconciliation — orchestrator method (BAS-063/035/093)
// =========================================================================

// BAS-063: calling validate with all lines unresolved (no corrections,
// no mappings, no groups) must succeed and return 0 created entries.
#[tokio::test]
async fn validate_reconciliation_all_unresolved_creates_zero_entries() {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "UNKNOWN".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let account = crate::context::bank::BankAccount::restore(
        "acc-1".to_string(),
        "My Bank".to_string(),
        None,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![], Some(account), vec![]);

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(count, 0, "unresolved lines must be skipped (BAS-063)");
}

// A failed group-status write must fail the whole validate — a silently
// unlocked group would be re-matched by the next import and produce a
// duplicate transfer.
#[tokio::test]
async fn bas_074_a_failed_write_fails_the_validate_and_raises_no_event() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        100_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let account = crate::context::bank::BankAccount::restore(
        "acc-1".to_string(),
        "My Bank".to_string(),
        None,
    );

    let mut doubles = Doubles::new(vec![], vec![group], Some(account), vec![mapping]);
    doubles.writes.fails = true;
    let mut raised = events_of(&doubles.event_bus);
    let orchestrator = doubles.orchestrator();

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };

    let result = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &[])
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::DatabaseError
            ))
        ),
        "{result:?}"
    );
    assert_eq!(raised(), [0, 0, 0], "nothing was written");
}

// BAS-093: validate with a matched line that has N assigned groups creates
// N BankEntry records.
#[tokio::test]
async fn validate_reconciliation_multi_group_line_creates_n_entries() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group_a = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        60_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let group_b = FundPaymentGroup::restore(
        "group-b".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 12).unwrap(),
        40_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let account = crate::context::bank::BankAccount::restore(
        "acc-1".to_string(),
        "My Bank".to_string(),
        None,
    );
    let orchestrator =
        make_orchestrator_with(vec![], vec![group_a, group_b], Some(account), vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    // AssignGroups: two groups summing to line amount → Matched → 2 entries.
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["group-a".to_string(), "group-b".to_string()],
    }];

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(count, 2, "one BankEntry per assigned group (BAS-093)");
}

// BAS-092: a line with an acknowledged remainder creates exactly
// len(assigned_group_ids) entries — no entry for the remainder itself.
#[tokio::test]
async fn validate_reconciliation_acknowledged_remainder_creates_no_extra_entry() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group_a = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        60_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let account = crate::context::bank::BankAccount::restore(
        "acc-1".to_string(),
        "My Bank".to_string(),
        None,
    );
    let orchestrator = make_orchestrator_with(vec![], vec![group_a], Some(account), vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    // One group (60_000) + acknowledge remainder (40_000) → Matched,
    // but only 1 BankEntry must be created.
    let corrections = vec![
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: vec!["group-a".to_string()],
        },
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
    ];

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(
        count, 1,
        "acknowledged remainder must not produce a BankEntry (BAS-092)"
    );
}

// BAS-035: validate saves the label each LinkFund correction implies.
#[tokio::test]
async fn validate_reconciliation_link_fund_correction_persists_mapping() {
    // Auto-matched line (saved mapping + matching group) — validate must
    // succeed and persist the LinkFund correction's mapping.
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group = FundPaymentGroup::restore(
        "group-1".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        100_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let account = crate::context::bank::BankAccount::restore(
        "acc-1".to_string(),
        "My Bank".to_string(),
        None,
    );
    let funds = vec![Fund::restore(
        "fund-1".into(),
        "93".into(),
        "CPAM 93".into(),
    )];
    let doubles = Doubles::new(funds, vec![group], Some(account), vec![mapping]);
    let writes = doubles.writes.clone();
    let orchestrator = doubles.orchestrator();

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    // A LinkFund correction (even if the saved mapping already exists)
    // triggers an upsert (BAS-035).
    let corrections = vec![BankStatementCorrection::LinkFund {
        bank_label: "CPAM93".to_string(),
        assignment: FundAssignment::Fund {
            fund_id: "fund-1".to_string(),
        },
    }];

    orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .expect("validated");

    assert_eq!(
        writes.recorded().labels,
        [LabelAssignment {
            bank_label: "CPAM93".to_string(),
            fund_id: Some("fund-1".to_string()),
        }]
    );
}

// BAS-035: a Rejected LinkFund correction is also persisted (as NULL fund_id).
#[tokio::test]
async fn validate_reconciliation_rejected_link_fund_persists_rejection() {
    let account = crate::context::bank::BankAccount::restore(
        "acc-1".to_string(),
        "My Bank".to_string(),
        None,
    );
    let doubles = Doubles::new(vec![], vec![], Some(account), vec![]);
    let writes = doubles.writes.clone();
    let orchestrator = doubles.orchestrator();

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "SALAIRES".to_string(),
            amount: 50_000,
        }],
        total_credits: 50_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::LinkFund {
        bank_label: "SALAIRES".to_string(),
        assignment: FundAssignment::Rejected,
    }];

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(count, 0, "a rejected line produces no entry");
    assert_eq!(
        writes.recorded().labels,
        [LabelAssignment {
            bank_label: "SALAIRES".to_string(),
            fund_id: None,
        }]
    );
}

// =========================================================================
// validate_reconciliation — bank-born groups (BAS-110–117, BAS-115)
//
// For a line resolved via `AssignProcedures`, validate must birth the
// missing `FundPaymentGroup` (BAS-115 field mapping) before settling it
// through the standard BAS-070–073 path. `MockProcedureRepository`'s
// `find_open_by_fund_with_patient` is the D2 fund-scoped read the
// orchestrator calls (per known fund) to build `compute_reconciliation`'s
// `open_procedures` map.
// =========================================================================

fn born_group_mapping_and_funds() -> (BankFundLabelMapping, Vec<Fund>) {
    (
        BankFundLabelMapping {
            id: "m1".to_string(),
            bank_account_id: "acc-1".to_string(),
            bank_label: "CPAM93".to_string(),
            fund_id: Some("fund-1".to_string()),
        },
        vec![Fund::restore(
            "fund-1".to_string(),
            "93".to_string(),
            "CPAM 93".to_string(),
        )],
    )
}

fn born_group_parse_result_and_corrections(
) -> (BankStatementParseResult, Vec<BankStatementCorrection>) {
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::AssignProcedures {
        line_id: "line-0".to_string(),
        procedure_ids: vec!["proc-1".to_string()],
    }];
    (parse_result, corrections)
}

fn open_procedure() -> Procedure {
    use crate::context::procedure::{PaymentMethod, ProcedureStatus};

    Procedure::restore(
        "proc-1".to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2025, 12, 1).unwrap(),
        100_000,
        PaymentMethod::default(),
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
}

/// `proc-1` is open in `fund-1`, and a read by ids answers `read`.
fn proc_repo_with_open_procedure(read: Vec<Procedure>) -> MockProcedureRepository {
    use crate::context::procedure::OpenProcedureCandidate;

    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_open_by_fund_with_patient()
        .returning(|fund_id| {
            if fund_id == "fund-1" {
                Ok(vec![OpenProcedureCandidate {
                    procedure_id: "proc-1".to_string(),
                    procedure_date: NaiveDate::from_ymd_opt(2025, 12, 1).unwrap(),
                    billed_amount: 100_000,
                    patient_name: Some("Jean Dupont".to_string()),
                }])
            } else {
                Ok(vec![])
            }
        });
    proc_repo
        .expect_read_procedures_by_ids()
        .returning(move |_| Ok(read.clone()));
    proc_repo
}

/// `fund-1` has exactly one open procedure (`proc-1`, billed 100_000), and no group.
fn born_group_doubles() -> Doubles {
    let (mapping, funds) = born_group_mapping_and_funds();
    Doubles {
        procedures: proc_repo_with_open_procedure(vec![open_procedure()]),
        ..Doubles::new(funds, vec![], Some(account_acc_1()), vec![mapping])
    }
}

// BAS-115 — validate births the FundPaymentGroup per the field-mapping
// table: fund = line fund, payment date = bank line date, total = Σ billed,
// one group line per procedure, born Active; then settles it
// through the standard BAS-070–073 path (procedure Created → FundPaid,
// paid_amount = billed, confirmed_payment_date = line date, PLUS
// fund_reconciliation_date = line date — the born path has no earlier
// fund-payment-match step to have set it).
#[tokio::test]
async fn validate_reconciliation_births_group_from_assigned_procedures_per_bas115() {
    let doubles = born_group_doubles();
    let writes = doubles.writes.clone();
    let orchestrator = doubles.orchestrator();
    let (parse_result, corrections) = born_group_parse_result_and_corrections();

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(count, 1, "exactly one BankEntry for a born group (BAS-115)");

    let recorded = writes.recorded();
    assert_eq!(recorded.groups.len(), 1);
    let born = &recorded.groups[0];
    assert_eq!(born.status, FundPaymentGroupStatus::Active);
    assert_eq!(born.fund_id, "fund-1", "the line's fund");
    assert_eq!(
        born.payment_date.to_string(),
        "2026-01-15",
        "the line's date"
    );
    assert_eq!(born.total_amount, 100_000, "the procedures' billed total");
    let grouped: Vec<_> = born.lines.iter().map(|l| l.procedure_id.as_str()).collect();
    assert_eq!(grouped, ["proc-1"]);
    assert_eq!(
        recorded.links,
        [(recorded.entries[0].id.clone(), born.id.clone())]
    );
    assert_eq!(
        recorded.statuses,
        [(born.id.clone(), FundPaymentGroupStatus::BankPaid)]
    );

    let updated = recorded.procedures;
    assert_eq!(updated.len(), 1);
    let proc = &updated[0];
    let line_date = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
    assert_eq!(
        proc.payment_status,
        crate::context::procedure::ProcedureStatus::FundPaid
    );
    assert_eq!(proc.paid_amount, Some(100_000), "paid = billed (BAS-115)");
    assert_eq!(proc.confirmed_payment_date, Some(line_date));
    assert_eq!(
        proc.fund_reconciliation_date,
        Some(line_date),
        "the born path has no earlier fund-payment-match step, so validate must \
             set fund_reconciliation_date itself (BAS-115)"
    );
    assert_eq!(
        proc.payment_method,
        crate::context::procedure::PaymentMethod::BankTransfer
    );
}

// BAS-115 — validate recomputes server-side; a procedure that was open in
// the draft but is no longer open by validate time (stale draft) must be
// rejected, never silently birth an invalid group.
#[tokio::test]
async fn validate_reconciliation_stale_procedure_since_draft_returns_procedure_not_eligible() {
    // The procedure is no longer open by the time validate recomputes server-side, e.g.
    // consumed by a concurrent write since the draft was shown.
    let doubles = Doubles {
        procedures: proc_repo_noop(),
        ..born_group_doubles()
    };
    let orchestrator = doubles.orchestrator();
    let (parse_result, corrections) = born_group_parse_result_and_corrections();

    let result = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::ProcedureNotEligible
            ))
        ),
        "validate must recompute server-side and reject a procedure that went \
             stale since the draft (BAS-115)"
    );
}

fn account_acc_1() -> BankAccount {
    BankAccount::restore("acc-1".to_string(), "My Bank".to_string(), None)
}

// BAS-063A — an account that is gone (deleted, or never there) takes no label and
// no entry: the validation is refused before anything is saved.
#[tokio::test]
async fn test_584_validate_reconciliation_for_an_unknown_account_is_refused() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);
    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![],
        total_credits: 0,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::LinkFund {
        bank_label: "CPAM93".to_string(),
        assignment: FundAssignment::Rejected,
    }];

    let result = orchestrator
        .validate_reconciliation("gone", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Bank(
                BankError::BankAccountNotFound { .. }
            ))
        ),
        "{result:?}"
    );
}

// BAS-123C — a left-aside line (Matched with zero settlement items and an
// acknowledged remainder) writes NOTHING at validate: no BankEntry and no
// born group.
#[tokio::test]
async fn validate_reconciliation_left_aside_line_creates_nothing() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let orchestrator = make_orchestrator_with(vec![], vec![], Some(account_acc_1()), vec![mapping]);

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: "2026-01-15".to_string(),
            label: "CPAM93".to_string(),
            amount: 100_000,
        }],
        total_credits: 100_000,
        unparsed_count: 0,
    };
    let corrections = vec![BankStatementCorrection::AcknowledgeRemainder {
        line_id: "line-0".to_string(),
    }];

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(count, 0, "a left-aside line must create nothing (BAS-123C)");
}

// BAS-062A — a transfer removed by the user is not created at validation, even
// though linking another label re-attempts the auto-match.
#[tokio::test]
async fn validate_reconciliation_removed_transfer_stays_removed_after_another_link() {
    let mapping = BankFundLabelMapping {
        id: "m1".to_string(),
        bank_account_id: "acc-1".to_string(),
        bank_label: "CPAM93".to_string(),
        fund_id: Some("fund-1".to_string()),
    };
    let group = FundPaymentGroup::restore(
        "group-a".to_string(),
        "fund-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 14).unwrap(),
        100_000,
        vec![],
        FundPaymentGroupStatus::Active,
        crate::context::fund::GroupOrigin::Payment,
    );
    let fund = Fund::restore(
        "fund-1".to_string(),
        "FUND-1".to_string(),
        "Fund 1".to_string(),
    );
    let orchestrator = make_orchestrator_with(
        vec![fund],
        vec![group],
        Some(account_acc_1()),
        vec![mapping],
    );

    let parse_result = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![
            BankStatementCreditLine {
                date: "2026-01-16".to_string(),
                label: "CPAM93".to_string(),
                amount: 100_000,
            },
            BankStatementCreditLine {
                date: "2026-01-17".to_string(),
                label: "OTHER".to_string(),
                amount: 50_000,
            },
        ],
        total_credits: 150_000,
        unparsed_count: 0,
    };
    let corrections = vec![
        BankStatementCorrection::AssignGroups {
            line_id: "line-0".to_string(),
            group_ids: Vec::new(),
        },
        BankStatementCorrection::LinkFund {
            bank_label: "OTHER".to_string(),
            assignment: FundAssignment::Fund {
                fund_id: "fund-1".to_string(),
            },
        },
    ];

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(count, 0);
}

// BAS-115 — one event for the group born and settled, not two.
#[tokio::test]
async fn bas_070_a_validate_raises_each_event_once() {
    let doubles = born_group_doubles();
    let mut raised = events_of(&doubles.event_bus);
    let orchestrator = doubles.orchestrator();
    let (parse_result, corrections) = born_group_parse_result_and_corrections();

    let count = orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();
    assert_eq!(count, 1);

    assert_eq!(raised(), [1, 1, 1], "one event of each kind");
}

/// A group is never settled without one of its procedures.
#[tokio::test]
async fn bas_074_a_procedure_missing_from_its_group_refuses_the_validate() {
    let (parse_result, corrections) = born_group_parse_result_and_corrections();
    let mut doubles = born_group_doubles();
    doubles.procedures = proc_repo_with_open_procedure(vec![]);
    let writes = doubles.writes.clone();

    let result = doubles
        .orchestrator()
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::DatabaseError
            ))
        ),
        "{result:?}"
    );
    assert!(writes.recorded().entries.is_empty());
}

/// The group is refused where it is linked, with the error of a group already settled: no
/// other read of it, settled meanwhile, answers another one.
#[tokio::test]
async fn bas_053c_a_group_settled_after_it_is_read_goes_to_its_link() {
    let (mapping, funds) = born_group_mapping_and_funds();
    let (parse_result, _) = born_group_parse_result_and_corrections();
    let group = |status| {
        FundPaymentGroup::restore(
            "group-1".to_string(),
            "fund-1".to_string(),
            NaiveDate::from_ymd_opt(2026, 1, 15).expect("a date"),
            100_000,
            vec![],
            status,
            crate::context::fund::GroupOrigin::Payment,
        )
    };
    let mut doubles = Doubles::new(funds, vec![], Some(account_acc_1()), vec![mapping]);
    let mut reads = vec![
        group(FundPaymentGroupStatus::BankPaid),
        group(FundPaymentGroupStatus::Active),
    ];
    doubles.groups = MockFundPaymentRepository::new();
    doubles
        .groups
        .expect_read_all_groups()
        .returning(move || Ok(reads.pop().into_iter().collect()));
    let writes = doubles.writes.clone();

    let count = doubles
        .orchestrator()
        .validate_reconciliation("acc-1", &parse_result, &[])
        .await
        .expect("the link decides");

    let recorded = writes.recorded();
    assert_eq!(count, 1);
    assert_eq!(
        recorded.links,
        [(recorded.entries[0].id.clone(), "group-1".to_string())]
    );
}

/// BAS-055 — without the wires a recorded transfer would pass for a new one: no draft.
#[tokio::test]
async fn bas_055_a_failed_read_of_the_wires_answers_no_draft() {
    let statement = BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![],
        total_credits: 0,
        unparsed_count: 0,
    };
    let mut doubles = Doubles::new(vec![], vec![], None, vec![]);
    doubles.links = MockBankEntryLinkRepository::new();
    doubles
        .links
        .expect_find_entries_of_fund_groups()
        .returning(|_| Err(anyhow::anyhow!("disk full")));

    let result = doubles
        .orchestrator()
        .compute_reconciliation("acc-1", &statement, &[])
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::DatabaseError
            ))
        ),
        "{result:?}"
    );
}

/// BAS-091 — an item that does not exist covers nothing.
#[tokio::test]
async fn bas_091_a_group_gone_covers_nothing() {
    let orchestrator = make_orchestrator_with(vec![], vec![], None, vec![]);

    let cover = orchestrator
        .line_cover(
            100_000,
            ChosenItems::Groups {
                group_ids: vec!["gone".to_string()],
            },
        )
        .await
        .expect("the cover is given");

    assert_eq!(cover.covered_amount, 0);
    assert_eq!(cover.gap_amount, 100_000);
}

/// BAS-091 — a failed read is an error, never a cover of 0.
#[tokio::test]
async fn bas_091_a_failed_read_gives_no_cover() {
    let mut doubles = Doubles::new(vec![], vec![], None, vec![]);
    doubles.procedures = MockProcedureRepository::new();
    (doubles.procedures.expect_read_procedures_by_ids())
        .returning(|_| Err(anyhow::anyhow!("DB error")));

    let refused = doubles
        .orchestrator()
        .line_cover(
            100_000,
            ChosenItems::Procedures {
                procedure_ids: vec!["proc-1".to_string()],
            },
        )
        .await;

    assert!(matches!(
        refused,
        Err(BankStatementReconciliationError::Task(
            BankStatementReconciliationTask::DatabaseError
        ))
    ));
}
