//! Integration tests for a negative line linked while its statement is reconciled
//! (`docs/spec/core/fund-payment-auto-match.md`, FPA-241 to FPA-244), against an
//! in-memory SQLite database: the statement is read, its line linked, validated.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        fund::{
            FundPaymentGroup, FundPaymentService, FundService, SqliteFundPaymentRepository,
            SqliteFundRepository,
        },
        patient::{Patient, PatientService, SqlitePatientRepository},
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
    use_cases::fund_payment_reconciliation::{
        AutoCorrection, FundPaymentGroupCandidate, FundPaymentReconciliationError,
        FundPaymentReconciliationOrchestrator, LineRefundSources, NormalizedPdfLine,
        PdfParseResult, PdfProcedureGroup, ReconciliationMatch, ReconciliationService, SplitPart,
    },
};
use serde_json::json;
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const TAKEN_BACK: i64 = -76_800;
const FUND: &str = "CPAM n° 93";
/// The SSN the statement gives for the line.
const LINE_SSN: &str = "2850693000001";
const OTHER_SSN: &str = "2860793000002";
const OMAR_SSN: &str = "1700193000003";

struct Ctx {
    reading: ReconciliationService,
    validation: FundPaymentReconciliationOrchestrator,
    payments: Arc<FundPaymentService>,
    procedures: Arc<ProcedureService>,
    patients: Arc<PatientService>,
    refunds: Arc<SqliteProcedureRefundRepository>,
    fund_id: String,
    visit: String,
    pool: SqlitePool,
    bus: Arc<EventBus>,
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
    let refunds = Arc::new(SqliteProcedureRefundRepository::new(pool.clone()));

    let fund = funds
        .create_fund("93".to_string(), FUND.to_string())
        .await?;
    let visit = types
        .add_procedure_type("Visite".to_string(), 76_800, None)
        .await?;

    Ok(Ctx {
        reading: ReconciliationService::new(
            procedure_repo,
            fund_repo,
            payment_repo,
            patient_repo,
            refunds.clone(),
        ),
        validation: FundPaymentReconciliationOrchestrator::new(
            funds,
            procedures.clone(),
            payments.clone(),
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        ),
        payments,
        procedures,
        patients,
        refunds,
        fund_id: fund.id,
        visit: visit.id,
        pool,
        bus,
    })
}

async fn patient(ctx: &Ctx, name: &str, ssn: Option<&str>) -> anyhow::Result<String> {
    Ok(ctx
        .patients
        .create_patient(Some(name.to_string()), ssn.map(str::to_string))
        .await?
        .id)
}

async fn procedure(
    ctx: &Ctx,
    patient: &str,
    on: NaiveDate,
    amount: i64,
    status: ProcedureStatus,
) -> anyhow::Result<String> {
    let received = (status == ProcedureStatus::FundPaid).then_some(amount);
    Ok(ctx
        .procedures
        .create_procedure(
            patient.to_string(),
            Some(ctx.fund_id.clone()),
            ctx.visit.clone(),
            on,
            amount,
            PaymentMethod::None,
            None,
            None,
            received,
            status,
        )
        .await?
        .id)
}

async fn paid(ctx: &Ctx, patient: &str, on: NaiveDate, amount: i64) -> anyhow::Result<String> {
    procedure(ctx, patient, on, amount, ProcedureStatus::FundPaid).await
}

