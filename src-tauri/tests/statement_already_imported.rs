//! Integration tests for a statement that holds what the application already has
//! (`docs/spec/core/fund-payment-auto-match.md`, FPA-041, FPA-042, FPA-044, FPA-050 to FPA-058),
//! against an in-memory SQLite database: read, corrected, validated.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        fund::{
            FundPaymentGroup, FundPaymentService, FundService, SqliteFundPaymentRepository,
            SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            PaymentMethod, Procedure, ProcedureService, ProcedureStatus, ProcedureTypeService,
            SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::{
        fund_payment_manual_management::FundPaymentManualManagementOrchestrator,
        fund_payment_reconciliation::{
            api::reconcile_and_create_candidates_fn, AutoCorrection,
            FundPaymentReconciliationError, FundPaymentReconciliationOrchestrator,
            NormalizedPdfLine, PdfParseResult, PdfProcedureGroup, ReconcileAndCandidatesResponse,
            ReconciliationMatch, ReconciliationService,
        },
    },
};
use serde_json::json;
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const FUND: &str = "CPAM n° 93";
const EMMA: (&str, &str) = ("EXEMPLE EMMA", "2850693000001");
const CLAIRE: (&str, &str) = ("EXEMPLE CLAIRE", "2860793000002");
const LUCIE: (&str, &str) = ("EXEMPLE LUCIE", "2870893000003");
const TAKEN_BACK: i64 = -76_800;

struct Ctx {
    reading: Arc<ReconciliationService>,
    validation: Arc<FundPaymentReconciliationOrchestrator>,
    manual: FundPaymentManualManagementOrchestrator,
    payments: Arc<FundPaymentService>,
    procedures: Arc<ProcedureService>,
    patients: Arc<PatientService>,
    funds: Arc<FundService>,
    fund_id: String,
    visit: String,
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
    let fund_repo = Arc::new(SqliteFundRepository::new(pool.clone()));
    let funds = Arc::new(FundService::new(fund_repo.clone(), bus.clone()));
    let payment_repo = Arc::new(SqliteFundPaymentRepository::new(pool.clone()));
    let payments = Arc::new(FundPaymentService::new(payment_repo.clone(), bus.clone()));
    let procedure_repo = Arc::new(SqliteProcedureRepository::new(pool.clone()));
    let procedures = Arc::new(ProcedureService::new(procedure_repo.clone(), bus.clone()));
    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let patients = Arc::new(PatientService::new(patient_repo.clone(), bus.clone()));
    let types = ProcedureTypeService::new(
        Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
        bus.clone(),
    );
    let fund = funds
        .create_fund("93".to_string(), FUND.to_string())
        .await?;
    let visit = types
        .add_procedure_type("Visite".to_string(), 76_800, None)
        .await?;

    Ok(Ctx {
        reading: Arc::new(ReconciliationService::new(
            procedure_repo,
            fund_repo,
            payment_repo,
            patient_repo,
            Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        )),
        validation: Arc::new(FundPaymentReconciliationOrchestrator::new(
            funds.clone(),
            procedures.clone(),
            payments.clone(),
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        )),
        manual: FundPaymentManualManagementOrchestrator::new(
            procedures.clone(),
            funds.clone(),
            payments.clone(),
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        ),
        payments,
        procedures,
        patients,
        funds,
        fund_id: fund.id,
        visit: visit.id,
        pool,
    })
}

/// One line, of the payment its group gives it.
fn line(index: u32, (name, ssn): (&str, &str), on: NaiveDate, amount: i64) -> NormalizedPdfLine {
    NormalizedPdfLine {
        line_index: index,
        payment_date: on,
        invoice_number: format!("{index:03}"),
        fund_name: FUND.to_string(),
        patient_name: name.to_string(),
        ssn: ssn.to_string(),
        nature: "SF".to_string(),
        procedure_start_date: on,
        procedure_end_date: on,
        is_period: false,
        amount,
    }
}

fn payment(on: NaiveDate, mut lines: Vec<NormalizedPdfLine>) -> PdfProcedureGroup {
    for line in &mut lines {
        line.payment_date = on;
    }
    let total = lines.iter().map(|line| line.amount).sum();
    PdfProcedureGroup {
        fund_label: FUND.to_string(),
        fund_full_name: FUND.to_string(),
        payment_date: on,
        total_amount: total,
        is_read: true,
        is_total_valid: true,
        lines_total: total,
        lines,
    }
}

/// The payment of 412,30 €: Emma's procedure, and what the fund takes back of Claire's.
fn first_payment() -> PdfProcedureGroup {
    payment(
        day(11, 6),
        vec![
            line(1, EMMA, day(10, 5), 489_100),
            line(2, CLAIRE, day(9, 14), TAKEN_BACK),
        ],
    )
}

