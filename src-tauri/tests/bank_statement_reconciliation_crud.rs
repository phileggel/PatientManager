//! Integration tests for `compute_bank_statement_reconciliation` and
//! `validate_bank_statement_reconciliation` (BAS-060–094).
//!
//! Tests call the public orchestrator API (`compute_reconciliation`,
//! `validate_reconciliation`) through the crate's public surface — no mocks,
//! real in-memory SQLite.
//!
//! # Scenarios
//!
//! 1. `compute_reconciliation_end_to_end_auto_match` — auto-match happy path: saved
//!    mapping + eligible group → Matched from the initial pass.
//! 2. `compute_reconciliation_link_fund_cascade_end_to_end` — LinkFund correction
//!    resolves two lines for the same label and auto-matches the one with an
//!    eligible group.
//! 3. `compute_reconciliation_group_not_eligible_propagates` — assigning a locked
//!    group returns GroupNotEligible through the full stack.
//! 4. `validate_reconciliation_end_to_end` — wiring: happy path creates 1
//!    BankEntry for 1 auto-matched line.
//! 5. `validate_reconciliation_multi_group_n_entries` — N groups on one line
//!    → N BankEntry records (BAS-093).
//! 6. `bas_s1_…`, `bas_053c_…` — a validate that fails, whatever the part, records
//!    nothing (BAS-074).

use std::sync::Arc;

use patient_manager_app::{
    context::{
        bank::{
            BankAccountRepository, BankAccountService, BankEntryService,
            SqliteBankAccountRepository, SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
        },
        fund::{
            FundError, FundPaymentService, FundService, SqliteFundPaymentRepository,
            SqliteFundRepository,
        },
        procedure::{ProcedureService, SqliteProcedureRepository},
    },
    shared::event_bus::EventBus,
    shared::import_memory::{forget_what_names_nothing, SqliteBankFundLabelMappingRepository},
    use_cases::bank_statement_reconciliation::{
        bank_pdf_codec::{BankStatementCreditLine, BankStatementParseResult},
        reconciliation::BankStatementLineStatus,
        BankStatementCorrection, BankStatementReconciliationError, BankStatementReconciliationTask,
        ChosenItems, CoverExtent, FundAssignment,
    },
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

// ---------------------------------------------------------------------------
// Infrastructure helpers
// ---------------------------------------------------------------------------

async fn setup_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("in-memory SQLite pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    pool
}

struct Ctx {
    orchestrator: Arc<
        patient_manager_app::use_cases::bank_statement_reconciliation::BankStatementOrchestrator,
    >,
}

fn build_ctx(pool: &SqlitePool) -> Ctx {
    let bus = Arc::new(EventBus::new());

    let bank_account_repo = Arc::new(SqliteBankAccountRepository::new(pool.clone()));
    let bank_account_service = Arc::new(BankAccountService::new(
        bank_account_repo.clone(),
        bus.clone(),
    ));

    let fund_repo = Arc::new(SqliteFundRepository::new(pool.clone()));
    let fund_service = Arc::new(FundService::new(fund_repo, bus.clone()));

    let fp_repo = Arc::new(SqliteFundPaymentRepository::new(pool.clone()));
    let fund_payment_service = Arc::new(FundPaymentService::new(fp_repo, bus.clone()));

    let bank_entry_service = Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        bank_account_repo,
        bus.clone(),
    ));

    let proc_repo = Arc::new(SqliteProcedureRepository::new(pool.clone()));
    let procedure_service = Arc::new(ProcedureService::new(proc_repo, bus));

    let label_mapping_repo = Arc::new(SqliteBankFundLabelMappingRepository::new(pool.clone()));

    let orchestrator = Arc::new(
        patient_manager_app::use_cases::bank_statement_reconciliation::BankStatementOrchestrator::new(
            bank_account_service,
            fund_service,
            fund_payment_service,
            bank_entry_service,
            procedure_service,
            label_mapping_repo,
            Arc::new(SqliteBankEntryLinkRepository::new(pool.clone())),
            Arc::new(patient_manager_app::shared::uow::SqlxTransactionManager::new(pool.clone())),
        ),
    );

    Ctx { orchestrator }
}

// ---------------------------------------------------------------------------
// DB seed helpers (insert directly for test data setup)
// Use `sqlx::query()` (runtime, non-macro) — the project runs with
// `SQLX_OFFLINE=true` so `sqlx::query!` macros require cached queries.
// ---------------------------------------------------------------------------

async fn insert_bank_account(pool: &SqlitePool, id: &str) {
    sqlx::query("INSERT INTO bank_account (id, name) VALUES (?, 'Test Bank')")
        .bind(id)
        .execute(pool)
        .await
        .expect("insert bank_account");
}

async fn insert_fund(pool: &SqlitePool, id: &str, identifier: &str, name: &str) {
    sqlx::query("INSERT INTO fund (id, fund_identifier, name) VALUES (?, ?, ?)")
        .bind(id)
        .bind(identifier)
        .bind(name)
        .execute(pool)
        .await
        .expect("insert fund");
}

async fn insert_label_mapping(
    pool: &SqlitePool,
    id: &str,
    account_id: &str,
    label: &str,
    fund_id: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label, fund_id) VALUES (?, ?, ?, ?)",
    )
    .bind(id)
    .bind(account_id)
    .bind(label)
    .bind(fund_id)
    .execute(pool)
    .await
    .expect("insert label mapping");
}

