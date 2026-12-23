//! Integration tests against an in-memory SQLite database: a bank entry that is
//! refused or fails changes nothing and publishes nothing (BSM-034, #461), a
//! selection is checked (BSM-036), what an edit keeps follows its date (BSM-035).

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{
            BankEntryService, BankEntryType, BankError, SqliteBankAccountRepository,
            SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
        },
        fund::{
            FundError, FundPaymentGroupStatus, FundPaymentService, SqliteFundPaymentRepository,
        },
        procedure::{
            PaymentMethod, ProcedureError, ProcedureService, ProcedureStatus,
            SqliteProcedureRepository,
        },
    },
    shared::{
        event_bus::{BankEntryUpdated, EventBus, FundPaymentGroupUpdated, ProcedureUpdated},
        uow::SqlxTransactionManager,
    },
    use_cases::bank_manual_match::{
        BankEntryEdit, BankManualMatchError, BankManualMatchOrchestrator, BankManualMatchTask,
    },
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;
use tokio::sync::broadcast::Receiver;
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
    sqlx::query("INSERT INTO bank_account (id, name) VALUES ('bank-acc', 'Bank')")
        .execute(&pool)
        .await
        .expect("seed the bank account");
    pool
}

fn make_components_on(
    pool: &SqlitePool,
    event_bus: Arc<EventBus>,
) -> (
    BankManualMatchOrchestrator,
    Arc<FundPaymentService>,
    Arc<ProcedureService>,
) {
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
        event_bus,
    ));
    let orchestrator = BankManualMatchOrchestrator::new(
        bank_svc,
        Arc::new(SqliteBankEntryLinkRepository::new(pool.clone())),
        fund_svc.clone(),
        proc_svc.clone(),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );
    (orchestrator, fund_svc, proc_svc)
}

