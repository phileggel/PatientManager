//! Integration tests for a linked refund (`docs/spec/core/overpayment.md`, REF-250
//! to REF-258), against an in-memory SQLite database: a payment holds a negative
//! line, linked to the procedure it takes back. Each write is read back.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        bank::{
            BankAccountService, BankEntryService, SqliteBankAccountRepository,
            SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
        },
        fund::{
            FundPaymentService, FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            PaymentMethod, Procedure, ProcedureRefundRepository, ProcedureService, ProcedureStatus,
            ProcedureTypeService, SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{
        event_bus::{EventBus, ProcedureUpdated},
        uow::SqlxTransactionManager,
    },
    use_cases::{
        bank_manual_match::BankManualMatchOrchestrator,
        fund_payment_manual_management::{
            FundPaymentManualManagementError, FundPaymentManualManagementOrchestrator,
            FundPaymentManualManagementTask,
        },
        overpayment::{
            error::OverpaymentTask, LinkRefundRequest, OverpaymentError, OverpaymentOrchestrator,
        },
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const TAKEN_BACK: i64 = -76_800;
const PAYMENT_TOTAL: i64 = 412_300;

struct Ctx {
    refunds: OverpaymentOrchestrator,
    payments: FundPaymentManualManagementOrchestrator,
    wires: BankManualMatchOrchestrator,
    procedures: Arc<ProcedureService>,
    patients: Arc<PatientService>,
    refund_repo: Arc<SqliteProcedureRefundRepository>,
    fund_id: String,
    visit: String,
    imported: String,
    account_id: String,
    claire: String,
    bus: Arc<EventBus>,
    pool: SqlitePool,
}

fn day(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).expect("a real date")
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let bus = Arc::new(EventBus::new());
    let transactions = Arc::new(SqlxTransactionManager::new(pool.clone()));
    let funds = Arc::new(FundService::new(
        Arc::new(SqliteFundRepository::new(pool.clone())),
        bus.clone(),
    ));
    let fund_payments = Arc::new(FundPaymentService::new(
        Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
        bus.clone(),
    ));
    let procedures = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        bus.clone(),
    ));
    let patients = Arc::new(PatientService::new(
        Arc::new(SqlitePatientRepository::new(pool.clone())),
        bus.clone(),
    ));
    let types = ProcedureTypeService::new(
        Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
        bus.clone(),
    );
    let account_repo = Arc::new(SqliteBankAccountRepository::new(pool.clone()));
    let accounts = Arc::new(BankAccountService::new(account_repo.clone(), bus.clone()));
    let entries = Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        account_repo,
        bus.clone(),
    ));
    let links = Arc::new(SqliteBankEntryLinkRepository::new(pool.clone()));
    let refund_repo = Arc::new(SqliteProcedureRefundRepository::new(pool.clone()));

    let fund = funds
        .create_fund("93".to_string(), "CPAM n° 93".to_string())
        .await?;
    let visit = types
        .add_procedure_type("Visite".to_string(), 76_800, None)
        .await?;
    let imported = types
        .add_procedure_type("Autre".to_string(), 10_000, None)
        .await?;
    let account = accounts
        .create_account("Compte courant".to_string(), None)
        .await?;
    let claire = patients
        .create_patient(Some("Claire EXEMPLE".to_string()), None)
        .await?;

    Ok(Ctx {
        refunds: OverpaymentOrchestrator::new(
            procedures.clone(),
            funds.clone(),
            fund_payments.clone(),
            entries.clone(),
            accounts,
            links.clone(),
            refund_repo.clone(),
            transactions.clone(),
        ),
        payments: FundPaymentManualManagementOrchestrator::new(
            procedures.clone(),
            funds.clone(),
            fund_payments.clone(),
            transactions.clone(),
        ),
        wires: BankManualMatchOrchestrator::new(
            entries,
            links,
            fund_payments,
            procedures.clone(),
            transactions,
        ),
        procedures,
        patients,
        refund_repo,
        fund_id: fund.id,
        visit: visit.id,
        imported: imported.id,
        account_id: account.id,
        claire: claire.id,
        bus,
        pool,
    })
}