fn pdf_line(index: u32, ssn: &str, name: &str, on: NaiveDate, amount: i64) -> NormalizedPdfLine {
    NormalizedPdfLine {
        line_index: index,
        payment_date: day(11, 20),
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

/// The fund's -76,80 € of 14/09/2026.
fn taken_back(index: u32) -> NormalizedPdfLine {
    pdf_line(index, LINE_SSN, "EXEMPLE CLAIRE", day(9, 14), TAKEN_BACK)
}

/// A statement read: what each negative line is offered, and the payment to validate.
struct Statement {
    candidates: Vec<FundPaymentGroupCandidate>,
    offered: Vec<LineRefundSources>,
}

/// The payment of 20/11/2026: the given lines, and one of Omar's procedures that
/// makes its total 412,30 €.
async fn read_statement(ctx: &Ctx, lines: Vec<NormalizedPdfLine>) -> anyhow::Result<Statement> {
    const TOTAL: i64 = 412_300;
    let billed = TOTAL - lines.iter().map(|line| line.amount).sum::<i64>();
    let omar = patient(ctx, "Omar EXEMPLE", Some(OMAR_SSN)).await?;
    procedure(ctx, &omar, day(11, 3), billed, ProcedureStatus::Created).await?;

    let mut lines = lines;
    lines.push(pdf_line(90, OMAR_SSN, "EXEMPLE OMAR", day(11, 3), billed));
    let read = ctx
        .reading
        .reconcile(PdfParseResult {
            groups: vec![PdfProcedureGroup {
                fund_label: FUND.to_string(),
                fund_full_name: FUND.to_string(),
                payment_date: day(11, 20),
                total_amount: TOTAL,
                is_read: true,
                is_total_valid: true,
                lines_total: TOTAL,
                lines,
            }],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await?;
    let offered = read
        .reconciliation
        .matches
        .into_iter()
        .filter_map(|found| match found {
            ReconciliationMatch::NotFoundIssue {
                refund_sources,
                nearby_candidates,
                ..
            } => {
                assert!(nearby_candidates.is_empty(), "FPA-161: sources instead");
                Some(refund_sources)
            }
            _ => None,
        })
        .collect();
    Ok(Statement {
        candidates: read.candidates,
        offered,
    })
}

async fn validate(
    ctx: &Ctx,
    statement: Statement,
    corrections: Vec<AutoCorrection>,
) -> Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError> {
    ctx.validation
        .create_multiple_with_auto_corrections(
            statement.candidates,
            corrections,
            ctx.patients.clone(),
        )
        .await
}

fn link(line: NormalizedPdfLine, source: &str) -> AutoCorrection {
    AutoCorrection::LinkRefund {
        line,
        source_procedure_id: source.to_string(),
    }
}

/// The procedure the link made of the line, through the source's refund record.
async fn refund_of(ctx: &Ctx, source: &str) -> anyhow::Result<Procedure> {
    let record = ctx.refunds.find_by_source_procedure_id(source).await?;
    let record = record.expect("REF-130: a refund record");
    let line = ctx
        .procedures
        .read_procedure(&record.refund_procedure_id)
        .await?;
    Ok(line.expect("the line's procedure is stored"))
}

async fn status(ctx: &Ctx, id: &str) -> anyhow::Result<ProcedureStatus> {
    let found = ctx.procedures.read_procedure(id).await?;
    Ok(found.expect("the procedure is stored").payment_status)
}

async fn record_of(ctx: &Ctx, id: &str) -> anyhow::Result<Patient> {
    let found = ctx.patients.read_patient(id).await?;
    Ok(found.expect("the patient is stored"))
}

async fn count(ctx: &Ctx, table: &str) -> anyhow::Result<i64> {
    let sql = format!("SELECT COUNT(*) FROM {table}");
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(&ctx.pool)
        .await?)
}

/// FPA-S1 — The source is offered as exact, and the validation makes the line its
/// refund, in the statement's payment.
#[tokio::test]
async fn fpa_s1_a_payment_taken_back_is_linked_at_the_validation() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", Some(LINE_SSN)).await?;
    let source = paid(&ctx, &claire, day(9, 14), 76_800).await?;

    let statement = read_statement(&ctx, vec![taken_back(1)]).await?;
    assert_eq!(statement.offered.len(), 1);
    let offered = &statement.offered[0];
    assert!(offered.nearby.is_empty());
    assert_eq!(offered.exact.len(), 1);
    assert_eq!(offered.exact[0].procedure_id, source);
    assert_eq!(offered.exact[0].received_amount, 76_800);
    assert_eq!(offered.exact[0].gap, 0);
    assert!(!offered.exact[0].has_other_ssn);

    let mut updates = ctx.bus.subscribe::<ProcedureUpdated>()?;
    let groups = validate(&ctx, statement, vec![link(taken_back(1), &source)]).await?;
    assert!(updates.try_recv().is_ok(), "REF-253: ProcedureUpdated");

    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);
    let line = refund_of(&ctx, &source).await?;
    assert_eq!(line.payment_status, ProcedureStatus::OverpaymentRefund);
    assert_eq!(line.billed_amount, TAKEN_BACK);
    assert_eq!(line.paid_amount, Some(TAKEN_BACK));
    assert_eq!(line.procedure_date, day(9, 14));
    assert_eq!(line.procedure_type_id, ctx.visit);
    assert_eq!(line.patient_id, claire);
    assert_eq!(line.fund_id, Some(ctx.fund_id.clone()));
    let stored = ctx.refunds.find_by_source_procedure_id(&source).await?;
    let stored = stored.expect("a refund record");
    assert_eq!(stored.refund_bank_transfer_id, None);
    assert_eq!(stored.refund_date, day(11, 20));
    assert_eq!(stored.previous_payment_status, ProcedureStatus::FundPaid);

    assert_eq!(groups.len(), 1);
    assert_eq!(stored.refund_fund_payment_group_id, groups[0].id);
    let payment = ctx.payments.read_group(&groups[0].id).await?;
    let payment = payment.expect("the payment is stored");
    assert_eq!(payment.total_amount, 412_300);
    assert!(payment.lines.iter().any(|l| l.procedure_id == line.id));
    assert_eq!(count(&ctx, "bank_transfer").await?, 0);
    Ok(())
}

/// FPA-041 — A negative line takes no positive procedure, not even one of the same
/// patient and day that waits for its payment.
#[tokio::test]
async fn fpa_041_a_negative_line_takes_no_positive_procedure() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", Some(LINE_SSN)).await?;
    let source = paid(&ctx, &claire, day(9, 2), 76_800).await?;
    let waiting = procedure(&ctx, &claire, day(9, 14), 76_800, ProcedureStatus::Created).await?;

    let mut period = taken_back(2);
    period.procedure_end_date = day(9, 15);
    period.is_period = true;
    let statement = read_statement(&ctx, vec![taken_back(1), period]).await?;

    assert_eq!(statement.offered.len(), 2, "both lines ask for a source");
    for offered in &statement.offered {
        assert_eq!(offered.exact.len() + offered.nearby.len(), 1);
        assert!(offered
            .exact
            .iter()
            .chain(&offered.nearby)
            .all(|s| s.procedure_id == source));
    }
    assert_eq!(status(&ctx, &waiting).await?, ProcedureStatus::Created);
    Ok(())
}