/// Insert a fund payment group.  The `status` column drives `is_locked`:
/// "BANK_PAYED" → locked, "ACTIVE" → not locked (schema has no separate
/// `is_locked` column; it is derived in the domain layer from the status).
async fn insert_fund_payment_group(
    pool: &SqlitePool,
    id: &str,
    fund_id: &str,
    payment_date: &str,
    total_amount: i64,
    status: &str,
) {
    sqlx::query(
        "INSERT INTO fund_payment_group (id, fund_id, payment_date, total_amount, status) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(fund_id)
    .bind(payment_date)
    .bind(total_amount)
    .bind(status)
    .execute(pool)
    .await
    .expect("insert fund_payment_group");
}

/// A patient and a procedure type, `patient-1` and `type-1`, for `insert_procedure`.
async fn insert_patient_and_type(pool: &SqlitePool) {
    for statement in [
        "INSERT INTO patient (id, name) VALUES ('patient-1', 'Petit Emma')",
        "INSERT INTO procedure_type (id, name, default_amount) VALUES ('type-1', 'Visite', 50000)",
    ] {
        sqlx::query(statement).execute(pool).await.expect("seed");
    }
}

/// A procedure of 2026-01-10 of `patient-1`.
async fn insert_procedure(
    pool: &SqlitePool,
    id: &str,
    fund_id: Option<&str>,
    status: &str,
    billed: i64,
    received: Option<i64>,
) {
    sqlx::query(
        r#"INSERT INTO "procedure" (id, patient_id, fund_id, procedure_type_id,
           procedure_date, billed_amount, payment_method, payment_status, paid_amount)
           VALUES (?, 'patient-1', ?, 'type-1', '2026-01-10', ?, 'NONE', ?, ?)"#,
    )
    .bind(id)
    .bind(fund_id)
    .bind(billed)
    .bind(status)
    .bind(received)
    .execute(pool)
    .await
    .expect("insert procedure");
}

// ---------------------------------------------------------------------------
// Helpers — reusable parse results
// ---------------------------------------------------------------------------

fn parse_result_with_one_line(label: &str, date: &str, amount: i64) -> BankStatementParseResult {
    BankStatementParseResult {
        iban: None,
        period: None,
        credit_lines: vec![BankStatementCreditLine {
            date: date.to_string(),
            label: label.to_string(),
            amount,
        }],
        total_credits: amount,
        unparsed_count: 0,
    }
}

// ---------------------------------------------------------------------------
// Integration tests — compute_reconciliation
// ---------------------------------------------------------------------------

/// Happy path: one credit line with a saved mapping + one eligible unsettled
/// group → auto-match produces BankStatementLineStatus::Matched.
#[tokio::test]
async fn compute_reconciliation_end_to_end_auto_match() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);

    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM93", Some("fund-1")).await;
    insert_fund_payment_group(&pool, "group-1", "fund-1", "2026-01-15", 100_000, "ACTIVE").await;

    let parse_result = parse_result_with_one_line("CPAM93", "2026-01-15", 100_000);

    let reconciliation = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(reconciliation.lines.len(), 1);
    assert_eq!(
        reconciliation.lines[0].status,
        BankStatementLineStatus::Matched,
        "saved mapping + eligible group → auto-match → Matched (BAS-050–054)"
    );
}

/// LinkFund cascade end-to-end: two lines for the same label, one eligible
/// group (exact amount match for the first line). After the correction, the
/// first line should be Matched and the second line should have fund_id set.
#[tokio::test]
async fn compute_reconciliation_link_fund_cascade_end_to_end() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);

    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    // No saved mapping — label starts as NeedsLink.
    insert_fund_payment_group(&pool, "group-1", "fund-1", "2026-01-15", 100_000, "ACTIVE").await;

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

    let reconciliation = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(reconciliation.lines.len(), 2);
    // Both lines must now know their fund (BAS-066 cascade).
    for line in &reconciliation.lines {
        assert_eq!(
            line.fund_id.as_deref(),
            Some("fund-1"),
            "link-fund cascade must set fund on all lines sharing the label (BAS-066)"
        );
    }
    // Line 0 (100_000) matches group-1 → Matched.
    assert_eq!(
        reconciliation.lines[0].status,
        BankStatementLineStatus::Matched
    );
}

/// Error propagation: assigning a locked group returns GroupNotEligible
/// through the full stack.
#[tokio::test]
async fn compute_reconciliation_group_not_eligible_propagates() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);

    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM93", Some("fund-1")).await;
    // BankPaid group = locked → ineligible for assignment (BAS-090).
    insert_fund_payment_group(
        &pool,
        "group-locked",
        "fund-1",
        "2026-01-15",
        100_000,
        "BANK_PAYED",
    )
    .await;

    let parse_result = parse_result_with_one_line("CPAM93", "2026-01-15", 100_000);
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["group-locked".to_string()],
    }];

    let result = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::GroupNotEligible
            ))
        ),
        "assigning a locked group must propagate GroupNotEligible (BAS-090)"
    );
}

// ---------------------------------------------------------------------------
// Integration tests — validate_reconciliation
// ---------------------------------------------------------------------------

