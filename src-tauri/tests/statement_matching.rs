//! Integration tests of the procedures the lines of a statement take, and of what a
//! validation makes of them (`docs/spec/core/fund-payment-auto-match.md`), against an
//! in-memory SQLite database: the statement is read, then validated.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        fund::{
            FundPaymentService, FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            PaymentMethod, ProcedureService, ProcedureStatus, ProcedureTypeService,
            SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::fund_payment_reconciliation::{
        AnomalyType, AutoCorrection, FundPaymentReconciliationError,
        FundPaymentReconciliationOrchestrator, FundPaymentReconciliationTask, NormalizedPdfLine,
        PdfParseResult, PdfProcedureGroup, ReconcileAndCandidatesResponse, ReconciliationMatch,
        ReconciliationService,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const FUND: &str = "CPAM n° 93";
const CLAIRE_SSN: &str = "2850000000001";
const SESSION: i64 = 23_000;

struct Ctx {
    reading: ReconciliationService,
    validation: FundPaymentReconciliationOrchestrator,
    funds: Arc<FundService>,
    procedures: Arc<ProcedureService>,
    patients: Arc<PatientService>,
    claire: String,
    visit: String,
    pool: SqlitePool,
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
        bus,
    );
    let refunds = Arc::new(SqliteProcedureRefundRepository::new(pool.clone()));
    let visit = types
        .add_procedure_type("Visite".to_string(), SESSION, None)
        .await?;
    let claire = patients
        .create_patient(
            Some("Claire Exemple".to_string()),
            Some(CLAIRE_SSN.to_string()),
        )
        .await?;

    Ok(Ctx {
        reading: ReconciliationService::new(
            procedure_repo,
            fund_repo,
            payment_repo,
            patient_repo,
            refunds,
        ),
        validation: FundPaymentReconciliationOrchestrator::new(
            funds.clone(),
            procedures.clone(),
            payments,
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        ),
        funds,
        procedures,
        patients,
        claire: claire.id,
        visit: visit.id,
        pool,
    })
}

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, day).expect("a real date")
}

/// Claire's procedures of September, one a day from the 1st, of these amounts.
async fn sessions(ctx: &Ctx, fund: Option<&str>, amounts: &[i64]) -> anyhow::Result<Vec<String>> {
    let mut ids = Vec::new();
    for (index, amount) in amounts.iter().enumerate() {
        let created = ctx.procedures.create_procedure(
            ctx.claire.clone(),
            fund.map(str::to_string),
            ctx.visit.clone(),
            day(index as u32 + 1),
            *amount,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        );
        ids.push(created.await?.id);
    }
    Ok(ids)
}

/// A line of Claire's, for these days of September.
fn pdf_line(index: u32, from: u32, to: u32, amount: i64) -> NormalizedPdfLine {
    NormalizedPdfLine {
        line_index: index,
        payment_date: day(30),
        invoice_number: format!("{index:03}"),
        fund_name: FUND.to_string(),
        patient_name: "EXEMPLE CLAIRE".to_string(),
        ssn: CLAIRE_SSN.to_string(),
        nature: "SF".to_string(),
        procedure_start_date: day(from),
        procedure_end_date: day(to),
        is_period: from != to,
        amount,
    }
}

/// One payment of these lines, its total being theirs.
fn statement_of(lines: Vec<NormalizedPdfLine>) -> PdfParseResult {
    let total = lines.iter().map(|line| line.amount).sum();
    PdfParseResult {
        groups: vec![PdfProcedureGroup {
            fund_label: FUND.to_string(),
            fund_full_name: FUND.to_string(),
            payment_date: day(30),
            total_amount: total,
            is_read: true,
            is_total_valid: true,
            lines_total: total,
            lines,
        }],
        unparsed_line_count: 0,
        unparsed_lines: vec![],
        unclosed_dates: None,
    }
}

async fn read_statement(
    ctx: &Ctx,
    lines: Vec<NormalizedPdfLine>,
) -> anyhow::Result<ReconcileAndCandidatesResponse> {
    Ok(ctx.reading.reconcile(statement_of(lines)).await?)
}

