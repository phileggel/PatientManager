//! Integration tests for writing off a procedure's awaited amount (PRO-340 to
//! PRO-344, #597) against an in-memory SQLite database: the write-off and its
//! undo, their refusals, the unpaid list it leaves, and a real payment that
//! clears it.

#[path = "common/bank.rs"]
mod bank;
use bank::{bank_entries, bank_links};

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{
            BankEntryService, BankEntryType, SqliteBankAccountRepository,
            SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
        },
        fund::{
            FundPaymentService, FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            AwaitedFrom, ListedProcedure, ProcedureError, ProcedureService, ProcedureStatus,
            SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{
        event_bus::{EventBus, ProcedureUpdated},
        uow::SqlxTransactionManager,
    },
    use_cases::{
        bank_manual_match::BankManualMatchOrchestrator,
        fund_payment_manual_management::FundPaymentManualManagementOrchestrator,
        fund_payment_reconciliation::{
            FundPaymentGroupCandidate, FundPaymentReconciliationOrchestrator,
        },
        procedure_orchestration::{ProcedureEdit, ProcedureOrchestrationService},
    },
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

#[path = "common/statement.rs"]
mod statement;
use statement::whole_payment;

struct Ctx {
    procedures: Arc<ProcedureService>,
    orchestration: ProcedureOrchestrationService,
    auto_match: FundPaymentReconciliationOrchestrator,
    manual_match: FundPaymentManualManagementOrchestrator,
    patients: Arc<PatientService>,
    bank: BankManualMatchOrchestrator,
    bus: Arc<EventBus>,
    pool: SqlitePool,
}

async fn setup() -> Ctx {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("in-memory SQLite pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    let bus = Arc::new(EventBus::new());
    let procedures = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        bus.clone(),
    ));
    let writes = Arc::new(SqlxTransactionManager::new(pool.clone()));
    let fund_repo = Arc::new(SqliteFundRepository::new(pool.clone()));
    let funds = Arc::new(FundService::new(fund_repo.clone(), bus.clone()));
    let fund_payments = Arc::new(FundPaymentService::new(
        Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
        bus.clone(),
    ));
    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let patients = Arc::new(PatientService::new(patient_repo.clone(), bus.clone()));
    let orchestration = ProcedureOrchestrationService {
        context_procedure_service: procedures.clone(),
        patient_repository: patient_repo,
        procedure_type_repository: Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
        fund_repository: fund_repo,
        procedure_refund_repository: Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        patient_service: patients.clone(),
        bank_entries: bank_entries(&pool, &bus),
        bank_links: bank_links(&pool),
        tracking: writes.clone(),
    };
    let auto_match = FundPaymentReconciliationOrchestrator::new(
        funds.clone(),
        procedures.clone(),
        fund_payments.clone(),
        writes.clone(),
    );
    let manual_match = FundPaymentManualManagementOrchestrator::new(
        procedures.clone(),
        funds,
        fund_payments,
        writes,
    );
    let bank = BankManualMatchOrchestrator::new(
        Arc::new(BankEntryService::new(
            Arc::new(SqliteBankEntryRepository::new(pool.clone())),
            Arc::new(SqliteBankAccountRepository::new(pool.clone())),
            bus.clone(),
        )),
        Arc::new(SqliteBankEntryLinkRepository::new(pool.clone())),
        Arc::new(FundPaymentService::new(
            Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
            bus.clone(),
        )),
        procedures.clone(),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );
    Ctx {
        procedures,
        orchestration,
        auto_match,
        manual_match,
        patients,
        bank,
        bus,
        pool,
    }
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
}

/// A procedure of `date`, billed 45,00 €, in `status` with `paid` received.
async fn seed(pool: &SqlitePool, id: &str, date: &str, status: &str, paid: Option<i64>) {
    for statement in [
        "INSERT OR IGNORE INTO patient (id, is_anonymous) VALUES ('patient-1', 0)",
        "INSERT OR IGNORE INTO procedure_type (id, name, default_amount) VALUES ('type-1', 'Séance', 45000)",
    ] {
        sqlx::query(statement).execute(pool).await.expect("seed");
    }
    sqlx::query(
        r#"INSERT INTO "procedure" (id, patient_id, procedure_type_id, procedure_date, billed_amount, paid_amount, payment_status)
           VALUES (?, 'patient-1', 'type-1', ?, 45000, ?, ?)"#,
    )
    .bind(id)
    .bind(date)
    .bind(paid)
    .bind(status)
    .execute(pool)
    .await
    .expect("seed the procedure");
}