/// Happy path: one auto-matched line → 1 BankEntry created.
#[tokio::test]
async fn validate_reconciliation_end_to_end() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);

    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM93", Some("fund-1")).await;
    insert_fund_payment_group(&pool, "group-1", "fund-1", "2026-01-15", 100_000, "ACTIVE").await;

    let parse_result = parse_result_with_one_line("CPAM93", "2026-01-15", 100_000);

    let count = ctx
        .orchestrator
        .validate_reconciliation("acc-1", &parse_result, &[])
        .await
        .unwrap();

    assert_eq!(count, 1, "one auto-matched line → 1 BankEntry (BAS-070)");
}

/// N groups on one line → N BankEntry records (BAS-093).
#[tokio::test]
async fn validate_reconciliation_multi_group_n_entries() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);

    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM93", Some("fund-1")).await;
    // Two groups summing to the line amount.
    insert_fund_payment_group(&pool, "group-a", "fund-1", "2026-01-10", 60_000, "ACTIVE").await;
    insert_fund_payment_group(&pool, "group-b", "fund-1", "2026-01-12", 40_000, "ACTIVE").await;

    let parse_result = parse_result_with_one_line("CPAM93", "2026-01-15", 100_000);

    // Explicitly assign both groups (auto-match only does 1:1 exact; we need
    // multi-group explicit assignment here).
    let corrections = vec![BankStatementCorrection::AssignGroups {
        line_id: "line-0".to_string(),
        group_ids: vec!["group-a".to_string(), "group-b".to_string()],
    }];

    let count = ctx
        .orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .unwrap();

    assert_eq!(
        count, 2,
        "two groups on one line → 2 BankEntry records (BAS-093)"
    );
}

// ---------------------------------------------------------------------------
// Integration tests — label mapping review (BAS-041–043)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_bas_041_list_returns_the_mappings_of_every_account() {
    let pool = setup_pool().await;
    insert_bank_account(&pool, "acc-1").await;
    // The seed helper names every account "Test Bank"; names are unique.
    sqlx::query("INSERT INTO bank_account (id, name) VALUES ('acc-2', 'Second Bank')")
        .execute(&pool)
        .await
        .expect("insert second bank_account");
    insert_fund(&pool, "fund-1", "75", "CPAM 75").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "VIR CPAM 75", Some("fund-1")).await;
    insert_label_mapping(&pool, "map-2", "acc-2", "REMISE CHEQUES", None).await;
    let ctx = build_ctx(&pool);

    let mut listed: Vec<(String, Option<String>)> = ctx
        .orchestrator
        .list_label_mappings()
        .await
        .unwrap()
        .into_iter()
        .map(|m| (m.id, m.fund_id))
        .collect();
    listed.sort();

    assert_eq!(
        listed,
        vec![
            ("map-1".to_string(), Some("fund-1".to_string())),
            ("map-2".to_string(), None),
        ]
    );
}

#[tokio::test]
async fn test_bas_042_reassign_sets_another_fund_or_rejected() {
    let pool = setup_pool().await;
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "75", "CPAM 75").await;
    insert_fund(&pool, "fund-2", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "VIR CPAM", Some("fund-1")).await;
    let ctx = build_ctx(&pool);

    let moved = ctx
        .orchestrator
        .reassign_label_mapping(
            "map-1",
            FundAssignment::Fund {
                fund_id: "fund-2".to_string(),
            },
        )
        .await
        .unwrap();
    assert_eq!(moved.fund_id.as_deref(), Some("fund-2"));
    assert_eq!(moved.bank_label, "VIR CPAM");

    let rejected = ctx
        .orchestrator
        .reassign_label_mapping("map-1", FundAssignment::Rejected)
        .await
        .unwrap();
    assert_eq!(rejected.fund_id, None);
}

#[tokio::test]
async fn test_bas_042_reassign_to_an_unknown_fund_is_refused() {
    let pool = setup_pool().await;
    insert_bank_account(&pool, "acc-1").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "VIR CPAM", None).await;
    let ctx = build_ctx(&pool);

    let err = ctx
        .orchestrator
        .reassign_label_mapping(
            "map-1",
            FundAssignment::Fund {
                fund_id: "no-such-fund".to_string(),
            },
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            BankStatementReconciliationError::Fund(FundError::FundNotFound)
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn test_bas_043_delete_makes_the_label_unknown_again() {
    let pool = setup_pool().await;
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "75", "CPAM 75").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "VIR CPAM", Some("fund-1")).await;
    let ctx = build_ctx(&pool);

    ctx.orchestrator
        .delete_label_mapping("map-1")
        .await
        .unwrap();

    assert!(ctx
        .orchestrator
        .list_label_mappings()
        .await
        .unwrap()
        .is_empty());
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bank_fund_label_mapping")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "the label is really deleted");
    // The next import may save the same label again.
    insert_label_mapping(&pool, "map-2", "acc-1", "VIR CPAM", Some("fund-1")).await;
}

#[tokio::test]
async fn test_bas_044_reassign_or_delete_of_a_missing_mapping_is_refused() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);

    let reassign = ctx
        .orchestrator
        .reassign_label_mapping("no-such-mapping", FundAssignment::Rejected)
        .await
        .unwrap_err();
    let delete = ctx
        .orchestrator
        .delete_label_mapping("no-such-mapping")
        .await
        .unwrap_err();
    for err in [reassign, delete] {
        assert!(
            matches!(
                err,
                BankStatementReconciliationError::Task(
                    BankStatementReconciliationTask::LabelMappingNotFound
                )
            ),
            "{err:?}"
        );
    }
}