async fn validate(
    ctx: &Ctx,
    read: ReconcileAndCandidatesResponse,
    corrections: Vec<AutoCorrection>,
) -> Result<(), FundPaymentReconciliationError> {
    ctx.validation
        .create_multiple_with_auto_corrections(read.candidates, corrections, ctx.patients.clone())
        .await
        .map(|_| ())
}

fn link(line: &NormalizedPdfLine, procedure: &str) -> AutoCorrection {
    AutoCorrection::LinkProcedure {
        line_index: line.line_index,
        procedure_id: procedure.to_string(),
        pdf_ssn: line.ssn.clone(),
        pdf_fund_label: line.fund_name.clone(),
        payment_date: line.payment_date,
    }
}

async fn statuses(ctx: &Ctx, ids: &[String]) -> anyhow::Result<Vec<ProcedureStatus>> {
    let mut found = Vec::new();
    for id in ids {
        let procedure = ctx.procedures.read_procedure(id).await?;
        found.push(procedure.expect("the procedure is stored").payment_status);
    }
    Ok(found)
}

/// The procedures of each recorded payment, by the payment's id.
async fn payments_of(ctx: &Ctx) -> anyhow::Result<Vec<(String, i64)>> {
    let sql = "SELECT fund_payment_group_id, COUNT(*) FROM fund_payment_line GROUP BY 1";
    Ok(sqlx::query_as(sql).fetch_all(&ctx.pool).await?)
}

/// FPA-S23 — nine procedures in the period, one with the line's exact amount: it is taken.
#[tokio::test]
async fn fpa_s23_the_only_exact_amount_among_many_is_taken() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let mut amounts = [SESSION; 9];
    amounts[4] = 76_800;
    let ids = sessions(&ctx, None, &amounts).await?;

    let read = read_statement(&ctx, vec![pdf_line(0, 1, 30, 76_800)]).await?;
    validate(&ctx, read, vec![]).await?;

    let mut expected = [ProcedureStatus::Created; 9];
    expected[4] = ProcedureStatus::Reconciled;
    assert_eq!(statuses(&ctx, &ids).await?, expected);
    Ok(())
}

/// FPA-S24 — nine procedures of the line's amount: none can be told from the others.
#[tokio::test]
async fn fpa_s24_many_procedures_of_the_same_amount_block_the_line() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[SESSION; 9]).await?;

    let read = read_statement(&ctx, vec![pdf_line(0, 1, 30, SESSION)]).await?;

    match read.reconciliation.matches.as_slice() {
        [ReconciliationMatch::TooManyMatchIssue { candidate_ids, .. }] => {
            assert_eq!(candidate_ids.len(), ids.len());
        }
        other => panic!("the line has too many matches, not {other:?}"),
    }
    Ok(())
}

/// FPA-S26 — a line of a whole month pays nine sessions: it takes them all.
#[tokio::test]
async fn fpa_s26_one_line_pays_nine_sessions() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[SESSION; 9]).await?;

    let read = read_statement(&ctx, vec![pdf_line(0, 1, 30, 9 * SESSION)]).await?;
    match read.reconciliation.matches.as_slice() {
        [ReconciliationMatch::PerfectGroupMatch { .. }] => {}
        other => panic!("nothing is left to handle, not {other:?}"),
    }
    validate(&ctx, read, vec![]).await?;

    assert_eq!(
        statuses(&ctx, &ids).await?,
        [ProcedureStatus::Reconciled; 9]
    );
    let payments = payments_of(&ctx).await?;
    assert_eq!(payments.iter().map(|p| p.1).collect::<Vec<_>>(), [9]);
    Ok(())
}