async fn read(ctx: &Ctx, id: &str) -> patient_manager_app::context::procedure::Procedure {
    ctx.procedures
        .read_procedure(id)
        .await
        .expect("read")
        .expect("stored")
}

/// PRO-340, PRO-330: written off, it is signalled and leaves the unpaid list;
/// PRO-341: undone, it is back in it. Examples PRO-330a, PRO-341a.
#[tokio::test]
async fn pro_340_341_330a_341a_a_write_off_leaves_the_unpaid_list_until_undone() {
    let ctx = setup().await;
    seed(&ctx.pool, "proc-1", "2026-06-10", "CREATED", None).await;
    let mut events = ctx.bus.subscribe::<ProcedureUpdated>().expect("subscribe");

    let written_off = ctx
        .procedures
        .write_off_procedure("proc-1", today())
        .await
        .expect("awaits 45,00 €");
    let unpaid_while_written_off = ctx
        .procedures
        .read_unpaid_procedures("2026-06", "2026-06")
        .await
        .expect("a valid period");

    assert_eq!(written_off.written_off_on(), Some(today()));
    assert_eq!(written_off.payment_status, ProcedureStatus::Created);
    assert!(events.try_recv().is_ok(), "PRO-340: ProcedureUpdated");
    assert!(unpaid_while_written_off.is_empty());

    ctx.procedures
        .undo_procedure_write_off("proc-1")
        .await
        .expect("written off");
    let unpaid = ctx
        .procedures
        .read_unpaid_procedures("2026-06", "2026-06")
        .await
        .expect("a valid period");

    assert!(events.try_recv().is_ok(), "PRO-341: ProcedureUpdated");
    assert_eq!(unpaid.len(), 1);
    assert_eq!(read(&ctx, "proc-1").await.written_off_on(), None);
}

/// PRO-340A, PRO-341A: each refusal named, nothing written, nothing signalled.
#[tokio::test]
async fn pro_340a_341a_refusals_change_nothing() {
    let ctx = setup().await;
    seed(&ctx.pool, "paid", "2026-06-10", "FUND_PAYED", Some(45000)).await;
    seed(&ctx.pool, "open", "2026-06-11", "CREATED", None).await;
    let mut events = ctx.bus.subscribe::<ProcedureUpdated>().expect("subscribe");

    let unknown = ctx.procedures.write_off_procedure("nope", today()).await;
    let paid = ctx.procedures.write_off_procedure("paid", today()).await;
    let not_written_off = ctx.procedures.undo_procedure_write_off("open").await;
    let unknown_undo = ctx.procedures.undo_procedure_write_off("nope").await;

    assert!(matches!(
        unknown,
        Err(ProcedureError::ProcedureNotFound { .. })
    ));
    assert!(matches!(
        paid,
        Err(ProcedureError::ProcedureAwaitsNothing { .. })
    ));
    assert!(matches!(
        not_written_off,
        Err(ProcedureError::ProcedureNotWrittenOff { .. })
    ));
    assert!(matches!(
        unknown_undo,
        Err(ProcedureError::ProcedureNotFound { .. })
    ));
    assert_eq!(read(&ctx, "paid").await.written_off_on(), None);
    assert!(events.try_recv().is_err(), "nothing signalled");

    ctx.procedures
        .write_off_procedure("open", today())
        .await
        .expect("awaits 45,00 €");
    let again = ctx.procedures.write_off_procedure("open", today()).await;
    assert!(matches!(
        again,
        Err(ProcedureError::ProcedureAlreadyWrittenOff { .. })
    ));
}