#[tokio::test]
async fn test_bas_046_deleting_a_bank_account_deletes_its_labels() {
    let pool = setup_pool().await;
    insert_bank_account(&pool, "acc-1").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "VIR CPAM", None).await;
    let other = "INSERT INTO bank_account (id, name) VALUES ('acc-2', 'Other Bank')";
    sqlx::query(other).execute(&pool).await.unwrap();
    insert_label_mapping(&pool, "map-2", "acc-2", "VIR CPAM", None).await;

    let accounts = SqliteBankAccountRepository::new(pool.clone());
    let deleted = accounts.delete_account("acc-1").await.unwrap();
    assert!(deleted);

    let kept: Vec<String> = sqlx::query_scalar("SELECT id FROM bank_fund_label_mapping")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(kept, ["map-2"]);
}

/// BAS-S2 — after a fund's deletion and a new start, its label is asked again and the
/// ignored one is still ignored.
#[tokio::test]
async fn bas_s2_a_deleted_funds_label_is_unknown_and_an_ignored_one_stays() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "99", "Mutuelle Test").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "VIR MUTEST", Some("fund-1")).await;
    insert_label_mapping(&pool, "map-2", "acc-1", "VIR SALAIRE", None).await;
    let mut statement = parse_result_with_one_line("VIR MUTEST", "2026-01-15", 100_000);
    let ignored = parse_result_with_one_line("VIR SALAIRE", "2026-01-15", 200_000);
    statement.credit_lines.extend(ignored.credit_lines);

    sqlx::query("DELETE FROM fund WHERE id = 'fund-1'")
        .execute(&pool)
        .await
        .expect("fund deleted");
    forget_what_names_nothing(&pool).await;
    let reconciliation = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &statement, &[])
        .await
        .expect("computed");

    let statuses: Vec<_> = (reconciliation.lines.iter())
        .map(|l| l.status.clone())
        .collect();
    assert_eq!(
        statuses,
        [
            BankStatementLineStatus::NeedsLink,
            BankStatementLineStatus::Rejected
        ]
    );
    let kept: Vec<String> = sqlx::query_scalar("SELECT id FROM bank_fund_label_mapping")
        .fetch_all(&pool)
        .await
        .expect("labels");
    assert_eq!(kept, ["map-2"]);
}

/// BAS-063A, BAC-055A — validating an import for an account that was really deleted, or
/// for a technical one, is refused with `BankAccountNotFound`, and no label or bank entry
/// is saved.
#[tokio::test]
async fn test_584_validate_for_a_deleted_or_technical_account_saves_nothing() {
    let pool = setup_pool().await;
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    let ctx = build_ctx(&pool);
    sqlx::query("DELETE FROM bank_account WHERE id = 'acc-1'")
        .execute(&pool)
        .await
        .unwrap();
    let parse_result = parse_result_with_one_line("CPAM93", "2026-01-15", 100_000);
    let corrections = vec![BankStatementCorrection::LinkFund {
        bank_label: "CPAM93".to_string(),
        assignment: FundAssignment::Fund {
            fund_id: "fund-1".to_string(),
        },
    }];

    for account_id in [
        "acc-1",
        "cash-account-default",
        "check-account-default",
        "card-account-default",
    ] {
        let result = ctx
            .orchestrator
            .validate_reconciliation(account_id, &parse_result, &corrections)
            .await;

        assert!(
            matches!(
                result,
                Err(BankStatementReconciliationError::Bank(
                    patient_manager_app::context::bank::BankError::BankAccountNotFound { .. }
                ))
            ),
            "{account_id}: {result:?}"
        );
        let labels: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bank_fund_label_mapping")
            .fetch_one(&pool)
            .await
            .unwrap();
        let entries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bank_transfer")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!((labels, entries), (0, 0), "{account_id}");
    }
}

/// A statement line whose date cannot be read refuses the whole validation: the
/// sound line before it creates no group either.
#[tokio::test]
async fn validate_reconciliation_with_an_unreadable_line_date_creates_no_group() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM93", Some("fund-1")).await;
    for statement in [
        "INSERT INTO patient (id, name, is_anonymous) VALUES ('pat-1', 'Marie Exemple', 0)",
        "INSERT INTO procedure_type (id, name, default_amount) VALUES ('type-1', 'Visite', 100000)",
        r#"INSERT INTO "procedure" (id, patient_id, fund_id, procedure_type_id, procedure_date, billed_amount, payment_status) VALUES ('proc-1', 'pat-1', 'fund-1', 'type-1', '2026-01-05', 100000, 'CREATED'), ('proc-2', 'pat-1', 'fund-1', 'type-1', '2026-01-06', 100000, 'CREATED')"#,
    ] {
        sqlx::query(statement).execute(&pool).await.expect("seed");
    }
    let mut parse_result = parse_result_with_one_line("CPAM93", "2026-01-15", 100_000);
    let mut unreadable = parse_result.credit_lines[0].clone();
    unreadable.date = "not-a-date".to_string();
    parse_result.credit_lines.push(unreadable);
    let assign = |line: &str, procedure: &str| BankStatementCorrection::AssignProcedures {
        line_id: line.to_string(),
        procedure_ids: vec![procedure.to_string()],
    };

    let result = ctx
        .orchestrator
        .validate_reconciliation(
            "acc-1",
            &parse_result,
            &[assign("line-0", "proc-1"), assign("line-1", "proc-2")],
        )
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::InvalidConfirmedMatchDate
            ))
        ),
        "{result:?}"
    );
    let groups: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fund_payment_group")
        .fetch_one(&pool)
        .await
        .expect("count");
    assert_eq!(groups, 0);
}

