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
            ExpectedPaymentMethod, PaymentMethod, Procedure, ProcedureService, ProcedureStatus,
            ProcedureTypeService, SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::fund_payment_reconciliation::{
        AnomalyType, AutoCorrection, FundPaymentReconciliationError,
        FundPaymentReconciliationOrchestrator, FundPaymentReconciliationTask, NormalizedPdfLine,
        NotFoundCandidate, PdfParseResult, PdfProcedureGroup, ReconcileAndCandidatesResponse,
        ReconciliationMatch, ReconciliationService,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const FUND: &str = "CPAM n° 93";
const CLAIRE_SSN: &str = "2850000000001";
const SESSION: i64 = 23_000;
/// The line a procedure is linked to by hand.
const LINKED: i64 = 60_000;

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
        pdf_amount: line.amount,
        payment_date: line.payment_date,
    }
}

async fn stored(ctx: &Ctx, id: &str) -> anyhow::Result<Procedure> {
    let procedure = ctx.procedures.read_procedure(id).await?;
    Ok(procedure.expect("the procedure is stored"))
}

/// The procedure is to be paid by this method, as its window records it.
async fn expect(ctx: &Ctx, id: &str, method: ExpectedPaymentMethod) -> anyhow::Result<()> {
    let procedure = stored(ctx, id).await?.expecting(method);
    ctx.procedures.update_procedure(procedure).await?;
    Ok(())
}

/// The methods by which no fund pays.
const NOT_A_FUND: [ExpectedPaymentMethod; 3] = [
    ExpectedPaymentMethod::Check,
    ExpectedPaymentMethod::BankCard,
    ExpectedPaymentMethod::Cash,
];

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

/// #1274 — what a validation would record: each payment, and what they all come to.
#[tokio::test]
async fn a_statement_says_what_it_holds_before_it_is_validated() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    sessions(&ctx, None, &[SESSION; 3]).await?;
    let mut statement = statement_of(vec![pdf_line(0, 1, 2, 2 * SESSION)]);
    let second = statement_of(vec![pdf_line(1, 3, 3, SESSION)]);
    statement.groups.extend(second.groups);

    let recap = ctx.reading.reconcile(statement).await?.recap;

    let payments: Vec<_> = (recap.payments.iter())
        .map(|p| {
            (
                p.fund_label.as_str(),
                p.payment_date,
                p.procedure_count,
                p.total_amount,
            )
        })
        .collect();
    assert_eq!(
        payments,
        [(FUND, day(30), 2, 2 * SESSION), (FUND, day(30), 1, SESSION)]
    );
    assert_eq!(
        (recap.procedure_count, recap.total_amount),
        (3, 3 * SESSION)
    );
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

/// Claire's procedure of 1 September, billed this much to CPAM Paris or to no fund, and a
/// 60,00 € line of that day with an SSN no record holds.
async fn one_to_link(
    ctx: &Ctx,
    billed: i64,
    has_fund: bool,
) -> anyhow::Result<(String, NormalizedPdfLine, String)> {
    let paris = ctx
        .funds
        .create_fund("93".to_string(), "CPAM Paris".to_string())
        .await?;
    let fund = has_fund.then_some(paris.id.as_str());
    let ids = sessions(ctx, fund, &[billed]).await?;
    let mut line = pdf_line(0, 1, 1, LINKED);
    line.ssn = "2850000000009".to_string();
    Ok((ids[0].clone(), line, paris.id))
}

/// The procedure offered for the only line of a statement.
fn offered(read: &ReconcileAndCandidatesResponse) -> &NotFoundCandidate {
    match read.reconciliation.matches.as_slice() {
        [ReconciliationMatch::NotFoundIssue {
            nearby_candidates, ..
        }] => &nearby_candidates[0],
        other => panic!("the line finds nothing, not {other:?}"),
    }
}

/// FPA-S32 — the fund paid less than the procedure linked: it is said, then disputed.
#[tokio::test]
async fn fpa_s32_a_linked_procedure_paid_less_stays_awaited() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (procedure_id, line, paris) = one_to_link(&ctx, 80_000, true).await?;

    let read = read_statement(&ctx, vec![line.clone()]).await?;
    let offer = offered(&read);
    assert_eq!(offer.fund_id, Some(paris));
    assert_eq!(offer.gap, 20_000);
    assert_eq!(offer.differences, [AnomalyType::AmountMismatch]);
    let disputed = AutoCorrection::DisputeAmount {
        procedure_id: procedure_id.clone(),
        paid_amount: LINKED,
    };
    validate(&ctx, read, vec![disputed, link(&line, &procedure_id)]).await?;

    let procedure = ctx.procedures.read_procedure(&procedure_id).await?;
    let procedure = procedure.expect("the procedure is stored");
    assert_eq!(
        procedure.payment_status,
        ProcedureStatus::PartiallyReconciled
    );
    assert_eq!(procedure.billed_amount, 80_000);
    assert_eq!(procedure.paid_amount, Some(LINKED));
    assert!(procedure.is_unpaid(), "20,00 € are still awaited");
    let total: i64 = sqlx::query_scalar("SELECT total_amount FROM fund_payment_group")
        .fetch_one(&ctx.pool)
        .await?;
    assert_eq!(total, LINKED);
    Ok(())
}