/// FPA-S2 — The refund keeps the statement's amount, whatever the source received.
#[tokio::test]
async fn fpa_s2_a_source_of_another_amount_is_offered_with_its_gap() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", Some(LINE_SSN)).await?;
    let source = paid(&ctx, &claire, day(9, 2), 80_000).await?;

    let statement = read_statement(&ctx, vec![taken_back(1)]).await?;
    assert!(statement.offered[0].exact.is_empty());
    assert_eq!(statement.offered[0].nearby.len(), 1);
    assert_eq!(statement.offered[0].nearby[0].gap, 3_200);

    validate(&ctx, statement, vec![link(taken_back(1), &source)]).await?;

    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);
    assert_eq!(refund_of(&ctx, &source).await?.billed_amount, TAKEN_BACK);
    Ok(())
}

/// FPA-S3 — A record with no SSN takes the statement's.
#[tokio::test]
async fn fpa_s3_a_record_with_no_ssn_takes_the_statements() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", None).await?;
    let source = paid(&ctx, &claire, day(9, 14), 76_800).await?;

    let statement = read_statement(&ctx, vec![taken_back(1)]).await?;
    assert!(statement.offered[0].exact.is_empty());
    assert_eq!(statement.offered[0].nearby.len(), 1);
    assert!(!statement.offered[0].nearby[0].has_other_ssn);
    let records = count(&ctx, "patient").await?;

    validate(&ctx, statement, vec![link(taken_back(1), &source)]).await?;

    assert_eq!(
        record_of(&ctx, &claire).await?.ssn.as_deref(),
        Some(LINE_SSN)
    );
    assert_eq!(refund_of(&ctx, &source).await?.patient_id, claire);
    assert_eq!(count(&ctx, "patient").await?, records);
    Ok(())
}