/// BAS-071, REF-259 (#896) — A statement that brings the wire of a refunded
/// procedure's payment again leaves that procedure `Overpaid`, what it received
/// kept, and a linked refund's keeps its status too (REF-258, #600); the rest of
/// the payment is paid.
#[tokio::test]
async fn bas_071_an_overpaid_procedure_and_a_linked_refund_keep_their_status() -> anyhow::Result<()>
{
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM93", Some("fund-1")).await;
    insert_fund_payment_group(&pool, "group-1", "fund-1", "2026-01-15", 60_000, "ACTIVE").await;
    insert_patient_and_type(&pool).await;
    for (id, status, billed, received) in [
        ("overpaid", "OVERPAID", 50_000, 30_000),
        ("reconciled", "RECONCILED", 50_000, 50_000),
        ("taken-back", "OVERPAYMENT_REFUND", -20_000, -20_000),
    ] {
        insert_procedure(&pool, id, Some("fund-1"), status, billed, Some(received)).await;
        sqlx::query(
            "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id) VALUES (?, 'group-1', ?)",
        )
        .bind(id)
        .bind(id)
        .execute(&pool)
        .await?;
    }

    let settled = ctx
        .orchestrator
        .validate_reconciliation(
            "acc-1",
            &parse_result_with_one_line("CPAM93", "2026-01-15", 60_000),
            &[],
        )
        .await?;

    let stored: Vec<(String, String, i64)> =
        sqlx::query_as(r#"SELECT id, payment_status, paid_amount FROM "procedure" ORDER BY id"#)
            .fetch_all(&pool)
            .await?;
    assert_eq!(settled, 1);
    assert_eq!(
        stored,
        [
            ("overpaid".to_string(), "OVERPAID".to_string(), 30_000),
            ("reconciled".to_string(), "FUND_PAYED".to_string(), 50_000),
            (
                "taken-back".to_string(),
                "OVERPAYMENT_REFUND".to_string(),
                -20_000
            ),
        ]
    );
    let taken_back_on: Option<String> = sqlx::query_scalar(
        r#"SELECT confirmed_payment_date FROM "procedure" WHERE id = 'taken-back'"#,
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(taken_back_on.as_deref(), Some("2026-01-15"));
    Ok(())
}

/// Three lines to settle: a group matched by itself, a payment born from an open
/// procedure, and `group-last`; with a label to save.
async fn seed_three_settlements(
    pool: &SqlitePool,
) -> (BankStatementParseResult, Vec<BankStatementCorrection>) {
    insert_bank_account(pool, "acc-1").await;
    insert_fund(pool, "fund-1", "93", "CPAM 93").await;
    insert_fund_payment_group(pool, "group-1", "fund-1", "2026-01-15", 60_000, "ACTIVE").await;
    insert_fund_payment_group(pool, "group-last", "fund-1", "2026-01-15", 70_000, "ACTIVE").await;
    insert_patient_and_type(pool).await;
    insert_procedure(pool, "proc-1", Some("fund-1"), "CREATED", 50_000, None).await;
    let mut parse_result = parse_result_with_one_line("CPAM93", "2026-01-15", 60_000);
    for amount in [50_000, 70_000] {
        let mut line = parse_result.credit_lines[0].clone();
        line.amount = amount;
        parse_result.credit_lines.push(line);
    }
    let corrections = vec![
        BankStatementCorrection::LinkFund {
            bank_label: "CPAM93".to_string(),
            assignment: FundAssignment::Fund {
                fund_id: "fund-1".to_string(),
            },
        },
        BankStatementCorrection::AssignProcedures {
            line_id: "line-1".to_string(),
            procedure_ids: vec!["proc-1".to_string()],
        },
    ];
    (parse_result, corrections)
}

/// How many labels, groups, bank entries, links, settled procedures and settled groups the
/// database holds.
async fn recorded(pool: &SqlitePool) -> [i64; 6] {
    let mut counts = [0; 6];
    for (count, from) in counts.iter_mut().zip([
        "bank_fund_label_mapping",
        "fund_payment_group",
        "bank_transfer",
        "bank_transfer_fund_group_link",
        r#""procedure" WHERE payment_status <> 'CREATED'"#,
        "fund_payment_group WHERE status <> 'ACTIVE'",
    ]) {
        *count = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {from}")))
            .fetch_one(pool)
            .await
            .expect("count");
    }
    counts
}

/// BAS-074 — whichever part fails, nothing of the validate is recorded; once the cause is
/// gone, validating again settles each group once.
#[tokio::test]
async fn bas_s1_a_failed_validate_records_nothing_and_the_next_settles_each_group_once() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    let (parse_result, corrections) = seed_three_settlements(&pool).await;
    let before = recorded(&pool).await;

    for (part, failing) in [
        ("label", "INSERT ON bank_fund_label_mapping"),
        ("born group", "INSERT ON fund_payment_group"),
        ("group line", "INSERT ON fund_payment_line"),
        ("entry", "INSERT ON bank_transfer WHEN NEW.amount = 70000"),
        ("procedure", r#"UPDATE ON "procedure""#),
        (
            "group status",
            "UPDATE ON fund_payment_group WHEN NEW.id = 'group-last'",
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER fails BEFORE {failing} BEGIN SELECT RAISE(ABORT, 'disk full'); END"
        )))
        .execute(&pool)
        .await
        .expect("trigger");

        let result = ctx
            .orchestrator
            .validate_reconciliation("acc-1", &parse_result, &corrections)
            .await;

        assert!(
            matches!(
                result,
                Err(BankStatementReconciliationError::Task(
                    BankStatementReconciliationTask::DatabaseError
                ))
            ),
            "{part}: {result:?}"
        );
        assert_eq!(recorded(&pool).await, before, "{part}");
        sqlx::query("DROP TRIGGER fails")
            .execute(&pool)
            .await
            .expect("drop");
    }

    let count = ctx
        .orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await
        .expect("validated");

    assert_eq!(count, 3);
    assert_eq!(recorded(&pool).await, [1, 3, 3, 3, 1, 3]);
}