fn make_components(
    pool: &SqlitePool,
) -> (
    BankManualMatchOrchestrator,
    Arc<FundPaymentService>,
    Arc<ProcedureService>,
) {
    make_components_on(pool, Arc::new(EventBus::new()))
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

/// What a bank entry command can change, to compare before and after.
async fn stored(pool: &SqlitePool) -> Vec<String> {
    let mut rows: Vec<(String,)> = sqlx::query_as(
        r#"SELECT 'procedure ' || id || ' ' || payment_status || ' ' || payment_method || ' ' || COALESCE(confirmed_payment_date, '') || ' ' || COALESCE(paid_amount, '') FROM "procedure"
           UNION ALL SELECT 'group ' || id || ' ' || status FROM fund_payment_group
           UNION ALL SELECT 'entry ' || id || ' ' || transfer_date || ' ' || amount FROM bank_transfer
           UNION ALL SELECT 'group link ' || bank_transfer_id || ' ' || fund_payment_group_id FROM bank_transfer_fund_group_link
           UNION ALL SELECT 'procedure link ' || bank_transfer_id || ' ' || procedure_id FROM bank_transfer_procedure_link"#,
    )
    .fetch_all(pool)
    .await
    .expect("stored rows");
    rows.sort();
    rows.into_iter().map(|(row,)| row).collect()
}

/// The last write of a command refuses: a group that becomes bank paid.
async fn refuse_bank_paid_group(pool: &SqlitePool) {
    sqlx::query(
        "CREATE TRIGGER refuse_group BEFORE UPDATE ON fund_payment_group WHEN NEW.status = 'BANK_PAYED' BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(pool)
    .await
    .expect("trigger");
}

/// The last write of a command refuses: a procedure that becomes directly paid.
async fn refuse_directly_paid_procedure(pool: &SqlitePool) {
    sqlx::query(
        r#"CREATE TRIGGER refuse_procedure BEFORE UPDATE ON "procedure" WHEN NEW.payment_status = 'DIRECTLY_PAYED' BEGIN SELECT RAISE(ABORT, 'refused'); END"#,
    )
    .execute(pool)
    .await
    .expect("trigger");
}

/// The last write of a deletion refuses: the bank entry's own row.
async fn refuse_entry_deletion(pool: &SqlitePool) {
    sqlx::query(
        "CREATE TRIGGER refuse_entry BEFORE DELETE ON bank_transfer BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(pool)
    .await
    .expect("trigger");
}

/// Two groups of one reconciled procedure each; the first is settled by a bank entry.
async fn fund_scene(
    pool: &SqlitePool,
    orchestrator: &BankManualMatchOrchestrator,
) -> (String, String, String) {
    let (patient_id, fund_id, proc_type_id) = seed_base(pool).await;
    let mut groups = vec![];
    for date in ["2026-03-10", "2026-03-12"] {
        let procedure = seed_procedure(
            pool,
            &patient_id,
            &proc_type_id,
            date,
            "RECONCILIATED",
            100_000,
        )
        .await;
        groups.push(
            seed_fund_group(
                pool,
                &fund_id,
                date,
                100_000,
                std::slice::from_ref(&procedure),
                "ACTIVE",
            )
            .await,
        );
    }
    let entry = orchestrator
        .create_fund_transfer(
            "bank-acc".to_string(),
            "2026-03-15".to_string(),
            vec![groups[0].clone()],
        )
        .await
        .expect("the first entry");
    (entry.transfer_id, groups[0].clone(), groups[1].clone())
}

/// Two created procedures; the first is paid by a direct entry.
async fn direct_scene(
    pool: &SqlitePool,
    orchestrator: &BankManualMatchOrchestrator,
) -> (String, String, String) {
    let (patient_id, _, proc_type_id) = seed_base(pool).await;
    let first = seed_procedure(
        pool,
        &patient_id,
        &proc_type_id,
        "2026-03-10",
        "CREATED",
        100_000,
    )
    .await;
    let second = seed_procedure(
        pool,
        &patient_id,
        &proc_type_id,
        "2026-03-12",
        "CREATED",
        200_000,
    )
    .await;
    let entry = orchestrator
        .create_direct_transfer(
            "cash-account-default".to_string(),
            "2026-03-15".to_string(),
            BankEntryType::PatientCheck,
            vec![first.clone()],
        )
        .await
        .expect("the first entry");
    (entry.transfer_id, first, second)
}

/// The three events a bank entry command can raise, listened to from now on.
struct Listeners {
    entries: Receiver<BankEntryUpdated>,
    groups: Receiver<FundPaymentGroupUpdated>,
    procedures: Receiver<ProcedureUpdated>,
}

impl Listeners {
    fn on(bus: &EventBus) -> Self {
        Self {
            entries: bus.subscribe::<BankEntryUpdated>().expect("subscribe"),
            groups: bus
                .subscribe::<FundPaymentGroupUpdated>()
                .expect("subscribe"),
            procedures: bus.subscribe::<ProcedureUpdated>().expect("subscribe"),
        }
    }

    fn assert_silent(&mut self) {
        assert!(self.entries.try_recv().is_err(), "no BankEntryUpdated");
        assert!(
            self.groups.try_recv().is_err(),
            "no FundPaymentGroupUpdated"
        );
        assert!(self.procedures.try_recv().is_err(), "no ProcedureUpdated");
    }
}

async fn on_a_bus(pool: &SqlitePool) -> (BankManualMatchOrchestrator, Arc<EventBus>) {
    let bus = Arc::new(EventBus::new());
    let (orchestrator, _, _) = make_components_on(pool, bus.clone());
    (orchestrator, bus)
}

const CHECK: BankEntryType = BankEntryType::PatientCheck;

fn account() -> String {
    "bank-acc".to_string()
}

fn date() -> String {
    "2026-03-16".to_string()
}

#[tokio::test]
async fn test_bsm_034_a_failed_fund_creation_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (_, _, free_group) = fund_scene(&pool, &orchestrator).await;
    refuse_bank_paid_group(&pool).await;
    let before = stored(&pool).await;
    let mut listeners = Listeners::on(&bus);

    let result = orchestrator
        .create_fund_transfer(account(), date(), vec![free_group])
        .await;

    assert!(result.is_err());
    assert_eq!(stored(&pool).await, before);
    listeners.assert_silent();
}

#[tokio::test]
async fn test_bsm_034_a_failed_direct_creation_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (_, _, free_procedure) = direct_scene(&pool, &orchestrator).await;
    refuse_directly_paid_procedure(&pool).await;
    let before = stored(&pool).await;
    let mut listeners = Listeners::on(&bus);

    let result = orchestrator
        .create_direct_transfer(account(), date(), CHECK, vec![free_procedure])
        .await;

    assert!(result.is_err());
    assert_eq!(stored(&pool).await, before);
    listeners.assert_silent();
}

#[tokio::test]
async fn test_bsm_034_a_failed_fund_edit_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (entry, _, free_group) = fund_scene(&pool, &orchestrator).await;
    refuse_bank_paid_group(&pool).await;
    let before = stored(&pool).await;
    let mut listeners = Listeners::on(&bus);

    let result = orchestrator
        .update_fund_transfer(entry, date(), vec![free_group])
        .await;

    assert!(result.is_err());
    assert_eq!(stored(&pool).await, before);
    listeners.assert_silent();
}