/// FPA-S4 — A record's own SSN is never replaced, and no second record is made.
#[tokio::test]
async fn fpa_s4_a_record_with_another_ssn_keeps_it() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", Some(OTHER_SSN)).await?;
    let source = paid(&ctx, &claire, day(9, 14), 76_800).await?;

    let statement = read_statement(&ctx, vec![taken_back(1)]).await?;
    assert!(statement.offered[0].nearby[0].has_other_ssn);
    let records = count(&ctx, "patient").await?;

    validate(&ctx, statement, vec![link(taken_back(1), &source)]).await?;

    assert_eq!(
        record_of(&ctx, &claire).await?.ssn.as_deref(),
        Some(OTHER_SSN)
    );
    assert_eq!(refund_of(&ctx, &source).await?.patient_id, claire);
    assert_eq!(count(&ctx, "patient").await?, records);
    Ok(())
}

/// FPA-S5 — The refund is the patient's the statement names, not the source's.
#[tokio::test]
async fn fpa_s5_the_refund_of_another_patients_procedure_is_the_lines() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", Some(LINE_SSN)).await?;
    let julie = patient(&ctx, "Julie EXEMPLE", Some(OTHER_SSN)).await?;
    let source = paid(&ctx, &julie, day(9, 14), 76_800).await?;

    let statement = read_statement(&ctx, vec![taken_back(1)]).await?;
    assert!(statement.offered[0].nearby[0].has_other_ssn);

    validate(&ctx, statement, vec![link(taken_back(1), &source)]).await?;

    assert_eq!(status(&ctx, &source).await?, ProcedureStatus::Overpaid);
    assert_eq!(refund_of(&ctx, &source).await?.patient_id, claire);
    for (record, ssn) in [(&claire, LINE_SSN), (&julie, OTHER_SSN)] {
        assert_eq!(record_of(&ctx, record).await?.ssn.as_deref(), Some(ssn));
    }
    Ok(())
}

/// FPA-242 — Lines of one unknown SSN, linked to two patients' procedures: the first
/// in the statement decides, whatever the order the user linked them in, and for a
/// procedure created from that SSN too.
#[tokio::test]
async fn fpa_242_the_first_line_of_an_unknown_ssn_names_its_patient() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", None).await?;
    let julie = patient(&ctx, "Julie EXEMPLE", None).await?;
    let claires = paid(&ctx, &claire, day(9, 14), 76_800).await?;
    let julies = paid(&ctx, &julie, day(9, 14), 76_800).await?;
    let created = pdf_line(3, LINE_SSN, "EXEMPLE CLAIRE", day(10, 5), 30_000);

    let statement =
        read_statement(&ctx, vec![taken_back(1), taken_back(2), created.clone()]).await?;
    let records = count(&ctx, "patient").await?;

    validate(
        &ctx,
        statement,
        vec![
            AutoCorrection::CreateProcedure {
                line_index: created.line_index,
                ssn: created.ssn,
                patient_name: created.patient_name,
                procedure_date: created.procedure_start_date,
                billed_amount: created.amount,
                pdf_fund_label: created.fund_name,
            },
            link(taken_back(2), &julies),
            link(taken_back(1), &claires),
        ],
    )
    .await?;

    assert_eq!(refund_of(&ctx, &claires).await?.patient_id, claire);
    assert_eq!(refund_of(&ctx, &julies).await?.patient_id, claire);
    assert_eq!(
        record_of(&ctx, &claire).await?.ssn.as_deref(),
        Some(LINE_SSN)
    );
    assert_eq!(record_of(&ctx, &julie).await?.ssn, None);
    let created_for: String =
        sqlx::query_scalar("SELECT patient_id FROM \"procedure\" WHERE billed_amount = 30000")
            .fetch_one(&ctx.pool)
            .await?;
    assert_eq!(created_for, claire, "FPA-259: after the linked lines");
    assert_eq!(count(&ctx, "patient").await?, records);
    Ok(())
}