/// The payment of 60,00 €, for Lucie.
fn second_payment() -> PdfProcedureGroup {
    payment(day(11, 20), vec![line(3, LUCIE, day(11, 3), 60_000)])
}

async fn read(
    ctx: &Ctx,
    groups: Vec<PdfProcedureGroup>,
) -> Result<ReconcileAndCandidatesResponse, FundPaymentReconciliationError> {
    reconcile_and_create_candidates_fn(
        PdfParseResult {
            groups,
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        },
        ctx.reading.clone(),
    )
    .await
}

/// What « Corriger automatiquement » stages: every line not found is created.
fn created(read: &ReconcileAndCandidatesResponse) -> Vec<AutoCorrection> {
    not_found(read)
        .into_iter()
        .map(|line| AutoCorrection::CreateProcedure {
            ssn: line.ssn,
            patient_name: line.patient_name,
            procedure_date: line.procedure_start_date,
            payment_date: line.payment_date,
            billed_amount: line.amount,
            pdf_fund_label: line.fund_name,
        })
        .collect()
}

fn not_found(read: &ReconcileAndCandidatesResponse) -> Vec<NormalizedPdfLine> {
    read.reconciliation
        .matches
        .iter()
        .filter_map(|found| match found {
            ReconciliationMatch::NotFoundIssue { pdf_line, .. } => Some(pdf_line.clone()),
            _ => None,
        })
        .collect()
}

async fn validate(
    ctx: &Ctx,
    read: ReconcileAndCandidatesResponse,
) -> Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError> {
    let corrections = created(&read);
    ctx.validation
        .create_multiple_with_auto_corrections(read.candidates, corrections, ctx.patients.clone())
        .await
}

async fn import(
    ctx: &Ctx,
    groups: Vec<PdfProcedureGroup>,
) -> anyhow::Result<Vec<FundPaymentGroup>> {
    let read = read(ctx, groups).await?;
    Ok(validate(ctx, read).await?)
}

async fn patient(ctx: &Ctx, (name, ssn): (&str, &str)) -> anyhow::Result<String> {
    Ok(ctx
        .patients
        .create_patient(Some(name.to_string()), Some(ssn.to_string()))
        .await?
        .id)
}

async fn procedure(
    ctx: &Ctx,
    patient: &str,
    fund: &str,
    on: NaiveDate,
    amount: i64,
    status: ProcedureStatus,
) -> anyhow::Result<String> {
    Ok(ctx
        .procedures
        .create_procedure(
            patient.to_string(),
            Some(fund.to_string()),
            ctx.visit.clone(),
            on,
            amount,
            PaymentMethod::None,
            None,
            None,
            None,
            status,
        )
        .await?
        .id)
}

async fn procedures_of(ctx: &Ctx, (_, ssn): (&str, &str)) -> anyhow::Result<Vec<Procedure>> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT hp.id FROM \"procedure\" hp JOIN patient p ON p.id = hp.patient_id WHERE p.ssn = ?",
    )
    .bind(ssn)
    .fetch_all(&ctx.pool)
    .await?;
    Ok(ctx.procedures.read_procedures_by_ids(ids).await?)
}

async fn count(ctx: &Ctx, table: &str) -> anyhow::Result<i64> {
    let sql = format!("SELECT COUNT(*) FROM {table}");
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(&ctx.pool)
        .await?)
}

/// FPA-S9 — The payment already imported is named and left alone; the new one is
/// created with its procedure.
#[tokio::test]
async fn fpa_s9_a_statement_imported_in_part_creates_only_the_new_payment() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let imported = import(&ctx, vec![first_payment()]).await?;
    let emma = procedures_of(&ctx, EMMA).await?;

    let read = read(&ctx, vec![first_payment(), second_payment()]).await?;
    assert!(!read.already_imported);
    let named: Vec<_> = read
        .already_imported_groups
        .iter()
        .map(|g| (g.fund_label.as_str(), g.payment_date, g.total_amount))
        .collect();
    assert_eq!(named, [(FUND, day(11, 6), 412_300)]);
    assert_eq!(read.reconciliation.matches.len(), 1, "Lucie's line alone");
    assert_eq!(read.candidates.len(), 1);

    let new = validate(&ctx, read).await?;

    assert_eq!(new.len(), 1);
    assert_eq!(new[0].total_amount, 60_000);
    let lucie = procedures_of(&ctx, LUCIE).await?;
    assert_eq!(lucie.len(), 1);
    assert_eq!(new[0].lines[0].procedure_id, lucie[0].id);
    let kept = ctx.payments.read_group(&imported[0].id).await?;
    let kept = kept.expect("the first payment is stored");
    assert_eq!(kept.total_amount, 412_300);
    assert_eq!(kept.lines.len(), 2);
    let emma_after = procedures_of(&ctx, EMMA).await?;
    assert_eq!(emma_after.len(), 1);
    assert_eq!(emma_after[0].id, emma[0].id);
    assert_eq!(procedures_of(&ctx, CLAIRE).await?.len(), 1);
    assert_eq!(count(&ctx, "fund_payment_group").await?, 2);
    Ok(())
}