/// PRO-342A, PRO-343, PRO-343A: a written-off procedure is paid directly as
/// any other; the payment clears its write-off, and removing the payment does
/// not bring it back. Example PRO-343Aa (PRO-343a is a statement's: `pro_342a_343a_…`).
#[tokio::test]
async fn pro_343_343aa_a_direct_payment_clears_the_write_off_for_good() {
    let ctx = setup().await;
    seed(&ctx.pool, "proc-1", "2026-06-10", "CREATED", None).await;
    ctx.procedures
        .write_off_procedure("proc-1", today())
        .await
        .expect("awaits 45,00 €");

    let payment = ctx
        .bank
        .create_direct_transfer(
            String::new(),
            "2026-12-12".to_string(),
            BankEntryType::PatientCash,
            vec!["proc-1".to_string()],
        )
        .await
        .expect("PRO-342A: paid as any other");
    let paid = read(&ctx, "proc-1").await;
    assert_eq!(paid.payment_status, ProcedureStatus::DirectlyPaid);
    assert_eq!(paid.written_off_on(), None, "PRO-343");

    ctx.bank
        .delete_direct_transfer(payment.transfer_id)
        .await
        .expect("the payment removed");
    let unpaid_again = read(&ctx, "proc-1").await;

    assert_eq!(unpaid_again.payment_status, ProcedureStatus::Created);
    assert_eq!(unpaid_again.written_off_on(), None, "PRO-343A");
}

/// PRO-344: every written-off procedure, whatever its month, by date.
#[tokio::test]
async fn pro_344_the_written_off_procedures_are_listed_whatever_their_month() {
    let ctx = setup().await;
    seed(&ctx.pool, "september", "2026-09-03", "CREATED", None).await;
    seed(
        &ctx.pool,
        "june",
        "2026-06-10",
        "PARTIALLY_RECONCILED",
        Some(20000),
    )
    .await;
    seed(&ctx.pool, "kept", "2026-07-01", "CREATED", None).await;
    for id in ["september", "june"] {
        ctx.procedures
            .write_off_procedure(id, today())
            .await
            .expect("awaits an amount");
    }

    let listed: Vec<String> = ctx
        .procedures
        .read_written_off_procedures()
        .await
        .expect("read")
        .into_iter()
        .map(|line| line.procedure.id)
        .collect();

    assert_eq!(listed, vec!["june".to_string(), "september".to_string()]);
}

/// PRO-342A: a written-off procedure is deleted as it would be without its
/// write-off, by the context's service. Example PRO-342Aa, through the
/// orchestration: `pro_342aa_…`.
#[tokio::test]
async fn pro_342a_a_written_off_procedure_is_deleted_by_its_service() {
    let ctx = setup().await;
    seed(&ctx.pool, "proc-1", "2026-06-10", "CREATED", None).await;
    ctx.procedures
        .write_off_procedure("proc-1", today())
        .await
        .expect("awaits 45,00 €");

    let deleted = ctx
        .procedures
        .delete_procedure("proc-1")
        .await
        .expect("deleted");

    assert!(deleted);
    assert!(ctx
        .procedures
        .read_procedure("proc-1")
        .await
        .expect("read")
        .is_none());
}

/// A procedure the Excel import recorded on 15/01/2026, billed 50,00 €, awaited from
/// « Caisse 931 ».
async fn seed_import(pool: &SqlitePool, id: &str, status: &str, paid: i64) {
    seed(pool, id, "2026-01-15", status, Some(paid)).await;
    sqlx::query("INSERT OR IGNORE INTO fund (id, fund_identifier, name) VALUES ('fund-931', '931', 'Caisse 931')")
        .execute(pool)
        .await
        .expect("seed the fund");
    sqlx::query(
        r#"UPDATE "procedure" SET fund_id = 'fund-931', billed_amount = 50000 WHERE id = ?"#,
    )
    .bind(id)
    .execute(pool)
    .await
    .expect("seed the import");
}

