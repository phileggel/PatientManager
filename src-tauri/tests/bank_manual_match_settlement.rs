//! Integration tests of the manual bank match, against an in-memory SQLite database: what
//! a bank entry makes of the groups it settles and of the procedures it pays, recorded,
//! edited and deleted.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{
            BankAccount, BankAccountRepository, BankEntryService, BankEntryType, BankError,
            SqliteBankAccountRepository, SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
            CARD_ACCOUNT_ID, CASH_ACCOUNT_ID, CHECK_ACCOUNT_ID,
        },
        fund::{FundPaymentGroupStatus, FundPaymentService, SqliteFundPaymentRepository},
        procedure::{PaymentMethod, ProcedureService, ProcedureStatus, SqliteProcedureRepository},
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::bank_manual_match::{
        BankManualMatchError, BankManualMatchOrchestrator, BankManualMatchTask,
    },
};
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};
use uuid::Uuid;

async fn setup_db() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("Failed to connect");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Migrations failed");
    SqliteBankAccountRepository::new(pool.clone())
        .create_account(
            BankAccount::with_id("bank-acc".to_string(), "Bank".to_string(), None)
                .expect("a valid account"),
        )
        .await
        .expect("seed the bank account");
    pool
}

/// Build orchestrator + hold service handles for post-condition queries.
fn make_components(
    pool: &SqlitePool,
) -> (
    BankManualMatchOrchestrator,
    Arc<FundPaymentService>,
    Arc<ProcedureService>,
) {
    let event_bus = Arc::new(EventBus::new());
    let fund_svc = Arc::new(FundPaymentService::new(
        Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
        event_bus.clone(),
    ));
    let proc_svc = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        event_bus.clone(),
    ));
    let bank_svc = Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        Arc::new(SqliteBankAccountRepository::new(pool.clone())),
        event_bus.clone(),
    ));
    let link_repo = Arc::new(SqliteBankEntryLinkRepository::new(pool.clone()));
    let orchestrator = BankManualMatchOrchestrator::new(
        bank_svc,
        link_repo,
        fund_svc.clone(),
        proc_svc.clone(),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );
    (orchestrator, fund_svc, proc_svc)
}

/// Seed patient, fund, and procedure_type; returns (patient_id, fund_id, proc_type_id).
async fn seed_base(pool: &SqlitePool) -> (String, String, String) {
    let patient_id = Uuid::new_v4().to_string();
    let fund_id = Uuid::new_v4().to_string();
    let proc_type_id = Uuid::new_v4().to_string();

    sqlx::query("INSERT INTO patient (id, is_anonymous) VALUES (?, 0)")
        .bind(&patient_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO fund (id, fund_identifier, name) VALUES (?, 'CPAM93', 'CPAM 93')")
        .bind(&fund_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO procedure_type (id, name, default_amount) VALUES (?, 'Consultation', 100000)",
    )
    .bind(&proc_type_id)
    .execute(pool)
    .await
    .unwrap();

    (patient_id, fund_id, proc_type_id)
}

async fn seed_procedure(
    pool: &SqlitePool,
    patient_id: &str,
    proc_type_id: &str,
    procedure_date: &str,
    status: &str,
    amount: i64,
) -> String {
    let proc_id = Uuid::new_v4().to_string();
    sqlx::query(
        r#"INSERT INTO "procedure" (id, patient_id, procedure_type_id, procedure_date,
           billed_amount, payment_status) VALUES (?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&proc_id)
    .bind(patient_id)
    .bind(proc_type_id)
    .bind(procedure_date)
    .bind(amount)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
    proc_id
}

async fn seed_fund_group(
    pool: &SqlitePool,
    fund_id: &str,
    payment_date: &str,
    total_amount: i64,
    proc_ids: &[String],
    status: &str,
) -> String {
    let group_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO fund_payment_group (id, fund_id, payment_date, total_amount, status)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&group_id)
    .bind(fund_id)
    .bind(payment_date)
    .bind(total_amount)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();

    for proc_id in proc_ids {
        let line_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id)
             VALUES (?, ?, ?)",
        )
        .bind(&line_id)
        .bind(&group_id)
        .bind(proc_id)
        .execute(pool)
        .await
        .unwrap();
    }

    group_id
}