/// FPA-053 — The dates of the report count the lines of the payment already imported, and
/// the number of issues counts only what is left to resolve.
#[tokio::test]
async fn fpa_053_a_payment_already_imported_counts_in_the_dates_not_in_the_issues(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    import(&ctx, vec![first_payment()]).await?;
    let mut new = second_payment();
    new.lines[0].procedure_start_date = day(11, 15);
    new.lines[0].procedure_end_date = day(11, 15);

    let read = read(&ctx, vec![first_payment(), new]).await?;

    let range = read.pdf_date_range.expect("the statement has lines");
    assert_eq!((range.start, range.end), (day(9, 14), day(11, 15)));
    assert_eq!((read.issue_count, read.blocking_issue_count), (1, 0));
    Ok(())
}

/// FPA-058 — With nothing new in it, the statement is refused entirely.
#[tokio::test]
async fn fpa_058_a_statement_whose_every_payment_is_imported_has_nothing_to_match(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    import(&ctx, vec![first_payment(), second_payment()]).await?;

    let read = read(&ctx, vec![first_payment(), second_payment()]).await?;

    assert!(read.already_imported);
    assert!(read.candidates.is_empty());
    assert!(read.reconciliation.matches.is_empty());
    Ok(())
}

/// FPA-050, FPA-051 — Another total or another date is another payment; those already
/// imported are named in the order of the PDF.
#[tokio::test]
async fn fpa_051_only_the_same_fund_date_and_total_are_set_aside() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    import(&ctx, vec![first_payment(), second_payment()]).await?;
    let other_total = payment(day(11, 6), vec![line(4, LUCIE, day(10, 6), 50_000)]);
    let other_date = payment(day(11, 21), vec![line(5, LUCIE, day(10, 7), 60_000)]);

    let read = read(
        &ctx,
        vec![second_payment(), other_total, first_payment(), other_date],
    )
    .await?;

    let named: Vec<_> = read
        .already_imported_groups
        .iter()
        .map(|g| (g.payment_date, g.total_amount))
        .collect();
    assert_eq!(named, [(day(11, 20), 60_000), (day(11, 6), 412_300)]);
    let left: Vec<u32> = not_found(&read).iter().map(|l| l.line_index).collect();
    assert_eq!(left, [4, 5]);
    Ok(())
}

/// FPA-052 — A payment imported after the statement was read: the whole validation
/// is refused, the new payment with it.
#[tokio::test]
async fn fpa_052_a_payment_imported_in_the_meantime_refuses_the_validation() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let read_before = read(&ctx, vec![first_payment(), second_payment()]).await?;
    import(&ctx, vec![first_payment()]).await?;
    let procedures = count(&ctx, "\"procedure\"").await?;
    let patients = count(&ctx, "patient").await?;

    let error = validate(&ctx, read_before)
        .await
        .expect_err("a payment already imported");

    assert_eq!(
        serde_json::to_value(&error)?,
        json!({ "code": "PaymentAlreadyImported" })
    );
    assert_eq!(count(&ctx, "fund_payment_group").await?, 1);
    assert_eq!(count(&ctx, "\"procedure\"").await?, procedures);
    assert_eq!(count(&ctx, "patient").await?, patients);
    Ok(())
}

/// FPA-S10 — The payment deleted then imported again takes back its own procedures,
/// the negative one too.
#[tokio::test]
async fn fpa_s10_a_payment_deleted_then_imported_again_creates_no_second_procedure(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let first = import(&ctx, vec![first_payment()]).await?;
    ctx.manual.delete_group_with_cleanup(&first[0].id).await?;
    let waiting = procedures_of(&ctx, CLAIRE).await?;
    assert_eq!(waiting[0].payment_status, ProcedureStatus::Created);

    let read = read(&ctx, vec![first_payment()]).await?;
    assert!(not_found(&read).is_empty(), "no line to handle");
    let again = validate(&ctx, read).await?;

    let claire = procedures_of(&ctx, CLAIRE).await?;
    assert_eq!(claire.len(), 1);
    assert_eq!(claire[0].id, waiting[0].id);
    assert_eq!(claire[0].payment_status, ProcedureStatus::Reconciled);
    assert_eq!(claire[0].paid_amount, Some(TAKEN_BACK));
    assert_eq!(again[0].total_amount, 412_300);
    assert!(again[0]
        .lines
        .iter()
        .any(|l| l.procedure_id == claire[0].id));
    assert_eq!(count(&ctx, "procedure_refund").await?, 0);
    Ok(())
}