/// BAS-053C — a group another bank entry settled, its status not read yet, answers the
/// error of a group already settled, and nothing is recorded.
#[tokio::test]
async fn bas_053c_a_group_settled_meanwhile_is_refused_and_records_nothing() {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    let (parse_result, corrections) = seed_three_settlements(&pool).await;
    for statement in [
        "INSERT INTO bank_transfer (id, transfer_date, amount, transfer_type, bank_account_id) VALUES ('other', '2026-01-14', 70000, 'FUND', 'acc-1')",
        "INSERT INTO bank_transfer_fund_group_link (id, bank_transfer_id, fund_payment_group_id) VALUES ('other-link', 'other', 'group-last')",
    ] {
        sqlx::query(statement).execute(&pool).await.expect("seed");
    }
    let before = recorded(&pool).await;

    let result = ctx
        .orchestrator
        .validate_reconciliation("acc-1", &parse_result, &corrections)
        .await;

    assert!(
        matches!(
            result,
            Err(BankStatementReconciliationError::Task(
                BankStatementReconciliationTask::GroupNotEligible
            ))
        ),
        "{result:?}"
    );
    assert_eq!(recorded(&pool).await, before);
}

// ---------------------------------------------------------------------------
// BAS-055 — a transfer already recorded
// ---------------------------------------------------------------------------

/// An account that knows the label `CPAM`, and the statement's lines, by label, date and
/// amount.
async fn account_and_statement(
    lines: &[(&str, &str, i64)],
) -> (SqlitePool, Ctx, BankStatementParseResult) {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "cpam", "75", "CPAM Paris").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM", Some("cpam")).await;
    (pool, ctx, statement_of(lines))
}

fn statement_of(lines: &[(&str, &str, i64)]) -> BankStatementParseResult {
    let mut statement = parse_result_with_one_line("", "", 0);
    statement.credit_lines = lines
        .iter()
        .map(|(label, date, amount)| BankStatementCreditLine {
            date: date.to_string(),
            label: label.to_string(),
            amount: *amount,
        })
        .collect();
    statement
}

/// A wire recorded by hand, on a payment of the fund when one is named.
async fn insert_wire(pool: &SqlitePool, id: &str, date: &str, amount: i64, group_id: Option<&str>) {
    sqlx::query("INSERT INTO bank_transfer (id, transfer_date, amount, transfer_type, bank_account_id) VALUES (?, ?, ?, 'FUND', 'acc-1')")
        .bind(id)
        .bind(date)
        .bind(amount)
        .execute(pool)
        .await
        .expect("wire");
    if let Some(group_id) = group_id {
        sqlx::query("INSERT INTO bank_transfer_fund_group_link (id, bank_transfer_id, fund_payment_group_id) VALUES (?, ?, ?)")
            .bind(format!("{id}-link"))
            .bind(id)
            .bind(group_id)
            .execute(pool)
            .await
            .expect("link");
    }
}

impl Ctx {
    async fn statuses(&self, statement: &BankStatementParseResult) -> Vec<BankStatementLineStatus> {
        let draft = self
            .orchestrator
            .compute_reconciliation("acc-1", statement, &[])
            .await
            .expect("draft");
        draft.lines.into_iter().map(|line| line.status).collect()
    }

    async fn validate(
        &self,
        statement: &BankStatementParseResult,
        corrections: &[BankStatementCorrection],
    ) -> u32 {
        self.orchestrator
            .validate_reconciliation("acc-1", statement, corrections)
            .await
            .expect("validated")
    }
}