/// R6 — Only Active groups within the 7-day window are returned.
#[tokio::test]
async fn test_get_unsettled_fund_groups_respects_7_day_window() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);

    // Exactly at the window boundary (7 days before 2026-03-15) → included
    let p1 = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-08",
        "RECONCILIATED",
        100_000,
    )
    .await;
    let group_in = seed_fund_group(&pool, &fund_id, "2026-03-08", 100_000, &[p1], "ACTIVE").await;

    // One day outside the window (8 days before) → excluded
    let p2 = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-07",
        "RECONCILIATED",
        100_000,
    )
    .await;
    let group_out = seed_fund_group(&pool, &fund_id, "2026-03-07", 100_000, &[p2], "ACTIVE").await;

    // Within window but already BankPaid (locked) → excluded
    let p3 = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-12",
        "FUND_PAYED",
        100_000,
    )
    .await;
    let group_locked =
        seed_fund_group(&pool, &fund_id, "2026-03-12", 100_000, &[p3], "BANK_PAYED").await;

    let candidates = orchestrator.get_unsettled_fund_groups("2026-03-15").await?;
    let ids: Vec<&str> = candidates.iter().map(|c| c.group_id.as_str()).collect();

    assert_eq!(candidates.len(), 1, "Only one group should be returned");
    assert!(
        ids.contains(&group_in.as_str()),
        "Group at boundary should be included"
    );
    assert!(
        !ids.contains(&group_out.as_str()),
        "Group outside window should be excluded"
    );
    assert!(
        !ids.contains(&group_locked.as_str()),
        "BankPaid group should be excluded"
    );

    Ok(())
}

/// R7 — Creating a FUND transfer marks the group BankPaid and procedures FundPaid.
#[tokio::test]
async fn test_create_fund_transfer_sets_bank_payed_status() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, fund_svc, proc_svc) = make_components(&pool);

    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "RECONCILIATED",
        150_000,
    )
    .await;
    let group_id = seed_fund_group(
        &pool,
        &fund_id,
        "2026-03-10",
        150_000,
        std::slice::from_ref(&proc_id),
        "ACTIVE",
    )
    .await;

    let result = orchestrator
        .create_fund_transfer(
            "bank-acc".to_string(),
            "2026-03-15".to_string(),
            vec![group_id.clone()],
        )
        .await?;

    assert_eq!(result.linked_count, 1);

    let group = fund_svc.read_group(&group_id).await?.unwrap();
    assert_eq!(group.status, FundPaymentGroupStatus::BankPaid);
    assert!(group.is_locked);

    let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
    assert_eq!(procedure.payment_status, ProcedureStatus::FundPaid);
    assert_eq!(
        procedure.confirmed_payment_date,
        NaiveDate::from_ymd_opt(2026, 3, 15)
    );

    Ok(())
}

/// R8 — Deleting a FUND transfer reverts the group to Active and procedures to Reconciled.
#[tokio::test]
async fn test_delete_fund_transfer_reverts_group_to_active() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, fund_svc, proc_svc) = make_components(&pool);

    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "RECONCILIATED",
        150_000,
    )
    .await;
    let group_id = seed_fund_group(
        &pool,
        &fund_id,
        "2026-03-10",
        150_000,
        std::slice::from_ref(&proc_id),
        "ACTIVE",
    )
    .await;

    let result = orchestrator
        .create_fund_transfer(
            "bank-acc".to_string(),
            "2026-03-15".to_string(),
            vec![group_id.clone()],
        )
        .await?;

    orchestrator
        .delete_fund_transfer(result.transfer_id)
        .await?;

    let group = fund_svc.read_group(&group_id).await?.unwrap();
    assert_eq!(group.status, FundPaymentGroupStatus::Active);
    assert!(!group.is_locked);

    let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
    assert_eq!(procedure.payment_status, ProcedureStatus::Reconciled);

    Ok(())
}