#[tokio::test]
async fn test_bsm_034_a_failed_direct_edit_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (entry, _, free_procedure) = direct_scene(&pool, &orchestrator).await;
    refuse_directly_paid_procedure(&pool).await;
    let before = stored(&pool).await;
    let mut listeners = Listeners::on(&bus);

    let result = orchestrator
        .update_direct_transfer(entry, date(), vec![free_procedure])
        .await;

    assert!(result.is_err());
    assert_eq!(stored(&pool).await, before);
    listeners.assert_silent();
}

#[tokio::test]
async fn test_bsm_040_a_failed_fund_deletion_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (entry, _, _) = fund_scene(&pool, &orchestrator).await;
    refuse_entry_deletion(&pool).await;
    let before = stored(&pool).await;
    let mut listeners = Listeners::on(&bus);

    let result = orchestrator.delete_fund_transfer(entry).await;

    assert!(result.is_err());
    assert_eq!(stored(&pool).await, before);
    listeners.assert_silent();
}

#[tokio::test]
async fn test_bsm_040_a_failed_direct_deletion_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (entry, _, _) = direct_scene(&pool, &orchestrator).await;
    refuse_entry_deletion(&pool).await;
    let before = stored(&pool).await;
    let mut listeners = Listeners::on(&bus);

    let result = orchestrator.delete_direct_transfer(entry).await;

    assert!(result.is_err());
    assert_eq!(stored(&pool).await, before);
    listeners.assert_silent();
}

/// A deletion of an unknown entry, or of the other kind (R4), is refused.
#[tokio::test]
async fn test_bsm_040_a_refused_deletion_changes_nothing() {
    let fund_pool = setup_db().await;
    let (fund_side, fund_bus) = on_a_bus(&fund_pool).await;
    let (fund_entry, _, _) = fund_scene(&fund_pool, &fund_side).await;
    let fund_before = stored(&fund_pool).await;
    let mut fund_listeners = Listeners::on(&fund_bus);

    let unknown = fund_side.delete_fund_transfer("unknown".to_string()).await;
    let wrong_kind = fund_side.delete_direct_transfer(fund_entry).await;

    assert!(matches!(
        unknown,
        Err(BankManualMatchError::Bank(
            BankError::TransferNotFound { .. }
        ))
    ));
    assert!(matches!(
        wrong_kind,
        Err(BankManualMatchError::Task(
            BankManualMatchTask::WrongTransferType
        ))
    ));
    assert_eq!(stored(&fund_pool).await, fund_before);
    fund_listeners.assert_silent();

    let direct_pool = setup_db().await;
    let (direct_side, direct_bus) = on_a_bus(&direct_pool).await;
    let (direct_entry, _, _) = direct_scene(&direct_pool, &direct_side).await;
    let direct_before = stored(&direct_pool).await;
    let mut direct_listeners = Listeners::on(&direct_bus);

    let other_kind = direct_side.delete_fund_transfer(direct_entry).await;

    assert!(matches!(
        other_kind,
        Err(BankManualMatchError::Task(
            BankManualMatchTask::WrongTransferType
        ))
    ));
    assert_eq!(stored(&direct_pool).await, direct_before);
    direct_listeners.assert_silent();
}

/// A deletion removes the entry and its links, and raises each event once,
/// after it committed.
#[tokio::test]
async fn test_bsm_040_a_committed_deletion_raises_each_event_once() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (entry, _, _) = fund_scene(&pool, &orchestrator).await;
    let mut listeners = Listeners::on(&bus);

    orchestrator
        .delete_fund_transfer(entry)
        .await
        .expect("the deletion commits");

    assert!(
        !stored(&pool)
            .await
            .iter()
            .any(|row| row.starts_with("entry ") || row.starts_with("group link ")),
        "the entry and its links are gone"
    );
    assert!(listeners.entries.try_recv().is_ok());
    assert!(listeners.groups.try_recv().is_ok());
    assert!(listeners.procedures.try_recv().is_ok());
    listeners.assert_silent();
}