async fn status_of_group(pool: &SqlitePool, id: &str) -> String {
    sqlx::query_scalar("SELECT status FROM fund_payment_group WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("group")
}

fn assign(line_id: &str, group_ids: &[&str]) -> BankStatementCorrection {
    BankStatementCorrection::AssignGroups {
        line_id: line_id.to_string(),
        group_ids: group_ids.iter().map(|id| id.to_string()).collect(),
    }
}

#[tokio::test]
async fn bas_s3_a_statement_imported_twice_settles_no_other_payment() {
    let (pool, ctx, statement) = account_and_statement(&[("CPAM", "2026-10-06", 412_300)]).await;
    insert_fund_payment_group(&pool, "older", "cpam", "2026-10-01", 412_300, "ACTIVE").await;
    insert_fund_payment_group(&pool, "newer", "cpam", "2026-10-05", 412_300, "ACTIVE").await;
    assert_eq!(ctx.validate(&statement, &[]).await, 1);

    let again = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &statement, &[])
        .await
        .expect("draft");
    let created = ctx.validate(&statement, &[]).await;

    assert!(again.already_imported);
    assert_eq!(again.recorded_line_count, 1);
    assert!(again.label_rows.is_empty(), "BAS-055C: nothing to link");
    assert_eq!(created, 0);
    assert_eq!(status_of_group(&pool, "older").await, "ACTIVE");
    assert_eq!(status_of_group(&pool, "newer").await, "BANK_PAYED");
}

#[tokio::test]
async fn bas_s4_overlapping_statements_record_a_shared_transfer_once() {
    let shared = ("CPAM", "2026-10-30", 60_000);
    let (pool, ctx, october) = account_and_statement(&[shared]).await;
    insert_fund_payment_group(&pool, "grp-60", "cpam", "2026-10-28", 60_000, "ACTIVE").await;
    ctx.validate(&october, &[]).await;
    insert_fund_payment_group(&pool, "grp-60-new", "cpam", "2026-10-29", 60_000, "ACTIVE").await;
    insert_fund_payment_group(&pool, "grp-135", "cpam", "2026-11-05", 135_000, "ACTIVE").await;
    let overlapping = statement_of(&[shared, ("CPAM", "2026-11-06", 135_000)]);

    let statuses = ctx.statuses(&overlapping).await;
    let created = ctx.validate(&overlapping, &[]).await;

    assert_eq!(
        statuses,
        [
            BankStatementLineStatus::AlreadyRecorded,
            BankStatementLineStatus::Matched
        ]
    );
    assert_eq!(created, 1);
    assert_eq!(status_of_group(&pool, "grp-60-new").await, "ACTIVE");
}

#[tokio::test]
async fn bas_s5_of_two_equal_transfers_only_the_recorded_one_is_set_aside() {
    let line = ("CPAM", "2026-10-06", 60_000);
    let (pool, ctx, statement) = account_and_statement(&[line, line]).await;
    insert_fund_payment_group(&pool, "by-hand", "cpam", "2026-10-02", 60_000, "BANK_PAYED").await;
    insert_wire(&pool, "wire-1", "2026-10-06", 60_000, Some("by-hand")).await;
    insert_fund_payment_group(&pool, "other", "cpam", "2026-10-03", 60_000, "ACTIVE").await;
    insert_fund_payment_group(&pool, "third", "cpam", "2026-10-01", 60_000, "ACTIVE").await;

    let statuses = ctx.statuses(&statement).await;
    let created = ctx.validate(&statement, &[]).await;

    assert_eq!(
        statuses,
        [
            BankStatementLineStatus::AlreadyRecorded,
            BankStatementLineStatus::Matched
        ]
    );
    assert_eq!(created, 1);
    assert_eq!(status_of_group(&pool, "third").await, "ACTIVE");
}

#[tokio::test]
async fn bas_s6_a_transfer_once_covered_in_part_is_not_recognised() {
    let (pool, ctx, statement) = account_and_statement(&[("CPAM", "2026-10-06", 100_000)]).await;
    insert_fund_payment_group(&pool, "grp-60", "cpam", "2026-10-02", 60_000, "ACTIVE").await;
    let in_part = [
        assign("line-0", &["grp-60"]),
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
    ];
    assert_eq!(ctx.validate(&statement, &in_part).await, 1);
    insert_fund_payment_group(&pool, "grp-100", "cpam", "2026-10-03", 100_000, "ACTIVE").await;

    assert_eq!(
        ctx.statuses(&statement).await,
        [BankStatementLineStatus::Matched]
    );
}

#[tokio::test]
async fn bas_s7_a_transfer_that_settled_two_payments_is_recognised() {
    let (pool, ctx, statement) = account_and_statement(&[("CPAM", "2026-10-06", 100_000)]).await;
    insert_fund_payment_group(&pool, "grp-60", "cpam", "2026-10-02", 60_000, "ACTIVE").await;
    insert_fund_payment_group(&pool, "grp-40", "cpam", "2026-10-02", 40_000, "ACTIVE").await;
    let two = [assign("line-0", &["grp-60", "grp-40"])];
    assert_eq!(ctx.validate(&statement, &two).await, 2);

    let with_a_new_one = statement_of(&[
        ("CPAM", "2026-10-06", 100_000),
        ("CPAM", "2026-10-20", 135_000),
    ]);
    assert_eq!(
        ctx.statuses(&with_a_new_one).await,
        [
            BankStatementLineStatus::AlreadyRecorded,
            BankStatementLineStatus::Unresolved
        ]
    );
}

#[tokio::test]
async fn bas_s8_a_first_transfer_of_an_unknown_label_is_taken_for_an_equal_one() {
    let (pool, ctx, statement) = account_and_statement(&[
        ("MUTUELLE TEST", "2026-10-06", 60_000),
        ("CPAM", "2026-10-20", 135_000),
    ])
    .await;
    insert_fund_payment_group(&pool, "grp", "cpam", "2026-10-02", 60_000, "BANK_PAYED").await;
    insert_wire(&pool, "wire-1", "2026-10-06", 60_000, Some("grp")).await;

    assert_eq!(
        ctx.statuses(&statement).await,
        [
            BankStatementLineStatus::AlreadyRecorded,
            BankStatementLineStatus::Unresolved
        ]
    );
}