/// « En attente » with no filter on: every listed procedure's statistics.
async fn awaited_in_the_whole_list(ctx: &Ctx) -> i64 {
    let list = ctx.orchestration.list_procedures().await.expect("the list");
    let ids = list.into_iter().map(|line| line.procedure.id).collect();
    ctx.orchestration
        .read_procedure_statistics(ids)
        .await
        .expect("the statistics")
        .awaited_total
}

async fn unpaid_in_january(ctx: &Ctx) -> Vec<ListedProcedure> {
    ctx.procedures
        .read_unpaid_procedures("2026-01", "2026-01")
        .await
        .expect("a valid period")
}

#[tokio::test]
async fn pro_s1_an_import_paid_in_part_is_unpaid_and_one_paid_in_full_is_not() {
    let ctx = setup().await;
    seed_import(&ctx.pool, "in-part", "IMPORT_FUND_PAYED", 30000).await;
    seed_import(&ctx.pool, "in-full", "IMPORT_FUND_PAYED", 50000).await;

    let unpaid = unpaid_in_january(&ctx).await;
    let refused = ctx.procedures.write_off_procedure("in-full", today()).await;

    assert_eq!(unpaid.len(), 1);
    assert_eq!(unpaid[0].procedure.id, "in-part");
    assert_eq!(unpaid[0].awaited_amount, 20000);
    let caisse_931 = AwaitedFrom::Fund {
        fund_id: "fund-931".to_string(),
    };
    assert_eq!(unpaid[0].awaited_from, caisse_931);
    assert!(matches!(
        refused,
        Err(ProcedureError::ProcedureAwaitsNothing { .. })
    ));
}

#[tokio::test]
async fn pro_s2_the_rest_of_an_import_is_written_off_then_not() {
    let ctx = setup().await;
    seed_import(&ctx.pool, "in-part", "IMPORT_FUND_PAYED", 30000).await;
    // The rest of the whole list awaits 75,00 €.
    seed(&ctx.pool, "other-1", "2026-02-01", "CREATED", None).await;
    seed(
        &ctx.pool,
        "other-2",
        "2026-02-02",
        "PARTIALLY_RECONCILED",
        Some(15_000),
    )
    .await;
    assert_eq!(awaited_in_the_whole_list(&ctx).await, 95_000);

    let written_off = ctx
        .procedures
        .write_off_procedure("in-part", today())
        .await
        .expect("awaits 20,00 €");
    assert_eq!(written_off.payment_status, ProcedureStatus::ImportFundPaid);
    assert!(unpaid_in_january(&ctx).await.is_empty());
    assert_eq!(awaited_in_the_whole_list(&ctx).await, 75_000);

    ctx.procedures
        .undo_procedure_write_off("in-part")
        .await
        .expect("written off");
    let unpaid = unpaid_in_january(&ctx).await;
    assert_eq!(unpaid.len(), 1);
    assert_eq!(unpaid[0].awaited_amount, 20000);
    assert_eq!(awaited_in_the_whole_list(&ctx).await, 95_000);
}

#[tokio::test]
async fn pro_s4_the_rest_of_a_part_cheque_is_awaited_from_the_fund() {
    let ctx = setup().await;
    seed_import(&ctx.pool, "by-cheque", "IMPORT_DIRECTLY_PAYED", 20000).await;

    let unpaid = unpaid_in_january(&ctx).await;

    assert_eq!(unpaid.len(), 1);
    assert_eq!(unpaid[0].awaited_amount, 30000);
    let caisse_931 = AwaitedFrom::Fund {
        fund_id: "fund-931".to_string(),
    };
    assert_eq!(unpaid[0].awaited_from, caisse_931);
}