/// R9 — Updating a FUND transfer reverts old groups and applies new ones.
#[tokio::test]
async fn test_update_fund_transfer_swaps_groups() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, fund_svc, proc_svc) = make_components(&pool);

    let p1 = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "RECONCILIATED",
        100_000,
    )
    .await;
    let group_a = seed_fund_group(
        &pool,
        &fund_id,
        "2026-03-10",
        100_000,
        std::slice::from_ref(&p1),
        "ACTIVE",
    )
    .await;

    let p2 = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-12",
        "RECONCILIATED",
        200_000,
    )
    .await;
    let group_b = seed_fund_group(
        &pool,
        &fund_id,
        "2026-03-12",
        200_000,
        std::slice::from_ref(&p2),
        "ACTIVE",
    )
    .await;

    let create_result = orchestrator
        .create_fund_transfer(
            "bank-acc".to_string(),
            "2026-03-15".to_string(),
            vec![group_a.clone()],
        )
        .await?;

    orchestrator
        .update_fund_transfer(
            create_result.transfer_id,
            "2026-03-16".to_string(),
            vec![group_b.clone()],
        )
        .await?;

    let ga = fund_svc.read_group(&group_a).await?.unwrap();
    assert_eq!(
        ga.status,
        FundPaymentGroupStatus::Active,
        "Old group should revert to Active"
    );

    let gb = fund_svc.read_group(&group_b).await?.unwrap();
    assert_eq!(
        gb.status,
        FundPaymentGroupStatus::BankPaid,
        "New group should be BankPaid"
    );

    let proc1 = proc_svc.read_procedure(&p1).await?.unwrap();
    assert_eq!(
        proc1.payment_status,
        ProcedureStatus::Reconciled,
        "Old group procedure should revert"
    );

    let proc2 = proc_svc.read_procedure(&p2).await?.unwrap();
    assert_eq!(
        proc2.payment_status,
        ProcedureStatus::FundPaid,
        "New group procedure should be FundPaid"
    );

    Ok(())
}

/// R15 — Creating a direct transfer sets procedures to DirectlyPaid.
#[tokio::test]
async fn test_create_direct_transfer_sets_directly_payed() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, _, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, proc_svc) = make_components(&pool);

    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "CREATED",
        120_000,
    )
    .await;

    let result = orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-15".to_string(),
            BankEntryType::PatientCheck,
            vec![proc_id.clone()],
        )
        .await?;

    assert_eq!(result.linked_count, 1);

    let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
    assert_eq!(procedure.payment_status, ProcedureStatus::DirectlyPaid);
    assert_eq!(
        procedure.confirmed_payment_date,
        NaiveDate::from_ymd_opt(2026, 3, 15)
    );

    Ok(())
}

/// BSM-026, BAC-056 (tickets #455, #518) — a direct payment lands on its type's technical
/// account, whatever account it is sent: none, another one, or an unknown one.
#[tokio::test]
async fn test_create_direct_transfer_sent_another_account_stores_its_technical_account(
) -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, _, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);
    sqlx::query("INSERT INTO bank_account (id, name) VALUES ('acc-other', 'Other bank')")
        .execute(&pool)
        .await?;

    let placements = [
        (BankEntryType::PatientCash, CASH_ACCOUNT_ID),
        (BankEntryType::PatientCheck, CHECK_ACCOUNT_ID),
        (BankEntryType::PatientCreditCard, CARD_ACCOUNT_ID),
    ];
    for (sent, (entry_type, technical)) in ["", "acc-other", "acc-unknown"]
        .into_iter()
        .flat_map(|sent| placements.map(|placement| (sent, placement)))
    {
        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "CREATED",
            120_000,
        )
        .await;

        let result = orchestrator
            .create_direct_transfer(
                sent.to_string(),
                "2026-03-15".to_string(),
                entry_type,
                vec![proc_id],
            )
            .await?;

        let stored: String =
            sqlx::query_scalar("SELECT bank_account_id FROM bank_transfer WHERE id = ?")
                .bind(&result.transfer_id)
                .fetch_one(&pool)
                .await?;
        assert_eq!(stored, technical, "{entry_type:?} sent {sent}");
    }

    Ok(())
}