/// BAS-055E — the transfer is recorded while the draft is open: what was assigned or left
/// aside on its line refuses the validate, a link of its label does not.
#[tokio::test]
async fn bas_055e_a_correction_on_a_line_recorded_since_refuses_the_validate() {
    let (pool, ctx, statement) = account_and_statement(&[("CPAM", "2026-10-06", 60_000)]).await;
    insert_fund_payment_group(&pool, "grp", "cpam", "2026-08-02", 60_000, "ACTIVE").await;
    insert_wire(&pool, "wire-1", "2026-10-06", 60_000, None).await;
    let before = recorded(&pool).await;

    for correction in [
        assign("line-0", &["grp"]),
        assign("line-0", &[]),
        BankStatementCorrection::AssignProcedures {
            line_id: "line-0".to_string(),
            procedure_ids: vec![],
        },
        BankStatementCorrection::AcknowledgeRemainder {
            line_id: "line-0".to_string(),
        },
    ] {
        let result = ctx
            .orchestrator
            .validate_reconciliation("acc-1", &statement, std::slice::from_ref(&correction))
            .await;
        assert!(
            matches!(
                result,
                Err(BankStatementReconciliationError::Task(
                    BankStatementReconciliationTask::LineAlreadyRecorded
                ))
            ),
            "{correction:?}: {result:?}"
        );
    }
    assert_eq!(recorded(&pool).await, before);

    let link = BankStatementCorrection::LinkFund {
        bank_label: "CPAM".to_string(),
        assignment: FundAssignment::Rejected,
    };
    let draft = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &statement, std::slice::from_ref(&link))
        .await
        .expect("draft");
    assert_eq!(
        draft.lines[0].status,
        BankStatementLineStatus::AlreadyRecorded,
        "BAS-055D: a rejection made in the import changes nothing"
    );
    assert_eq!(ctx.validate(&statement, &[link]).await, 0);
}

/// BAS-091, BAS-094 — what the items chosen would cover is what the draft then says of the
/// line, and what is said to go over is refused.
#[tokio::test]
async fn bas_091_the_cover_of_a_choice_is_the_one_the_draft_gives() -> anyhow::Result<()> {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    insert_bank_account(&pool, "acc-1").await;
    insert_fund(&pool, "fund-1", "93", "CPAM 93").await;
    insert_label_mapping(&pool, "map-1", "acc-1", "CPAM93", Some("fund-1")).await;
    for (id, total) in [
        ("group-1", 60_000),
        ("group-2", 25_000),
        ("group-3", 90_000),
    ] {
        insert_fund_payment_group(&pool, id, "fund-1", "2026-01-15", total, "ACTIVE").await;
    }
    let statement = parse_result_with_one_line("CPAM93", "2026-01-15", 100_000);
    let line_id = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &statement, &[])
        .await?
        .lines[0]
        .line_id
        .clone();
    let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    let assign = |group_ids: Vec<String>| BankStatementCorrection::AssignGroups {
        line_id: line_id.clone(),
        group_ids,
    };

    let chosen = ids(&["group-1", "group-2"]);
    let short = ctx
        .orchestrator
        .line_cover(
            100_000,
            ChosenItems::Groups {
                group_ids: chosen.clone(),
            },
        )
        .await?;
    let draft = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &statement, &[assign(chosen)])
        .await?;
    assert_eq!(short.extent, CoverExtent::Short);
    assert_eq!(short.gap_amount, 15_000);
    assert_eq!(short.covered_amount, draft.lines[0].covered_amount);

    let chosen = ids(&["group-1", "group-3"]);
    let over = ctx
        .orchestrator
        .line_cover(
            100_000,
            ChosenItems::Groups {
                group_ids: chosen.clone(),
            },
        )
        .await?;
    let refused = ctx
        .orchestrator
        .compute_reconciliation("acc-1", &statement, &[assign(chosen)])
        .await;
    assert_eq!(over.extent, CoverExtent::Over);
    assert!(matches!(
        refused,
        Err(BankStatementReconciliationError::Task(
            BankStatementReconciliationTask::AssignmentOverflow
        ))
    ));
    Ok(())
}

/// BAS-113 — procedures chosen count at their billed amount, whatever the fund paid.
#[tokio::test]
async fn bas_113_chosen_procedures_cover_their_billed_amount() -> anyhow::Result<()> {
    let pool = setup_pool().await;
    let ctx = build_ctx(&pool);
    insert_patient_and_type(&pool).await;
    for (id, billed) in [
        ("first", 50_000),
        ("second", 30_000),
        ("not chosen", 10_000),
    ] {
        insert_procedure(&pool, id, None, "CREATED", billed, Some(1_000)).await;
    }

    let cover = ctx
        .orchestrator
        .line_cover(
            80_000,
            ChosenItems::Procedures {
                procedure_ids: vec!["first".to_string(), "second".to_string()],
            },
        )
        .await?;

    assert_eq!(cover.covered_amount, 80_000);
    assert_eq!(cover.extent, CoverExtent::Exact);
    Ok(())
}