/// A written-off procedure of 15/06/2026, billed 45,00 €, of fund 640.
async fn written_off_of_fund(ctx: &Ctx, id: &str) {
    seed(&ctx.pool, id, "2026-06-15", "CREATED", None).await;
    sqlx::query("INSERT OR IGNORE INTO fund (id, fund_identifier, name) VALUES ('fund-640', '640', 'CPAM n° 640')")
        .execute(&ctx.pool)
        .await
        .expect("seed the fund");
    sqlx::query(r#"UPDATE "procedure" SET fund_id = 'fund-640' WHERE id = ?"#)
        .bind(id)
        .execute(&ctx.pool)
        .await
        .expect("its fund");
    ctx.procedures
        .write_off_procedure(id, today())
        .await
        .expect("awaits 45,00 €");
}

/// PRO-342Aa: the orchestration's deletion, the one the window calls, deletes a
/// written-off procedure as any other.
#[tokio::test]
async fn pro_342aa_a_written_off_procedure_is_deleted_through_the_orchestration() {
    let ctx = setup().await;
    seed(&ctx.pool, "proc-1", "2026-06-10", "CREATED", None).await;
    ctx.procedures
        .write_off_procedure("proc-1", today())
        .await
        .expect("awaits 45,00 €");

    ctx.orchestration
        .delete_procedure("proc-1")
        .await
        .expect("deleted as any other");

    let gone = ctx.procedures.read_procedure("proc-1").await.expect("read");
    assert!(gone.is_none());
}

/// PRO-342A, PRO-343, example PRO-343a: a statement's validation matches a
/// written-off procedure as any other, and pays it in full: « Rapproché », its
/// write-off cleared.
#[tokio::test]
async fn pro_342a_343a_a_validated_statement_matches_a_written_off_procedure() {
    let ctx = setup().await;
    written_off_of_fund(&ctx, "proc-1").await;

    ctx.auto_match
        .create_multiple_with_auto_corrections(
            vec![FundPaymentGroupCandidate {
                fund_label: "CPAM n° 640".to_string(),
                payment_date: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
                total_amount: 45000,
                matched_amount: 45000,
                is_fully_covered: true,
                lines: vec![whole_payment(45000, vec!["proc-1".to_string()])],
                recorded_for_others: vec![],
            }],
            vec![],
            ctx.patients.clone(),
        )
        .await
        .expect("matched as any other");

    let paid = read(&ctx, "proc-1").await;
    assert_eq!(paid.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(paid.written_off_on(), None, "PRO-343");
}

/// PRO-342A, PRO-343: a fund payment recorded by hand holds a written-off
/// procedure as any other, and pays it in full: its write-off is cleared.
#[tokio::test]
async fn pro_342a_343_a_manual_fund_payment_holds_a_written_off_procedure() {
    let ctx = setup().await;
    written_off_of_fund(&ctx, "proc-1").await;

    ctx.manual_match
        .create_group(
            "fund-640".to_string(),
            "2026-06-30".to_string(),
            vec!["proc-1".to_string()],
        )
        .await
        .expect("held as any other");

    let paid = read(&ctx, "proc-1").await;
    assert_eq!(paid.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(paid.written_off_on(), None, "PRO-343");
}

/// PRO-S3, through the window's edit and storage: an import written off keeps
/// its write-off when its billed amount rises to 60,00 €, and loses it when it
/// falls to 30,00 €, what it received.
#[tokio::test]
async fn pro_s3_a_written_off_import_is_edited_and_stored() {
    let ctx = setup().await;
    seed_import(&ctx.pool, "import", "IMPORT_FUND_PAYED", 30000).await;
    ctx.procedures
        .write_off_procedure("import", today())
        .await
        .expect("awaits 20,00 €");
    let billed_at = |procedure: patient_manager_app::context::procedure::Procedure, amount| {
        let mut procedure = procedure;
        procedure.billed_amount = amount;
        procedure
    };

    let raised = ctx
        .orchestration
        .edit_procedure(billed_at(read(&ctx, "import").await, 60000))
        .await
        .expect("an edit");
    let after_raise = read(&ctx, "import").await;
    ctx.orchestration
        .edit_procedure(billed_at(after_raise.clone(), 30000))
        .await
        .expect("an edit");
    let after_fall = read(&ctx, "import").await;

    assert!(matches!(raised, ProcedureEdit::Updated { .. }));
    assert_eq!(after_raise.billed_amount, 60000);
    assert_eq!(after_raise.written_off_on(), Some(today()), "step 2");
    assert_eq!(after_fall.written_off_on(), None, "step 3");
}