async fn procedure(
    ctx: &Ctx,
    patient: &str,
    kind: &str,
    on: NaiveDate,
    amount: i64,
) -> anyhow::Result<String> {
    Ok(ctx
        .procedures
        .create_procedure(
            patient.to_string(),
            Some(ctx.fund_id.clone()),
            kind.to_string(),
            on,
            amount,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await?
        .id)
}

async fn payment_of(ctx: &Ctx, on: &str, procedures: Vec<String>) -> anyhow::Result<String> {
    Ok(ctx
        .payments
        .create_group(ctx.fund_id.clone(), on.to_string(), procedures)
        .await?
        .id)
}

async fn wire_for(ctx: &Ctx, on: &str, payment: &str) -> anyhow::Result<String> {
    Ok(ctx
        .wires
        .create_fund_transfer(
            ctx.account_id.clone(),
            on.to_string(),
            vec![payment.to_string()],
        )
        .await?
        .transfer_id)
}

/// A procedure of Claire the fund paid by its own wire.
async fn paid(ctx: &Ctx, on: NaiveDate, amount: i64) -> anyhow::Result<String> {
    let id = procedure(ctx, &ctx.claire, &ctx.visit, on, amount).await?;
    let payment = payment_of(ctx, "2026-10-01", vec![id.clone()]).await?;
    wire_for(ctx, "2026-10-02", &payment).await?;
    Ok(id)
}

/// The payment of 20/11/2026, 412,30 €, as its statement's validation leaves it.
struct Payment {
    id: String,
    /// The -76,80 € of 14/09/2026.
    line: String,
    other: String,
}

async fn payment_with_a_line_for(ctx: &Ctx, patient: &str) -> anyhow::Result<Payment> {
    let line = procedure(ctx, patient, &ctx.imported, day(9, 14), TAKEN_BACK).await?;
    let other = procedure(
        ctx,
        &ctx.claire,
        &ctx.visit,
        day(11, 3),
        PAYMENT_TOTAL - TAKEN_BACK,
    )
    .await?;
    let id = payment_of(ctx, "2026-11-20", vec![line.clone(), other.clone()]).await?;
    Ok(Payment { id, line, other })
}

async fn link(ctx: &Ctx, source: &str, line: &str) -> Result<(), OverpaymentError> {
    ctx.refunds
        .link_refund(LinkRefundRequest {
            source_procedure_id: source.to_string(),
            refund_procedure_id: line.to_string(),
        })
        .await
}

async fn read(ctx: &Ctx, id: &str) -> anyhow::Result<Procedure> {
    let found = ctx.procedures.read_procedure(id).await?;
    Ok(found.expect("the procedure is stored"))
}

async fn status(ctx: &Ctx, id: &str) -> anyhow::Result<ProcedureStatus> {
    Ok(read(ctx, id).await?.payment_status)
}

async fn payment_status(ctx: &Ctx, payment: &str) -> anyhow::Result<String> {
    Ok(
        sqlx::query_scalar("SELECT status FROM fund_payment_group WHERE id = ?")
            .bind(payment)
            .fetch_one(&ctx.pool)
            .await?,
    )
}

async fn total_of(ctx: &Ctx, payment: &str) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT total_amount FROM fund_payment_group WHERE id = ?")
            .bind(payment)
            .fetch_one(&ctx.pool)
            .await?,
    )
}

/// Every row a link or its cancellation could touch, to tell nothing changed.
async fn stored(ctx: &Ctx) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT 'procedure ' || id || ' ' || payment_status || ' ' || procedure_type_id
                || ' ' || patient_id || ' ' || IFNULL(paid_amount, '-') FROM \"procedure\"
         UNION ALL SELECT 'group ' || id || ' ' || status || ' ' || total_amount
                   FROM fund_payment_group
         UNION ALL SELECT 'line ' || id FROM fund_payment_line
         UNION ALL SELECT 'entry ' || id FROM bank_transfer
         UNION ALL SELECT 'refund ' || id FROM procedure_refund
         ORDER BY 1",
    )
    .fetch_all(&ctx.pool)
    .await?)
}