/// The case the issue names: the new selection is refused after the old
/// groups were reverted.
#[tokio::test]
async fn test_bsm_034_a_fund_edit_refused_on_its_selection_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);
    let (entry, _, _) = fund_scene(&pool, &orchestrator).await;
    let before = stored(&pool).await;

    let result = orchestrator
        .update_fund_transfer(entry, date(), vec!["unknown".to_string()])
        .await;

    assert!(matches!(
        result,
        Err(BankManualMatchError::Fund(
            FundError::PaymentGroupNotFound { .. }
        ))
    ));
    assert_eq!(stored(&pool).await, before);
}

#[tokio::test]
async fn test_bsm_034_a_fund_creation_refused_on_its_selection_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);
    fund_scene(&pool, &orchestrator).await;
    let before = stored(&pool).await;

    let result = orchestrator
        .create_fund_transfer(account(), date(), vec!["unknown".to_string()])
        .await;

    assert!(matches!(
        result,
        Err(BankManualMatchError::Fund(
            FundError::PaymentGroupNotFound { .. }
        ))
    ));
    assert_eq!(stored(&pool).await, before);
}

#[tokio::test]
async fn test_bsm_034_an_edit_refused_on_its_amount_changes_nothing() {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);
    let (entry, _, free_procedure) = direct_scene(&pool, &orchestrator).await;
    sqlx::query(r#"UPDATE "procedure" SET billed_amount = 0 WHERE id = ?"#)
        .bind(&free_procedure)
        .execute(&pool)
        .await
        .expect("no amount");
    let before = stored(&pool).await;

    let result = orchestrator
        .update_direct_transfer(entry, date(), vec![free_procedure])
        .await;

    assert!(matches!(
        result,
        Err(BankManualMatchError::Bank(BankError::AmountNotPositive))
    ));
    assert_eq!(stored(&pool).await, before);
}

/// BSM-036: an unknown procedure beside a known one, in a creation and an edit.
#[tokio::test]
async fn test_bsm_036_an_unknown_procedure_refuses_the_selection() {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);
    let (entry, kept, free_procedure) = direct_scene(&pool, &orchestrator).await;
    let before = stored(&pool).await;

    let created = orchestrator
        .create_direct_transfer(
            account(),
            date(),
            CHECK,
            vec![free_procedure, "unknown".to_string()],
        )
        .await;
    let edited = orchestrator
        .update_direct_transfer(entry, date(), vec![kept, "unknown".to_string()])
        .await;

    assert!(matches!(
        created,
        Err(BankManualMatchError::Procedure(
            ProcedureError::ProcedureNotFound { .. }
        ))
    ));
    assert!(matches!(
        edited,
        Err(BankManualMatchError::Procedure(
            ProcedureError::ProcedureNotFound { .. }
        ))
    ));
    assert_eq!(stored(&pool).await, before);
}

/// BSM-036: an edit answered unchanged is not judged, and a refusal names the first
/// procedure that does not exist, in the order the selection holds them.
#[tokio::test]
async fn test_bsm_036_an_unchanged_edit_is_not_judged_and_a_refusal_names_the_first() {
    let pool = setup_db().await;
    let (orchestrator, _, _) = make_components(&pool);
    let (entry, kept, _) = direct_scene(&pool, &orchestrator).await;

    let unchanged = orchestrator
        .update_direct_transfer(entry.clone(), "2026-03-15".to_string(), vec![kept.clone()])
        .await;
    let refused = orchestrator
        .update_direct_transfer(
            entry,
            date(),
            vec![
                kept,
                "first-unknown".to_string(),
                "second-unknown".to_string(),
            ],
        )
        .await;

    assert!(matches!(unchanged, Ok(BankEntryEdit::Unchanged)));
    assert!(matches!(
        refused,
        Err(BankManualMatchError::Procedure(
            ProcedureError::ProcedureNotFound { procedure_id }
        )) if procedure_id == "first-unknown"
    ));
}