/// R16 — Deleting a direct transfer reverts procedures to Created.
#[tokio::test]
async fn test_delete_direct_transfer_reverts_procedures_to_created() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, _, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, proc_svc) = make_components(&pool);

    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "CREATED",
        120_000,
    )
    .await;

    let result = orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-15".to_string(),
            BankEntryType::PatientCheck,
            vec![proc_id.clone()],
        )
        .await?;

    orchestrator
        .delete_direct_transfer(result.transfer_id)
        .await?;

    let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
    assert_eq!(procedure.payment_status, ProcedureStatus::Created);
    // R16 — the payment method, date and amount are cleared.
    assert_eq!(procedure.payment_method, PaymentMethod::None);
    assert_eq!(procedure.confirmed_payment_date, None);
    assert_eq!(procedure.paid_amount, None);

    Ok(())
}

/// R18/R19 — Updating a direct transfer reverts old procedures (R19) and applies new ones (R18).
#[tokio::test]
async fn test_update_direct_transfer_swaps_procedures() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, _, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, proc_svc) = make_components(&pool);

    // Procedure A — initially linked to the transfer
    let proc_a = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "CREATED",
        100_000,
    )
    .await;

    // Procedure B — will replace A after the update
    let proc_b = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-12",
        "CREATED",
        200_000,
    )
    .await;

    let create_result = orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-15".to_string(),
            BankEntryType::PatientCheck,
            vec![proc_a.clone()],
        )
        .await?;

    // Update: swap proc_a → proc_b, change date
    orchestrator
        .update_direct_transfer(
            create_result.transfer_id,
            "2026-03-16".to_string(),
            vec![proc_b.clone()],
        )
        .await?;

    // R19 — old procedure reverts to Created
    let pa = proc_svc.read_procedure(&proc_a).await?.unwrap();
    assert_eq!(
        pa.payment_status,
        ProcedureStatus::Created,
        "Old procedure should revert to Created"
    );
    assert!(
        pa.confirmed_payment_date.is_none(),
        "Old procedure payment date should be cleared"
    );

    // R18 — new procedure is DirectlyPaid with new date
    let pb = proc_svc.read_procedure(&proc_b).await?.unwrap();
    assert_eq!(
        pb.payment_status,
        ProcedureStatus::DirectlyPaid,
        "New procedure should be DirectlyPaid"
    );
    assert_eq!(
        pb.confirmed_payment_date,
        NaiveDate::from_ymd_opt(2026, 3, 16),
        "New procedure date should match new transfer date"
    );

    Ok(())
}

/// R21 — get_fund_groups_by_ids returns FundGroupCandidate for BankPaid groups.
#[tokio::test]
async fn test_get_fund_groups_by_ids_returns_candidate_for_bank_payed_group() -> anyhow::Result<()>
{
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);

    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "FUND_PAYED",
        150_000,
    )
    .await;

    // Seed the group already in BankPaid state (as it would be after a FUND transfer).
    let group_id: String = seed_fund_group(
        &pool,
        &fund_id,
        "2026-03-10",
        150_000,
        std::slice::from_ref(&proc_id),
        "BANK_PAYED",
    )
    .await;

    let candidates = orchestrator
        .get_fund_groups_by_ids(vec![group_id.clone()])
        .await?;

    assert_eq!(
        candidates.len(),
        1,
        "Exactly one candidate should be returned"
    );

    let candidate = &candidates[0];
    assert_eq!(candidate.group_id, group_id);
    assert_eq!(candidate.fund_id, fund_id);
    assert_eq!(candidate.payment_date, "2026-03-10");
    assert_eq!(candidate.total_amount, 150_000);

    Ok(())
}