/// REF-S1 — The line becomes the refund of the procedure the user picks; no bank
/// entry is created.
#[tokio::test]
async fn ref_s1_a_line_is_linked_after_the_validation() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    let entries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bank_transfer")
        .fetch_one(&ctx.pool)
        .await?;

    let offered = ctx.refunds.get_refund_sources(&payment.line).await?;
    assert_eq!(offered.exact.len(), 1);
    assert_eq!(offered.exact[0].procedure_id, source);
    assert_eq!(offered.exact[0].received_amount, 76_800);
    assert_eq!(offered.exact[0].gap, 0);
    assert_eq!(
        offered.exact[0].patient_name.as_deref(),
        Some("Claire EXEMPLE")
    );

    let mut updates = ctx.bus.subscribe::<ProcedureUpdated>()?;
    link(&ctx, &source, &payment.line).await?;
    assert!(updates.try_recv().is_ok(), "REF-253: ProcedureUpdated");

    let line = read(&ctx, &payment.line).await?;
    assert_eq!(line.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(line.billed_amount, TAKEN_BACK);
    assert_eq!(line.procedure_date, day(9, 14));
    assert_eq!(line.procedure_type_id, ctx.visit);
    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);
    let record = ctx
        .refund_repo
        .find_by_source_procedure_id(&source)
        .await?
        .expect("REF-130: a refund record");
    assert_eq!(record.refund_procedure_id, payment.line);
    assert_eq!(record.refund_fund_payment_group_id, payment.id);
    assert_eq!(record.refund_bank_transfer_id, None);
    assert_eq!(record.refund_date, day(11, 20));
    assert_eq!(record.previous_payment_status, ProcedureStatus::FundPaid);
    let entries_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bank_transfer")
        .fetch_one(&ctx.pool)
        .await?;
    assert_eq!(entries_after, entries);

    // Both windows show the same link.
    let seen_from_source = ctx.refunds.get_linked_refund(&source).await?;
    assert_eq!(
        seen_from_source,
        ctx.refunds.get_linked_refund(&payment.line).await?
    );
    let shown = seen_from_source.expect("a linked refund");
    assert_eq!(shown.source_procedure_date, day(9, 14));
    assert_eq!(shown.source_received_amount, 76_800);
    assert_eq!(shown.refund_amount, TAKEN_BACK);
    assert_eq!(shown.payment_date, day(11, 20));
    assert_eq!(
        shown.source_status_once_cancelled,
        ProcedureStatus::FundPaid
    );
    Ok(())
}

/// FPA-055, REF-251 — the fund is recorded twice: a source paid under its other
/// spelling is exact too.
#[tokio::test]
async fn fpa_055_ref_251_a_source_of_the_funds_other_spelling_is_exact() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    sqlx::query("UPDATE fund SET fund_identifier = 'MUTUELLE GENERALE' WHERE id = ?")
        .bind(&ctx.fund_id)
        .execute(&ctx.pool)
        .await?;
    sqlx::query("INSERT INTO fund (id, fund_identifier, name) VALUES ('again', 'Mutuelle générale', 'Again')")
        .execute(&ctx.pool)
        .await?;
    sqlx::query("UPDATE \"procedure\" SET fund_id = 'again' WHERE id = ?")
        .bind(&source)
        .execute(&ctx.pool)
        .await?;

    let offered = ctx.refunds.get_refund_sources(&payment.line).await?;

    assert_eq!(offered.exact.len(), 1);
    assert_eq!(offered.exact[0].procedure_id, source);
    Ok(())
}

/// REF-S2 — A wrong link is cancelled in a settled payment: the line is paid as the
/// rest of it, and can be linked again.
#[tokio::test]
async fn ref_s2_a_wrong_link_is_cancelled() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let wrong = paid(&ctx, day(9, 2), 80_000).await?;
    let right = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    wire_for(&ctx, "2026-11-21", &payment.id).await?;
    let offered = ctx.refunds.get_refund_sources(&payment.line).await?;
    let gap = offered.nearby.iter().find(|s| s.procedure_id == wrong);
    assert_eq!(gap.map(|s| s.gap), Some(3_200), "REF-252: 3,20 € more");
    link(&ctx, &wrong, &payment.line).await?;

    ctx.refunds.cancel_overpayment(&wrong).await?;

    assert_eq!(status(&ctx, &wrong).await?, ProcedureStatus::FundPaid);
    assert_eq!(
        status(&ctx, &payment.line).await?,
        ProcedureStatus::FundPaid
    );
    assert_eq!(total_of(&ctx, &payment.id).await?, PAYMENT_TOTAL);
    assert_eq!(ctx.refunds.get_linked_refund(&wrong).await?, None);
    link(&ctx, &right, &payment.line).await?;
    assert_eq!(status(&ctx, &right).await?, ProcedureStatus::Overpaid);
    Ok(())
}

/// REF-S3 — The line had created a second record: each procedure keeps its patient,
/// and the first record still has no SSN.
#[tokio::test]
async fn ref_s3_the_line_had_created_a_second_record() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let second = ctx
        .patients
        .create_patient(
            Some("Claire EXEMPLE".to_string()),
            Some("2000000000001".to_string()),
        )
        .await?;
    let payment = payment_with_a_line_for(&ctx, &second.id).await?;

    let offered = ctx.refunds.get_refund_sources(&payment.line).await?;
    assert!(offered.exact.is_empty(), "REF-251: another patient");
    assert!(offered.nearby.iter().any(|s| s.procedure_id == source));
    link(&ctx, &source, &payment.line).await?;

    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);
    assert_eq!(read(&ctx, &source).await?.patient_id, ctx.claire);
    assert_eq!(read(&ctx, &payment.line).await?.patient_id, second.id);
    let first = ctx.patients.read_patient(&ctx.claire).await?;
    assert_eq!(first.map(|patient| patient.ssn), Some(None));
    Ok(())
}