/// An edit raises each event once, after it committed.
#[tokio::test]
async fn test_bsm_034_a_committed_edit_raises_each_event_once() {
    let pool = setup_db().await;
    let (orchestrator, bus) = on_a_bus(&pool).await;
    let (entry, _, free_group) = fund_scene(&pool, &orchestrator).await;
    let mut listeners = Listeners::on(&bus);

    orchestrator
        .update_fund_transfer(entry, date(), vec![free_group])
        .await
        .expect("the edit commits");

    assert!(listeners.entries.try_recv().is_ok());
    assert!(listeners.groups.try_recv().is_ok());
    assert!(listeners.procedures.try_recv().is_ok());
    listeners.assert_silent();
}

/// A group or procedure kept by an edit ends settled on the new date, as if
/// it had been reverted and applied.
#[tokio::test]
async fn test_bsm_035_an_edit_keeps_what_stays_selected_settled() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (orchestrator, fund_svc, proc_svc) = make_components(&pool);
    let (entry, kept, added) = fund_scene(&pool, &orchestrator).await;
    sqlx::query(r#"UPDATE "procedure" SET payment_status = 'PARTIALLY_FUND_PAYED' WHERE payment_status = 'FUND_PAYED'"#)
        .execute(&pool)
        .await?;

    orchestrator
        .update_fund_transfer(
            entry,
            "2026-03-16".to_string(),
            vec![kept.clone(), added.clone()],
        )
        .await?;

    for group_id in [&kept, &added] {
        let group = fund_svc.read_group(group_id).await?.expect("the group");
        assert_eq!(group.status, FundPaymentGroupStatus::BankPaid);
        assert!(group.is_locked);
    }
    let kept_line = fund_svc
        .read_group(&kept)
        .await?
        .expect("the group")
        .lines
        .remove(0);
    let procedure = proc_svc
        .read_procedure(&kept_line.procedure_id)
        .await?
        .expect("the procedure");
    assert_eq!(procedure.payment_status, ProcedureStatus::PartiallyFundPaid);
    assert_eq!(
        procedure.confirmed_payment_date,
        NaiveDate::from_ymd_opt(2026, 3, 16)
    );
    Ok(())
}

#[tokio::test]
async fn test_bsm_035_a_direct_edit_keeps_what_stays_selected_paid() -> anyhow::Result<()> {
    let pool = setup_db().await;
    let (orchestrator, _, proc_svc) = make_components(&pool);
    let (entry, kept, added) = direct_scene(&pool, &orchestrator).await;

    orchestrator
        .update_direct_transfer(
            entry,
            "2026-03-16".to_string(),
            vec![kept.clone(), added.clone()],
        )
        .await?;

    for procedure_id in [&kept, &added] {
        let procedure = proc_svc
            .read_procedure(procedure_id)
            .await?
            .expect("the procedure");
        assert_eq!(procedure.payment_status, ProcedureStatus::DirectlyPaid);
        assert_eq!(procedure.payment_method, PaymentMethod::Check);
        assert_eq!(
            procedure.confirmed_payment_date,
            NaiveDate::from_ymd_opt(2026, 3, 16)
        );
    }
    Ok(())
}

/// #656 — the direct payments are the patients' payments received: neither a fund's wire
/// nor a refund (REF-110), the latest first.
#[tokio::test]
async fn test_656_the_direct_payments_leave_out_the_wires_and_the_refunds() {
    let pool = setup_db().await;
    for (id, date, amount, transfer_type) in [
        ("check", "2026-03-10", 60_000, "CHECK"),
        ("wire", "2026-03-11", 124_000, "FUND"),
        ("cash", "2026-03-12", 25_000, "CASH"),
        ("refund-check", "2026-03-13", -60_000, "CHECK"),
        ("refund-wire", "2026-03-14", -60_000, "OUTGOING_WIRE"),
    ] {
        sqlx::query(
            "INSERT INTO bank_transfer (id, transfer_date, amount, transfer_type, bank_account_id) \
             VALUES (?, ?, ?, ?, 'bank-acc')",
        )
        .bind(id)
        .bind(date)
        .bind(amount)
        .bind(transfer_type)
        .execute(&pool)
        .await
        .expect("seed the bank entry");
    }
    let service = BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        Arc::new(SqliteBankAccountRepository::new(pool.clone())),
        Arc::new(EventBus::new()),
    );

    let payments = service.read_direct_payments().await.expect("read");

    let ids: Vec<&str> = payments.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["cash", "check"]);
}