/// R21 — get_fund_groups_by_ids silently skips unknown group IDs.
#[tokio::test]
async fn test_get_fund_groups_by_ids_skips_unknown_ids() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);

    let candidates = orchestrator
        .get_fund_groups_by_ids(vec!["non-existent-id".to_string()])
        .await?;

    assert!(
        candidates.is_empty(),
        "Unknown group IDs should be silently skipped"
    );

    Ok(())
}

/// R21 — get_procedures_by_ids returns DirectPaymentProcedureCandidate for DirectlyPaid procedures.
#[tokio::test]
async fn test_get_procedures_by_ids_returns_candidate_for_directly_payed_procedure(
) -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, _, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, proc_svc) = make_components(&pool);

    // Seed a procedure then create a direct transfer to put it into DirectlyPaid state.
    let proc_id: String = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "CREATED",
        120_000,
    )
    .await;

    orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-12".to_string(),
            BankEntryType::PatientCheck,
            vec![proc_id.clone()],
        )
        .await?;

    let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
    assert_eq!(procedure.payment_status, ProcedureStatus::DirectlyPaid);

    let candidates = orchestrator
        .get_procedures_by_ids(vec![proc_id.clone()])
        .await?;

    assert_eq!(
        candidates.len(),
        1,
        "Exactly one candidate should be returned"
    );

    let candidate = &candidates[0];
    assert_eq!(candidate.procedure_id, proc_id);
    assert_eq!(candidate.patient_id, patient_id);
    assert_eq!(candidate.procedure_date, "2026-03-10");
    assert_eq!(candidate.billed_amount, 120_000);

    Ok(())
}

/// R21 — get_procedures_by_ids returns an empty list for unknown IDs.
#[tokio::test]
async fn test_get_procedures_by_ids_returns_empty_for_unknown_ids() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);

    let candidates = orchestrator
        .get_procedures_by_ids(vec!["non-existent-proc-id".to_string()])
        .await?;

    assert!(
        candidates.is_empty(),
        "Unknown procedure IDs should return empty list"
    );

    Ok(())
}

/// REF-080 — create_direct_transfer rejects FundOutgoingWire (refund-only variant).
#[tokio::test]
async fn test_ref_080_create_direct_transfer_rejects_fund_outgoing_wire() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);

    let err = orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-10".to_string(),
            BankEntryType::FundOutgoingWire,
            vec!["proc-x".to_string()],
        )
        .await
        .expect_err("FundOutgoingWire must be rejected by create_direct_transfer");

    // REF-080: the composite surfaces the bank-BC variant directly on the wire.
    assert!(matches!(
        err,
        BankManualMatchError::Bank(BankError::RefundOnlyVariantRejected)
    ));

    Ok(())
}

// ======================================================================
// R4 — Immutable transfer type guards
// ======================================================================

/// R4 — update_fund_transfer rejects a direct (CHECK) transfer ID.
#[tokio::test]
async fn test_r4_update_fund_transfer_rejects_direct_transfer() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, _, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);

    // Create a CHECK transfer via direct path
    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "CREATED",
        120_000,
    )
    .await;
    let result = orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-10".to_string(),
            BankEntryType::PatientCheck,
            vec![proc_id],
        )
        .await?;

    // Attempt to update it as a FUND transfer — must fail
    let err = orchestrator
        .update_fund_transfer(
            result.transfer_id,
            "2026-03-11".to_string(),
            vec!["group-x".to_string()],
        )
        .await
        .expect_err("Expected error when calling update_fund_transfer on a CHECK transfer");

    assert!(matches!(
        err,
        BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
    ));

    Ok(())
}