/// FPA-242 — A patient who takes an SSN from one line keeps it at the next.
#[tokio::test]
async fn fpa_242_an_ssn_just_taken_is_not_replaced_by_another_line() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", None).await?;
    let first = paid(&ctx, &claire, day(9, 14), 76_800).await?;
    let second = paid(&ctx, &claire, day(9, 15), 76_800).await?;
    let mut other_line = taken_back(2);
    other_line.ssn = OTHER_SSN.to_string();

    let statement = read_statement(&ctx, vec![taken_back(1), other_line.clone()]).await?;
    validate(
        &ctx,
        statement,
        vec![link(taken_back(1), &first), link(other_line, &second)],
    )
    .await?;

    assert_eq!(
        record_of(&ctx, &claire).await?.ssn.as_deref(),
        Some(LINE_SSN)
    );
    assert_eq!(refund_of(&ctx, &second).await?.patient_id, claire);
    Ok(())
}

/// FPA-246 — A negative line's SSN is the patient's a link gave it to in the same
/// validation, not the patient's whose procedure it takes back.
#[tokio::test]
async fn fpa_246_an_ssn_a_link_gave_names_the_patient_of_a_negative_line() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", None).await?;
    let julie = patient(&ctx, "Julie EXEMPLE", Some(OTHER_SSN)).await?;
    let source = paid(&ctx, &julie, day(9, 14), 76_800).await?;
    let due = procedure(&ctx, &claire, day(8, 3), 60_000, ProcedureStatus::Created).await?;
    let line = pdf_line(2, LINE_SSN, "EXEMPLE CLAIRE", day(10, 1), 60_000);

    let statement = read_statement(&ctx, vec![taken_back(1), line.clone()]).await?;
    let link_due = AutoCorrection::LinkProcedure {
        line_index: line.line_index,
        procedure_id: due,
        pdf_ssn: line.ssn,
        pdf_fund_label: line.fund_name,
        pdf_amount: line.amount,
        payment_date: line.payment_date,
    };
    validate(
        &ctx,
        statement,
        vec![link(taken_back(1), &source), link_due],
    )
    .await?;

    assert_eq!(
        record_of(&ctx, &claire).await?.ssn.as_deref(),
        Some(LINE_SSN)
    );
    assert_eq!(refund_of(&ctx, &source).await?.patient_id, claire);
    Ok(())
}