/// FPA-248 — one procedure on two lines, both linked by hand or one of them matched:
/// refused, nothing is written.
#[tokio::test]
async fn fpa_248_a_procedure_on_two_lines_is_refused() -> anyhow::Result<()> {
    // The second line finds nothing; the first one finds the procedure when it is of its day.
    for first_line_day in [20, 1] {
        let ctx = build_ctx().await?;
        let ids = sessions(&ctx, None, &[SESSION]).await?;
        let lines = [
            pdf_line(0, first_line_day, first_line_day, SESSION),
            pdf_line(1, 25, 25, SESSION),
        ];
        let read = read_statement(&ctx, lines.to_vec()).await?;
        let mut corrections = vec![link(&lines[1], &ids[0])];
        if first_line_day == 20 {
            corrections.push(link(&lines[0], &ids[0]));
        }

        let refused = validate(&ctx, read, corrections).await;

        match refused {
            Err(FundPaymentReconciliationError::Task(
                FundPaymentReconciliationTask::ProcedureLinkedTwice { procedure_id },
            )) => assert_eq!(procedure_id, ids[0]),
            other => panic!("day {first_line_day}: refused as linked twice, not {other:?}"),
        }
        assert_eq!(statuses(&ctx, &ids).await?, [ProcedureStatus::Created]);
        assert_eq!(payments_of(&ctx).await?, []);
    }
    Ok(())
}

/// FPA-220 — a fund corrected gives the procedure the line's fund.
#[tokio::test]
async fn fpa_220_a_corrected_fund_is_the_lines() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let recorded = |identifier: &str, name: &str| {
        (ctx.funds).create_fund(identifier.to_string(), name.to_string())
    };
    let other = recorded("MGEN", "MGEN").await?;
    let of_the_line = recorded("93", FUND).await?;
    let ids = sessions(&ctx, Some(&other.id), &[SESSION]).await?;

    let read = read_statement(&ctx, vec![pdf_line(0, 1, 1, SESSION)]).await?;
    let corrected = AutoCorrection::FundMismatch {
        procedure_id: ids[0].clone(),
        pdf_fund_label: FUND.to_string(),
    };
    validate(&ctx, read, vec![corrected]).await?;

    let procedure = ctx.procedures.read_procedure(&ids[0]).await?;
    let procedure = procedure.expect("the procedure is stored");
    assert_eq!(procedure.fund_id, Some(of_the_line.id));
    Ok(())
}

/// FPA-310 — a payment whose paid amounts do not add up to its total is recorded.
#[tokio::test]
async fn fpa_310_a_payment_that_does_not_add_up_is_recorded() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[SESSION]).await?;

    let mut read = read_statement(&ctx, vec![pdf_line(0, 1, 1, SESSION)]).await?;
    read.candidates[0].total_amount += 1_000;
    validate(&ctx, read, vec![]).await?;

    assert_eq!(statuses(&ctx, &ids).await?, [ProcedureStatus::Reconciled]);
    assert_eq!(payments_of(&ctx).await?.len(), 1);
    Ok(())
}

/// FPA-040 — in a payment above zero, a negative line no procedure waits for is not
/// found, though the patient has a procedure close to it.
#[tokio::test]
async fn fpa_040_a_negative_line_does_not_take_a_procedure_close_to_it() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    sessions(&ctx, None, &[SESSION, SESSION]).await?;
    let lines = vec![
        pdf_line(0, 1, 1, SESSION),
        pdf_line(1, 2, 2, -SESSION + 1_000),
    ];

    let read = read_statement(&ctx, lines).await?;

    let not_found: Vec<u32> = (read.reconciliation.matches.iter())
        .filter_map(|found| match found {
            ReconciliationMatch::NotFoundIssue { pdf_line, .. } => Some(pdf_line.line_index),
            _ => None,
        })
        .collect();
    assert_eq!(not_found, [1]);
    Ok(())
}

/// FPA-100 — several choices add up to a line with a period: the fewest procedures win.
#[tokio::test]
async fn fpa_100_of_equal_choices_the_fewest_procedures_are_taken() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[20_000, 20_000, 40_000]).await?;

    let read = read_statement(&ctx, vec![pdf_line(0, 1, 30, 40_000)]).await?;
    validate(&ctx, read, vec![]).await?;

    use ProcedureStatus::{Created, Reconciled};
    assert_eq!(statuses(&ctx, &ids).await?, [Created, Created, Reconciled]);
    Ok(())
}

/// FPA-021 — a payment whose stated total is not its lines' is reconciled like any other.
#[tokio::test]
async fn fpa_021_a_total_that_differs_blocks_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[SESSION]).await?;
    let mut statement = statement_of(vec![pdf_line(0, 1, 1, SESSION)]);
    statement.groups[0].total_amount = SESSION + 1_000;
    statement.groups[0].is_total_valid = false;

    let read = ctx.reading.reconcile(statement).await?;
    assert_eq!(read.issue_count, 0);
    validate(&ctx, read, vec![]).await?;

    assert_eq!(statuses(&ctx, &ids).await?, [ProcedureStatus::Reconciled]);
    Ok(())
}