/// FPA-S33 — the procedure linked has no fund: it is said, and takes the statement's.
#[tokio::test]
async fn fpa_s33_a_linked_procedure_with_no_fund_takes_the_lines() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (procedure_id, line, paris) = one_to_link(&ctx, LINKED, false).await?;

    let read = read_statement(&ctx, vec![line.clone()]).await?;
    assert_eq!(offered(&read).fund_id, None);
    assert_eq!(offered(&read).differences, [AnomalyType::FundMismatch]);
    let corrected = AutoCorrection::FundMismatch {
        procedure_id: procedure_id.clone(),
        pdf_fund_label: FUND.to_string(),
    };
    validate(&ctx, read, vec![link(&line, &procedure_id), corrected]).await?;

    let procedure = ctx.procedures.read_procedure(&procedure_id).await?;
    let procedure = procedure.expect("the procedure is stored");
    assert_eq!(procedure.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(procedure.fund_id, Some(paris));
    Ok(())
}

/// FPA-S34 — the amount of the procedure linked was wrong: it takes the line's.
#[tokio::test]
async fn fpa_s34_a_linked_procedure_takes_the_lines_amount() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (procedure_id, line, _) = one_to_link(&ctx, 80_000, true).await?;

    let read = read_statement(&ctx, vec![line.clone()]).await?;
    let corrected = AutoCorrection::AmountMismatch {
        procedure_id: procedure_id.clone(),
        pdf_amount: LINKED,
    };
    validate(&ctx, read, vec![corrected, link(&line, &procedure_id)]).await?;

    let procedure = ctx.procedures.read_procedure(&procedure_id).await?;
    let procedure = procedure.expect("the procedure is stored");
    assert_eq!(procedure.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(procedure.billed_amount, LINKED);
    Ok(())
}

/// FPA-240B — a difference left open, or disputed at another amount than the line's, refuses
/// the validation: nothing is written.
#[tokio::test]
async fn fpa_240b_a_difference_left_open_refuses_the_validation() -> anyhow::Result<()> {
    for (billed, has_fund, paid) in [
        (80_000, true, None),
        (80_000, true, Some(50_000)),
        (LINKED, false, None),
        (80_000, false, Some(LINKED)),
    ] {
        let ctx = build_ctx().await?;
        let (procedure_id, line, _) = one_to_link(&ctx, billed, has_fund).await?;
        let read = read_statement(&ctx, vec![line.clone()]).await?;
        let mut corrections = vec![link(&line, &procedure_id)];
        corrections.extend(paid.map(|paid_amount| AutoCorrection::DisputeAmount {
            procedure_id: procedure_id.clone(),
            paid_amount,
        }));

        let refused = validate(&ctx, read, corrections).await;

        match refused {
            Err(FundPaymentReconciliationError::Task(
                FundPaymentReconciliationTask::LinkedProcedureDiffers { procedure_id: said },
            )) => assert_eq!(said, procedure_id),
            other => panic!("{billed}, {has_fund}, {paid:?}: refused, not {other:?}"),
        }
        assert_eq!(
            statuses(&ctx, &[procedure_id]).await?,
            [ProcedureStatus::Created]
        );
        assert_eq!(payments_of(&ctx).await?, []);
    }
    Ok(())
}

/// FPA-161, FPA-240A — a procedure of the line's amount and fund, the fund written another way,
/// differs in nothing.
#[tokio::test]
async fn fpa_240a_a_procedure_like_its_line_differs_in_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (procedure_id, line, _) = one_to_link(&ctx, LINKED, true).await?;

    let read = read_statement(&ctx, vec![line.clone()]).await?;
    assert_eq!(offered(&read).differences, []);
    validate(&ctx, read, vec![link(&line, &procedure_id)]).await?;

    assert_eq!(
        statuses(&ctx, &[procedure_id]).await?,
        [ProcedureStatus::Reconciled]
    );
    Ok(())
}