/// R4 — update_direct_transfer rejects a FUND transfer ID.
#[tokio::test]
async fn test_r4_update_direct_transfer_rejects_fund_transfer() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);

    // Create a FUND transfer
    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "RECONCILIATED",
        150_000,
    )
    .await;
    let group_id = seed_fund_group(
        &pool,
        &fund_id,
        "2026-03-10",
        150_000,
        std::slice::from_ref(&proc_id),
        "ACTIVE",
    )
    .await;
    let result = orchestrator
        .create_fund_transfer(
            "bank-acc".to_string(),
            "2026-03-10".to_string(),
            vec![group_id],
        )
        .await?;

    // Attempt to update it as a direct transfer — must fail
    let err = orchestrator
        .update_direct_transfer(
            result.transfer_id,
            "2026-03-11".to_string(),
            vec!["proc-x".to_string()],
        )
        .await
        .expect_err("Expected error when calling update_direct_transfer on a FUND transfer");

    assert!(matches!(
        err,
        BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
    ));

    Ok(())
}

/// R4 — delete_fund_transfer rejects a direct (CHECK) transfer ID.
#[tokio::test]
async fn test_r4_delete_fund_transfer_rejects_direct_transfer() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, _, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);

    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "CREATED",
        120_000,
    )
    .await;
    let result = orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-10".to_string(),
            BankEntryType::PatientCheck,
            vec![proc_id],
        )
        .await?;

    let err = orchestrator
        .delete_fund_transfer(result.transfer_id)
        .await
        .expect_err("Expected error when calling delete_fund_transfer on a CHECK transfer");

    assert!(matches!(
        err,
        BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
    ));

    Ok(())
}

/// R4 — delete_direct_transfer rejects a FUND transfer ID.
#[tokio::test]
async fn test_r4_delete_direct_transfer_rejects_fund_transfer() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);

    let proc_id = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "RECONCILIATED",
        150_000,
    )
    .await;
    let group_id = seed_fund_group(
        &pool,
        &fund_id,
        "2026-03-10",
        150_000,
        std::slice::from_ref(&proc_id),
        "ACTIVE",
    )
    .await;
    let result = orchestrator
        .create_fund_transfer(
            "bank-acc".to_string(),
            "2026-03-10".to_string(),
            vec![group_id],
        )
        .await?;

    let err = orchestrator
        .delete_direct_transfer(result.transfer_id)
        .await
        .expect_err("Expected error when calling delete_direct_transfer on a FUND transfer");

    assert!(matches!(
        err,
        BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
    ));

    Ok(())
}

/// BSM-060 — every fund's wire is read with the groups it settles; one that settles
/// none reads 0, and no other bank entry is listed.
#[tokio::test]
async fn test_bsm_060_every_fund_wire_is_read_with_the_groups_it_settles() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
    let (orchestrator, _, _) = make_components(&pool);
    let mut group_ids = Vec::new();
    for day in ["2026-03-09", "2026-03-10"] {
        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            day,
            "RECONCILIATED",
            50_000,
        )
        .await;
        group_ids.push(seed_fund_group(&pool, &fund_id, day, 50_000, &[proc_id], "ACTIVE").await);
    }
    let settling = orchestrator
        .create_fund_transfer("bank-acc".to_string(), "2026-03-15".to_string(), group_ids)
        .await?;
    // A wire the #732 repair left with no group (BSM-038D).
    sqlx::query(
        "INSERT INTO bank_transfer (id, transfer_date, amount, transfer_type, bank_account_id)
         VALUES ('orphan-wire', '2026-03-16', 50000, 'FUND', 'bank-acc')",
    )
    .execute(&pool)
    .await?;
    let paid = seed_procedure(
        &pool,
        &patient_id,
        &proc_type_id,
        "2026-03-11",
        "CREATED",
        30_000,
    )
    .await;
    orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-15".to_string(),
            BankEntryType::PatientCheck,
            vec![paid],
        )
        .await?;

    let wires = orchestrator.get_fund_wires().await?;

    // The latest wire first (2026-03-16), as `read_direct_payments` orders them.
    let counts: Vec<(String, u32)> = wires
        .into_iter()
        .map(|w| (w.wire.id, w.settled_group_count))
        .collect();
    assert_eq!(
        counts,
        vec![("orphan-wire".to_string(), 0), (settling.transfer_id, 2)]
    );
    Ok(())
}