/// FPA-059, FPA-079 — a statement whose only payment is left out is not one already
/// imported, and the procedure its line refers to keeps its status.
#[tokio::test]
async fn fpa_079_the_procedures_of_a_payment_left_out_keep_their_status() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[SESSION]).await?;
    let mut statement = statement_of(vec![pdf_line(0, 1, 1, SESSION)]);
    statement.groups[0].total_amount = -SESSION;

    let read = ctx.reading.reconcile(statement).await?;

    assert_eq!(read.left_out_groups.len(), 1);
    assert!(!read.already_imported);
    assert!(read.candidates.is_empty());
    assert_eq!(statuses(&ctx, &ids).await?, [ProcedureStatus::Created]);
    Ok(())
}

/// FPA-300 — a disputed procedure takes the payment's date too, with its own paid amount.
#[tokio::test]
async fn fpa_300_a_disputed_procedure_takes_the_payments_date() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[SESSION]).await?;
    let read = read_statement(&ctx, vec![pdf_line(0, 1, 1, SESSION - 3_000)]).await?;

    let dispute = AutoCorrection::DisputeAmount {
        procedure_id: ids[0].clone(),
        paid_amount: SESSION - 3_000,
    };
    validate(&ctx, read, vec![dispute]).await?;

    let procedure = ctx.procedures.read_procedure(&ids[0]).await?;
    let procedure = procedure.expect("the procedure is stored");
    assert_eq!(
        procedure.payment_status,
        ProcedureStatus::PartiallyReconciled
    );
    assert_eq!(procedure.fund_reconciliation_date, Some(day(30)));
    assert_eq!(procedure.paid_amount, Some(SESSION - 3_000));
    Ok(())
}

/// FPA-100 — from one day before the line, exact amounts then the closest, one date or a
/// period: the procedure is found with its differences.
#[tokio::test]
async fn fpa_100_a_procedure_of_the_day_before_is_found_last() -> anyhow::Result<()> {
    use AnomalyType::{AmountMismatch, DateMismatch};
    for (last_day, amount, expected) in [
        (2, SESSION, vec![DateMismatch]),
        (9, SESSION, vec![DateMismatch]),
        (2, SESSION - 1_000, vec![DateMismatch, AmountMismatch]),
        (9, SESSION - 1_000, vec![DateMismatch, AmountMismatch]),
    ] {
        let ctx = build_ctx().await?;
        sessions(&ctx, None, &[SESSION]).await?;

        let read = read_statement(&ctx, vec![pdf_line(0, 2, last_day, amount)]).await?;

        let found = match read.reconciliation.matches.as_slice() {
            [ReconciliationMatch::SingleMatchIssue { db_match, .. }] => db_match,
            other => panic!("to {last_day}, {amount}: one procedure, not {other:?}"),
        };
        assert_eq!(found.anomalies, expected, "to {last_day}, {amount}");
    }
    Ok(())
}

/// FPA-100 — the exact amount comes before the closest, and the line's own day before the
/// day before it, whatever the order of the lines.
#[tokio::test]
async fn fpa_100_the_better_match_takes_the_procedure() -> anyhow::Result<()> {
    for lines in [
        [
            pdf_line(0, 1, 1, SESSION - 1_000),
            pdf_line(1, 1, 1, SESSION),
        ],
        [pdf_line(0, 2, 2, SESSION), pdf_line(1, 1, 1, SESSION)],
    ] {
        let ctx = build_ctx().await?;
        sessions(&ctx, None, &[SESSION]).await?;

        let read = read_statement(&ctx, lines.to_vec()).await?;

        let perfect: Vec<u32> = (read.reconciliation.matches.iter())
            .filter_map(|found| match found {
                ReconciliationMatch::PerfectSingleMatch { pdf_line, .. } => {
                    Some(pdf_line.line_index)
                }
                _ => None,
            })
            .collect();
        assert_eq!(perfect, [1]);
    }
    Ok(())
}