/// FPA-243 — A link that cannot be made rejects the whole validation.
#[tokio::test]
async fn fpa_243_a_link_refused_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire EXEMPLE", None).await?;
    let source = paid(&ctx, &claire, day(9, 14), 76_800).await?;
    let unpaid = procedure(
        &ctx,
        &claire,
        day(9, 14),
        76_800,
        ProcedureStatus::Reconciled,
    )
    .await?;
    let mut positive = taken_back(1);
    positive.amount = 76_800;
    let of_no_payment = taken_back(3);

    let statement = read_statement(&ctx, vec![taken_back(1), taken_back(2)]).await?;
    let procedures = count(&ctx, "\"procedure\"").await?;

    let create = |line: NormalizedPdfLine| AutoCorrection::CreateProcedure {
        line_index: line.line_index,
        ssn: line.ssn,
        patient_name: line.patient_name,
        procedure_date: line.procedure_start_date,
        billed_amount: line.amount,
        pdf_fund_label: line.fund_name,
    };
    let refusals = [
        (
            "one source, two lines",
            vec![link(taken_back(1), &source), link(taken_back(2), &source)],
            json!({ "code": "RefundSourceLinkedTwice", "procedure_id": source }),
        ),
        (
            "a source no fund paid",
            vec![link(taken_back(1), &unpaid)],
            json!({ "code": "RefundSourceNotEligible", "procedure_id": unpaid }),
        ),
        (
            "an unknown source",
            vec![link(taken_back(1), "nobody")],
            json!({ "code": "RefundSourceNotEligible", "procedure_id": "nobody" }),
        ),
        (
            "a positive line",
            vec![link(positive, &source)],
            json!({ "code": "LinkedLineNotNegative" }),
        ),
        (
            "a line of no payment",
            vec![
                create(taken_back(1)),
                create(taken_back(2)),
                link(of_no_payment, &source),
            ],
            json!({ "code": "PaymentAlreadyImported" }),
        ),
    ];
    for (case, corrections, refusal) in refusals {
        let candidates = statement.candidates.clone();
        let answer = ctx
            .validation
            .create_multiple_with_auto_corrections(candidates, corrections, ctx.patients.clone())
            .await;
        let error = answer.expect_err(case);
        assert_eq!(serde_json::to_value(&error)?, refusal, "{case}");
        assert_eq!(count(&ctx, "fund_payment_group").await?, 0, "{case}");
        assert_eq!(count(&ctx, "\"procedure\"").await?, procedures, "{case}");
        assert_eq!(count(&ctx, "procedure_refund").await?, 0, "{case}");
        assert_eq!(status(&ctx, &source).await?, ProcedureStatus::FundPaid);
        assert_eq!(record_of(&ctx, &claire).await?.ssn, None, "{case}");
    }
    Ok(())
}

/// FPA-040 — With no procedure to take back, the line is created with no link.
#[tokio::test]
async fn fpa_040_a_negative_line_with_no_source_is_created_with_no_link() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let line = taken_back(1);

    let statement = read_statement(&ctx, vec![line.clone()]).await?;
    assert_eq!(statement.offered, [LineRefundSources::default()]);

    let groups = validate(
        &ctx,
        statement,
        vec![AutoCorrection::CreateProcedure {
            line_index: line.line_index,
            ssn: line.ssn,
            patient_name: line.patient_name,
            procedure_date: line.procedure_start_date,
            billed_amount: line.amount,
            pdf_fund_label: line.fund_name,
        }],
    )
    .await?;

    assert_eq!(groups[0].lines.len(), 2);
    assert_eq!(count(&ctx, "procedure_refund").await?, 0);
    Ok(())
}

/// FPA-257 — A negative line split in two is created as two negative
/// procedures with no link, whose amounts add up to the line's.
#[tokio::test]
async fn fpa_257_a_negative_line_split_in_two_gives_two_procedures_with_no_link(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let line = taken_back(1);
    let part = |date: &str, amount: i64| SplitPart {
        procedure_date: date.to_string(),
        billed_amount: Some(amount),
    };

    let statement = read_statement(&ctx, vec![line.clone()]).await?;
    let groups = validate(
        &ctx,
        statement,
        vec![AutoCorrection::SplitIntoProcedures {
            line,
            parts: vec![part("2026-09-14", -50_000), part("2026-09-14", -26_800)],
        }],
    )
    .await?;

    let mut negatives: Vec<i64> =
        sqlx::query_scalar("SELECT billed_amount FROM \"procedure\" WHERE billed_amount < 0")
            .fetch_all(&ctx.pool)
            .await?;
    negatives.sort_unstable();
    assert_eq!(negatives, [-50_000, -26_800]);
    // Omar's procedure and the two parts.
    assert_eq!(groups[0].lines.len(), 3);
    assert_eq!(count(&ctx, "procedure_refund").await?, 0);
    Ok(())
}