/// REF-S4 — The wire that settles the payment comes and goes, the link stays.
#[tokio::test]
async fn ref_s4_the_wire_is_deleted_the_link_stays() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    link(&ctx, &source, &payment.line).await?;

    let wire = wire_for(&ctx, "2026-11-21", &payment.id).await?;
    let settled = read(&ctx, &payment.line).await?;
    assert_eq!(settled.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(settled.confirmed_payment_date, Some(day(11, 21)));
    assert_eq!(
        status(&ctx, &payment.other).await?,
        ProcedureStatus::FundPaid
    );

    ctx.wires.delete_fund_transfer(wire).await?;

    assert_eq!(payment_status(&ctx, &payment.id).await?, "ACTIVE");
    assert_eq!(
        status(&ctx, &payment.other).await?,
        ProcedureStatus::Reconciled
    );
    let line = read(&ctx, &payment.line).await?;
    assert_eq!(line.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(line.confirmed_payment_date, None);
    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);

    // REF-256 — in a payment not received, the line comes back reconciled.
    ctx.refunds.cancel_overpayment(&source).await?;
    assert_eq!(
        status(&ctx, &payment.line).await?,
        ProcedureStatus::Reconciled
    );
    Ok(())
}

/// REF-258 — An edit of the wire, its date then its payment, reaches the line as the
/// others, its status aside.
#[tokio::test]
async fn ref_258_an_edited_wire_gives_the_line_its_fields() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    let elsewhere = procedure(&ctx, &ctx.claire, &ctx.visit, day(11, 4), 50_000).await?;
    let another = payment_of(&ctx, "2026-11-20", vec![elsewhere]).await?;
    link(&ctx, &source, &payment.line).await?;
    let wire = wire_for(&ctx, "2026-11-21", &payment.id).await?;

    ctx.wires
        .update_fund_transfer(
            wire.clone(),
            "2026-11-23".to_string(),
            vec![payment.id.clone()],
        )
        .await?;
    let moved = read(&ctx, &payment.line).await?;
    assert_eq!(moved.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(moved.confirmed_payment_date, Some(day(11, 23)));

    ctx.wires
        .update_fund_transfer(wire, "2026-11-23".to_string(), vec![another])
        .await?;
    let left = read(&ctx, &payment.line).await?;
    assert_eq!(left.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(left.confirmed_payment_date, None);
    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);
    Ok(())
}

/// REF-250 — A link is accepted whatever the dates: the source was paid after the
/// payment that takes it back.
#[tokio::test]
async fn ref_250_a_source_paid_after_the_payment_is_linked() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = procedure(&ctx, &ctx.claire, &ctx.visit, day(11, 25), 76_800).await?;
    let its_payment = payment_of(&ctx, "2026-12-01", vec![source.clone()]).await?;
    wire_for(&ctx, "2026-12-02", &its_payment).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;

    link(&ctx, &source, &payment.line).await?;

    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);
    Ok(())
}

/// REF-250 — REF-011 does not apply to a link: an imported source, paid by a fund the
/// workbook did not name, is linked.
#[tokio::test]
async fn ref_250_a_source_with_no_fund_is_linked() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = procedure(&ctx, &ctx.claire, &ctx.visit, day(9, 14), 76_800).await?;
    sqlx::query(
        "UPDATE \"procedure\" SET fund_id = NULL, payment_status = 'IMPORT_FUND_PAYED' WHERE id = ?",
    )
    .bind(&source)
    .execute(&ctx.pool)
    .await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;

    link(&ctx, &source, &payment.line).await?;

    let linked = read(&ctx, &source).await?;
    assert_eq!(linked.payment_status, ProcedureStatus::Overpaid);
    assert_eq!(linked.fund_id, None);
    Ok(())
}

/// REF-S5 — A payment with a linked line is neither deleted nor edited.
#[tokio::test]
async fn ref_s5_a_payment_with_a_linked_line_is_kept() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    link(&ctx, &source, &payment.line).await?;
    let before = stored(&ctx).await?;

    let deletion = ctx.payments.delete_group_with_cleanup(&payment.id).await;
    let edit = ctx
        .payments
        .update_group(
            payment.id.clone(),
            "2026-11-20".to_string(),
            vec![payment.other.clone()],
        )
        .await
        .map(|_| ());

    for refused in [deletion, edit] {
        assert!(
            matches!(
                refused,
                Err(FundPaymentManualManagementError::Task(
                    FundPaymentManualManagementTask::GroupHoldsRefund
                ))
            ),
            "got {refused:?}"
        );
    }
    assert_eq!(stored(&ctx).await?, before);
    Ok(())
}