/// FPA-S37 — of two procedures of one day, the fund's is matched; the other stays, and is not
/// reported.
#[tokio::test]
async fn fpa_s37_a_procedure_to_be_paid_by_cheque_is_left_to_it() -> anyhow::Result<()> {
    for method in NOT_A_FUND {
        let ctx = build_ctx().await?;
        let ids = sessions(&ctx, None, &[LINKED, LINKED]).await?;
        sqlx::query(r#"UPDATE "procedure" SET procedure_date = '2026-09-01'"#)
            .execute(&ctx.pool)
            .await?;
        expect(&ctx, &ids[0], method).await?;

        let read = read_statement(&ctx, vec![pdf_line(0, 1, 1, LINKED)]).await?;
        assert!(
            matches!(
                read.reconciliation.matches.as_slice(),
                [ReconciliationMatch::PerfectSingleMatch { db_match, .. }]
                    if db_match.procedure_id == ids[1]
            ),
            "{method:?}"
        );
        validate(&ctx, read, vec![]).await?;

        assert_eq!(
            statuses(&ctx, &ids).await?,
            [ProcedureStatus::Created, ProcedureStatus::Reconciled],
            "{method:?}"
        );
        assert_eq!(
            stored(&ctx, &ids[0]).await?.expected_payment_method(),
            method
        );
        let report = ctx
            .reading
            .find_unreconciled_in_range(day(1), day(30))
            .await?;
        assert!(report.procedures.is_empty(), "{method:?}");
    }
    Ok(())
}

/// FPA-S38 — the fund pays what was expected by cheque: it is offered with its method, and
/// linking it makes it the fund's.
#[tokio::test]
async fn fpa_s38_linking_a_procedure_expected_by_cheque_makes_it_the_funds() -> anyhow::Result<()> {
    for method in NOT_A_FUND {
        let ctx = build_ctx().await?;
        let (id, mut line, _) = one_to_link(&ctx, LINKED, true).await?;
        line.ssn = CLAIRE_SSN.to_string();
        expect(&ctx, &id, method).await?;

        let read = read_statement(&ctx, vec![line.clone()]).await?;
        assert_eq!(offered(&read).expected_payment_method, method);
        validate(&ctx, read, vec![link(&line, &id)]).await?;

        let linked = stored(&ctx, &id).await?;
        assert_eq!(linked.payment_status, ProcedureStatus::Reconciled);
        assert_eq!(
            linked.expected_payment_method(),
            ExpectedPaymentMethod::Fund
        );
    }
    Ok(())
}

/// FPA-240C — one the statement also corrects keeps its correction.
#[tokio::test]
async fn fpa_240c_a_linked_procedure_keeps_what_the_statement_corrects() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (id, line, paris) = one_to_link(&ctx, LINKED, false).await?;
    expect(&ctx, &id, ExpectedPaymentMethod::Cash).await?;
    let corrected = AutoCorrection::FundMismatch {
        procedure_id: id.clone(),
        pdf_fund_label: FUND.to_string(),
    };

    let read = read_statement(&ctx, vec![line.clone()]).await?;
    validate(&ctx, read, vec![corrected, link(&line, &id)]).await?;

    let linked = stored(&ctx, &id).await?;
    assert_eq!(linked.fund_id, Some(paris));
    assert_eq!(
        linked.expected_payment_method(),
        ExpectedPaymentMethod::Fund
    );
    Ok(())
}

/// FPA-101 — a negative line does not take one either.
#[tokio::test]
async fn fpa_101_a_negative_line_leaves_a_procedure_to_be_paid_by_cheque() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (id, _, _) = one_to_link(&ctx, -LINKED, true).await?;
    // A payment below 0 is set aside: another line keeps it above.
    let lines = || vec![pdf_line(0, 1, 1, -LINKED), pdf_line(1, 20, 20, 2 * LINKED)];
    let is_taken = |read: &ReconcileAndCandidatesResponse| {
        read.reconciliation.matches.iter().any(|found| {
            matches!(found, ReconciliationMatch::PerfectSingleMatch { db_match, .. }
                if db_match.procedure_id == id)
        })
    };
    assert!(is_taken(&read_statement(&ctx, lines()).await?));

    expect(&ctx, &id, ExpectedPaymentMethod::Check).await?;

    assert!(!is_taken(&read_statement(&ctx, lines()).await?));
    Ok(())
}

/// FPA-101, FPA-150 — nor does it count among those that block a line.
#[tokio::test]
async fn fpa_101_one_to_be_paid_by_cheque_does_not_make_a_line_too_many() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let ids = sessions(&ctx, None, &[SESSION; 9]).await?;
    expect(&ctx, &ids[0], ExpectedPaymentMethod::Check).await?;

    let read = read_statement(&ctx, vec![pdf_line(0, 1, 30, SESSION)]).await?;

    assert!(!matches!(
        read.reconciliation.matches.as_slice(),
        [ReconciliationMatch::TooManyMatchIssue { .. }]
    ));
    Ok(())
}

/// FPA-076, FPA-240C — a validation whose last write fails leaves the linked procedure to its
/// cheque.
#[tokio::test]
async fn fpa_076_a_validation_that_fails_leaves_the_method_expected() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (id, line, _) = one_to_link(&ctx, LINKED, true).await?;
    expect(&ctx, &id, ExpectedPaymentMethod::Check).await?;
    sqlx::query(
        "CREATE TRIGGER refuse_lines BEFORE INSERT ON fund_payment_line
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END",
    )
    .execute(&ctx.pool)
    .await?;
    let read = read_statement(&ctx, vec![line.clone()]).await?;

    assert!(validate(&ctx, read, vec![link(&line, &id)]).await.is_err());

    let kept = stored(&ctx, &id).await?;
    assert_eq!(kept.payment_status, ProcedureStatus::Created);
    assert_eq!(kept.expected_payment_method(), ExpectedPaymentMethod::Check);
    Ok(())
}