/// FPA-041 — One thing that differs, and the line stays the user's to handle.
#[tokio::test]
async fn fpa_041_a_negative_line_takes_no_procedure_that_differs_from_it() -> anyhow::Result<()> {
    use ProcedureStatus::{Created, Reconciled};
    for (case, who, same_fund, on, amount, status) in [
        ("amount", CLAIRE, true, day(9, 14), -76_000, Created),
        ("date", CLAIRE, true, day(9, 15), TAKEN_BACK, Created),
        ("fund", CLAIRE, false, day(9, 14), TAKEN_BACK, Created),
        ("patient", EMMA, true, day(9, 14), TAKEN_BACK, Created),
        ("status", CLAIRE, true, day(9, 14), TAKEN_BACK, Reconciled),
    ] {
        let ctx = build_ctx().await?;
        let other = ctx
            .funds
            .create_fund("75".to_string(), "CPAM n° 75".to_string())
            .await?;
        let fund = if same_fund { &ctx.fund_id } else { &other.id };
        let owner = patient(&ctx, who).await?;
        procedure(&ctx, &owner, fund, on, amount, status).await?;

        let read = read(&ctx, vec![first_payment()]).await?;

        assert!(
            not_found(&read).iter().any(|l| l.amount == TAKEN_BACK),
            "{case}"
        );
    }
    Ok(())
}

/// FPA-041 — A procedure that a payment holds is not waiting, whatever its status.
#[tokio::test]
async fn fpa_041_a_negative_line_takes_no_procedure_of_another_payment() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    import(&ctx, vec![first_payment()]).await?;
    sqlx::query("UPDATE \"procedure\" SET payment_status = ? WHERE billed_amount = ?")
        .bind(ProcedureStatus::Created.as_db_str())
        .bind(TAKEN_BACK)
        .execute(&ctx.pool)
        .await?;

    let lines = first_payment().lines.split_off(1);
    let read = read(
        &ctx,
        vec![payment(
            day(11, 20),
            [lines, vec![line(3, LUCIE, day(11, 3), 100_000)]].concat(),
        )],
    )
    .await?;

    assert!(not_found(&read).iter().any(|l| l.amount == TAKEN_BACK));
    Ok(())
}

/// FPA-044 — Two lines alike and one procedure: the first of the PDF takes it.
#[tokio::test]
async fn fpa_044_a_waiting_procedure_is_taken_by_one_line_only() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, CLAIRE).await?;
    let on = day(9, 14);
    let fund = ctx.fund_id.clone();
    procedure(
        &ctx,
        &claire,
        &fund,
        on,
        TAKEN_BACK,
        ProcedureStatus::Created,
    )
    .await?;

    let read = read(
        &ctx,
        vec![payment(
            day(11, 6),
            vec![
                line(1, EMMA, day(10, 5), 489_100),
                line(2, CLAIRE, on, TAKEN_BACK),
                line(3, CLAIRE, on, TAKEN_BACK),
            ],
        )],
    )
    .await?;

    let left: Vec<u32> = not_found(&read).iter().map(|l| l.line_index).collect();
    assert_eq!(left, [1, 3]);
    Ok(())
}

/// FPA-042 — A negative procedure of the same patient and day neither spoils a
/// positive line's match nor is offered to one.
#[tokio::test]
async fn fpa_042_a_negative_procedure_is_never_a_positive_lines() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let fund = ctx.fund_id.clone();
    let (claire, on) = (patient(&ctx, CLAIRE).await?, day(9, 14));
    for amount in [76_800, TAKEN_BACK] {
        procedure(&ctx, &claire, &fund, on, amount, ProcedureStatus::Created).await?;
    }

    let read = read(
        &ctx,
        vec![payment(
            day(11, 6),
            vec![line(1, CLAIRE, on, 76_800), line(2, LUCIE, on, 60_000)],
        )],
    )
    .await?;

    let matches = &read.reconciliation.matches;
    assert!(
        matches!(&matches[0], ReconciliationMatch::PerfectSingleMatch { db_match, .. } if db_match.amount == Some(76_800)),
        "got {:?}",
        matches[0]
    );
    let ReconciliationMatch::NotFoundIssue {
        nearby_candidates, ..
    } = &matches[1]
    else {
        panic!("Lucie's line is not found, got {:?}", matches[1]);
    };
    assert!(nearby_candidates.is_empty());
    Ok(())
}