/// REF-254 — Each refused link, nothing written.
#[tokio::test]
async fn ref_254_a_refused_link_changes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let second = paid(&ctx, day(9, 2), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    let alone = procedure(&ctx, &ctx.claire, &ctx.visit, day(9, 14), TAKEN_BACK).await?;
    let before = stored(&ctx).await?;

    for line in ["unknown", alone.as_str(), payment.other.as_str()] {
        let refused = link(&ctx, &source, line).await;
        assert!(
            matches!(
                refused,
                Err(OverpaymentError::Task(OverpaymentTask::LineNotLinkable))
            ),
            "{line}: {refused:?}"
        );
    }
    let not_paid = link(&ctx, &payment.other, &payment.line).await;
    assert!(matches!(
        not_paid,
        Err(OverpaymentError::Task(OverpaymentTask::SourceNotRefundable))
    ));
    let unknown = link(&ctx, "unknown", &payment.line).await;
    assert!(matches!(
        unknown,
        Err(OverpaymentError::Task(
            OverpaymentTask::SourceProcedureNotFound { .. }
        ))
    ));
    assert_eq!(stored(&ctx).await?, before);

    link(&ctx, &source, &payment.line).await?;
    let already = link(&ctx, &second, &payment.line).await;
    assert!(matches!(
        already,
        Err(OverpaymentError::Task(OverpaymentTask::LineNotLinkable))
    ));
    Ok(())
}

/// REF-253, REF-256 — A link and its cancellation write everything or nothing.
#[tokio::test]
async fn ref_253_256_a_broken_step_leaves_everything_as_it_was() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), -TAKEN_BACK).await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;
    // The last write of each: the source's when linking, the line's when undoing.
    let break_on = |id: String| {
        sqlx::AssertSqlSafe(format!(
            r#"CREATE TRIGGER broken BEFORE UPDATE ON "procedure" WHEN OLD.id = '{id}'
               BEGIN SELECT RAISE(ABORT, 'broken step'); END"#
        ))
    };

    let before = stored(&ctx).await?;
    sqlx::query(break_on(source.clone()))
        .execute(&ctx.pool)
        .await?;
    assert!(link(&ctx, &source, &payment.line).await.is_err());
    assert_eq!(stored(&ctx).await?, before);

    sqlx::query("DROP TRIGGER broken")
        .execute(&ctx.pool)
        .await?;
    link(&ctx, &source, &payment.line).await?;
    let linked = stored(&ctx).await?;
    sqlx::query(break_on(payment.line.clone()))
        .execute(&ctx.pool)
        .await?;
    let undone = ctx.refunds.cancel_overpayment(&source).await;
    assert!(undone.is_err());
    assert_eq!(stored(&ctx).await?, linked);
    Ok(())
}

/// REF-261 — A written-off source paid in part is linked to a refund line: it
/// keeps its write-off and its date, and so it does once the link is cancelled,
/// out of the unpaid list.
#[tokio::test]
async fn ref_261_a_linked_refund_and_its_cancellation_keep_the_write_off() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let source = paid(&ctx, day(9, 14), 100_000).await?;
    sqlx::query(
        r#"UPDATE "procedure" SET payment_status = 'PARTIALLY_FUND_PAYED', paid_amount = ?
           WHERE id = ?"#,
    )
    .bind(-TAKEN_BACK)
    .bind(&source)
    .execute(&ctx.pool)
    .await?;
    let written_off_on = day(10, 5);
    ctx.procedures
        .write_off_procedure(&source, written_off_on)
        .await?;
    let payment = payment_with_a_line_for(&ctx, &ctx.claire).await?;

    link(&ctx, &source, &payment.line).await?;
    let linked = read(&ctx, &source).await?;
    assert_eq!(linked.payment_status, ProcedureStatus::Overpaid);
    assert_eq!(linked.written_off_on(), Some(written_off_on));

    ctx.refunds.cancel_overpayment(&source).await?;
    let cancelled = read(&ctx, &source).await?;
    assert_eq!(cancelled.payment_status, ProcedureStatus::PartiallyFundPaid);
    assert_eq!(cancelled.written_off_on(), Some(written_off_on));
    let unpaid = ctx
        .procedures
        .read_unpaid_procedures("2026-09", "2026-09")
        .await?;
    assert!(unpaid.iter().all(|u| u.procedure.id != source));
    Ok(())
}
