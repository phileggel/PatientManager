//! Integration tests of the SSN a patient takes when their procedure is linked to a
//! statement's line (`docs/spec/core/fund-payment-auto-match.md`, FPA-245 to FPA-247),
//! against an in-memory SQLite database: the statement is read, linked, validated.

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
        AutoCorrection, FundPaymentGroupCandidate, FundPaymentReconciliationOrchestrator,
        LineSsnHolder, NormalizedPdfLine, PdfParseResult, PdfProcedureGroup, ReconciliationMatch,
        ReconciliationService,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const AMOUNT: i64 = 60_000;
const FUND: &str = "CPAM n° 93";
const CLAIRE_SSN: &str = "2850000000001";
const JULIE_SSN: &str = "2850000000002";
/// SSNs no record holds before the validation.
const NEW_SSN: &str = "2850000000008";
const OTHER_NEW_SSN: &str = "2850000000009";

struct Ctx {
    reading: ReconciliationService,
    validation: FundPaymentReconciliationOrchestrator,
    procedures: Arc<ProcedureService>,
    patients: Arc<PatientService>,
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
        .add_procedure_type("Visite".to_string(), AMOUNT, None)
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
            funds,
            procedures.clone(),
            payments,
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        ),
        procedures,
        patients,
        visit: visit.id,
        pool,
    })
}

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, day).expect("a real date")
}

async fn patient(ctx: &Ctx, name: &str, ssn: &str) -> anyhow::Result<String> {
    let created = (ctx.patients).create_patient(Some(name.to_string()), Some(ssn.to_string()));
    Ok(created.await?.id)
}

/// A record as an import may have left it, which no window writes: `change` is SQL.
async fn left_by_an_import(ctx: &Ctx, patient: &str, change: &str) -> anyhow::Result<()> {
    let sql = format!("UPDATE patient SET {change} WHERE id = $1");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(patient)
        .execute(&ctx.pool)
        .await?;
    Ok(())
}

async fn procedure(ctx: &Ctx, patient: &str, on: NaiveDate) -> anyhow::Result<String> {
    let created = ctx.procedures.create_procedure(
        patient.to_string(),
        None,
        ctx.visit.clone(),
        on,
        AMOUNT,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    );
    Ok(created.await?.id)
}

fn pdf_line(index: u32, ssn: &str, on: NaiveDate) -> NormalizedPdfLine {
    NormalizedPdfLine {
        line_index: index,
        payment_date: day(30),
        invoice_number: format!("{index:03}"),
        fund_name: FUND.to_string(),
        patient_name: "EXEMPLE CLAIRE".to_string(),
        ssn: ssn.to_string(),
        nature: "SF".to_string(),
        procedure_start_date: on,
        procedure_end_date: on,
        is_period: false,
        amount: AMOUNT,
    }
}

/// A statement read, none of its lines found: the payment to validate, who holds the
/// SSN of each line, and whether each procedure offered is another patient's.
struct Statement {
    candidates: Vec<FundPaymentGroupCandidate>,
    holders: Vec<Option<LineSsnHolder>>,
    others: Vec<bool>,
}

async fn read_statement(ctx: &Ctx, lines: &[NormalizedPdfLine]) -> anyhow::Result<Statement> {
    let total = AMOUNT * lines.len() as i64;
    let read = ctx
        .reading
        .reconcile(PdfParseResult {
            groups: vec![PdfProcedureGroup {
                fund_label: FUND.to_string(),
                fund_full_name: FUND.to_string(),
                payment_date: day(30),
                total_amount: total,
                is_read: true,
                is_total_valid: true,
                lines_total: total,
                lines: lines.to_vec(),
            }],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await?;
    let (mut holders, mut others) = (Vec::new(), Vec::new());
    for found in read.reconciliation.matches {
        if let ReconciliationMatch::NotFoundIssue {
            ssn_holder,
            nearby_candidates,
            ..
        } = found
        {
            holders.push(ssn_holder);
            others.extend(nearby_candidates.iter().map(|c| c.is_other_patients));
        }
    }
    assert_eq!(holders.len(), lines.len(), "no line finds its procedure");
    Ok(Statement {
        candidates: read.candidates,
        holders,
        others,
    })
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

fn create(line: &NormalizedPdfLine) -> AutoCorrection {
    AutoCorrection::CreateProcedure {
        line_index: line.line_index,
        ssn: line.ssn.clone(),
        patient_name: line.patient_name.clone(),
        procedure_date: line.procedure_start_date,
        billed_amount: line.amount,
        pdf_fund_label: line.fund_name.clone(),
    }
}

/// The fund of the statement given to each procedure linked, which has none (FPA-240B).
fn with_the_fund(corrections: Vec<AutoCorrection>) -> Vec<AutoCorrection> {
    let funds: Vec<_> = (corrections.iter())
        .filter_map(|correction| match correction {
            AutoCorrection::LinkProcedure { procedure_id, .. } => {
                Some(AutoCorrection::FundMismatch {
                    procedure_id: procedure_id.clone(),
                    pdf_fund_label: FUND.to_string(),
                })
            }
            _ => None,
        })
        .collect();
    corrections.into_iter().chain(funds).collect()
}

/// Reads these lines and validates them with these corrections, in the order given, the
/// linked procedures taking the statement's fund.
async fn validate(
    ctx: &Ctx,
    lines: &[NormalizedPdfLine],
    corrections: Vec<AutoCorrection>,
) -> anyhow::Result<()> {
    let statement = read_statement(ctx, lines).await?;
    ctx.validation
        .create_multiple_with_auto_corrections(
            statement.candidates,
            with_the_fund(corrections),
            ctx.patients.clone(),
        )
        .await?;
    Ok(())
}

async fn ssn_of(ctx: &Ctx, patient: &str) -> anyhow::Result<Option<String>> {
    let found = ctx.patients.read_patient(patient).await?;
    Ok(found.expect("the patient is stored").ssn)
}

async fn assert_reconciled(ctx: &Ctx, procedures: &[&str]) -> anyhow::Result<()> {
    for id in procedures {
        let found = ctx.procedures.read_procedure(id).await?;
        let status = found.expect("the procedure is stored").payment_status;
        assert_eq!(status, ProcedureStatus::Reconciled);
    }
    Ok(())
}

/// Who each stored procedure is of, but for those given.
async fn patients_of_others(ctx: &Ctx, known: &[&str]) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, patient_id FROM \"procedure\" ORDER BY procedure_date")
            .fetch_all(&ctx.pool)
            .await?;
    Ok((rows.into_iter())
        .filter(|(id, _)| !known.contains(&id.as_str()))
        .map(|(_, patient)| patient)
        .collect())
}

fn named(name: &str) -> Option<LineSsnHolder> {
    Some(LineSsnHolder {
        name: Some(name.to_string()),
    })
}

/// FPA-S18 — the line has another patient's SSN: both records keep their own.
#[tokio::test]
async fn fpa_s18_an_ssn_another_patient_holds_is_not_given() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire Exemple", CLAIRE_SSN).await?;
    let julie = patient(&ctx, "Julie Modèle", JULIE_SSN).await?;
    let hers = procedure(&ctx, &julie, day(14)).await?;
    let line = pdf_line(0, CLAIRE_SSN, day(14));

    let read = read_statement(&ctx, std::slice::from_ref(&line)).await?;
    assert_eq!(read.holders, [named("Claire Exemple")]);
    assert_eq!(read.others, [true]);
    let corrections = vec![link(&line, &hers)];
    validate(&ctx, &[line], corrections).await?;

    assert_reconciled(&ctx, &[&hers]).await?;
    assert_eq!(ssn_of(&ctx, &claire).await?.as_deref(), Some(CLAIRE_SSN));
    assert_eq!(ssn_of(&ctx, &julie).await?.as_deref(), Some(JULIE_SSN));
    Ok(())
}

/// FPA-S19 — a record with a wrong SSN takes the statement's, which nobody holds.
#[tokio::test]
async fn fpa_s19_a_wrong_ssn_is_replaced_by_the_statements() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire Exemple", CLAIRE_SSN).await?;
    let hers = procedure(&ctx, &claire, day(14)).await?;
    let line = pdf_line(0, NEW_SSN, day(14));

    let read = read_statement(&ctx, std::slice::from_ref(&line)).await?;
    assert_eq!(read.holders, [None]);
    assert_eq!(read.others, [false]);
    let corrections = vec![link(&line, &hers)];
    validate(&ctx, &[line], corrections).await?;

    assert_reconciled(&ctx, &[&hers]).await?;
    assert_eq!(ssn_of(&ctx, &claire).await?.as_deref(), Some(NEW_SSN));
    Ok(())
}

/// FPA-S20 — two patients linked to one new SSN: the statement's first line gives it.
#[tokio::test]
async fn fpa_s20_one_new_ssn_goes_to_the_patient_of_the_first_line() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire Exemple", CLAIRE_SSN).await?;
    let julie = patient(&ctx, "Julie Modèle", JULIE_SSN).await?;
    let of_claire = procedure(&ctx, &claire, day(10)).await?;
    let of_julie = procedure(&ctx, &julie, day(20)).await?;
    let lines = [pdf_line(0, NEW_SSN, day(10)), pdf_line(1, NEW_SSN, day(20))];

    // Julie's line was linked first: the statement's order counts, not the clicks'.
    let corrections = vec![link(&lines[1], &of_julie), link(&lines[0], &of_claire)];
    validate(&ctx, &lines, corrections).await?;

    assert_reconciled(&ctx, &[&of_claire, &of_julie]).await?;
    assert_eq!(ssn_of(&ctx, &claire).await?.as_deref(), Some(NEW_SSN));
    assert_eq!(ssn_of(&ctx, &julie).await?.as_deref(), Some(JULIE_SSN));
    Ok(())
}

/// FPA-S21 — one patient linked to two new SSNs takes the one of the first line,
/// whichever was linked first.
#[tokio::test]
async fn fpa_s21_two_new_ssns_leave_the_patient_the_first() -> anyhow::Result<()> {
    for clicks in [[0, 1], [1, 0]] {
        let ctx = build_ctx().await?;
        let claire = patient(&ctx, "Claire Exemple", CLAIRE_SSN).await?;
        let hers = [
            procedure(&ctx, &claire, day(10)).await?,
            procedure(&ctx, &claire, day(20)).await?,
        ];
        let lines = [
            pdf_line(0, NEW_SSN, day(10)),
            pdf_line(1, OTHER_NEW_SSN, day(20)),
        ];

        let corrections = (clicks.into_iter())
            .map(|clicked: usize| link(&lines[clicked], &hers[clicked]))
            .collect();
        validate(&ctx, &lines, corrections).await?;

        assert_reconciled(&ctx, &[&hers[0], &hers[1]]).await?;
        let taken = ssn_of(&ctx, &claire).await?;
        assert_eq!(taken.as_deref(), Some(NEW_SSN), "{clicks:?}");
    }
    Ok(())
}

/// FPA-245, FPA-246 — an SSN held before the validation stays its holder's, though a
/// link of the same validation replaces it on their record: no patient takes it, and a
/// procedure created with it is theirs.
#[tokio::test]
async fn fpa_245_an_ssn_replaced_in_the_same_validation_is_not_given() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire Exemple", CLAIRE_SSN).await?;
    let julie = patient(&ctx, "Julie Modèle", JULIE_SSN).await?;
    let of_claire = procedure(&ctx, &claire, day(5)).await?;
    let of_julie = procedure(&ctx, &julie, day(10)).await?;
    let lines = [
        pdf_line(0, NEW_SSN, day(5)),
        pdf_line(1, CLAIRE_SSN, day(10)),
        pdf_line(2, CLAIRE_SSN, day(15)),
        pdf_line(3, NEW_SSN, day(20)),
    ];

    let corrections = vec![
        link(&lines[0], &of_claire),
        link(&lines[1], &of_julie),
        create(&lines[2]),
        create(&lines[3]),
    ];
    validate(&ctx, &lines, corrections).await?;

    assert_eq!(ssn_of(&ctx, &claire).await?.as_deref(), Some(NEW_SSN));
    assert_eq!(ssn_of(&ctx, &julie).await?.as_deref(), Some(JULIE_SSN));
    // Both created procedures are Claire's: she held one SSN, a link gave her the other.
    let created = patients_of_others(&ctx, &[&of_claire, &of_julie]).await?;
    assert_eq!(created, [claire.clone(), claire]);
    Ok(())
}

/// FPA-246 — a line whose SSN another patient holds does not use up the patient's turn.
#[tokio::test]
async fn fpa_246_a_patient_takes_the_first_ssn_they_may() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    patient(&ctx, "Claire Exemple", CLAIRE_SSN).await?;
    let julie = patient(&ctx, "Julie Modèle", JULIE_SSN).await?;
    let first = procedure(&ctx, &julie, day(10)).await?;
    let second = procedure(&ctx, &julie, day(20)).await?;
    let lines = [
        pdf_line(0, CLAIRE_SSN, day(10)),
        pdf_line(1, NEW_SSN, day(20)),
    ];

    let corrections = vec![link(&lines[0], &first), link(&lines[1], &second)];
    validate(&ctx, &lines, corrections).await?;

    assert_eq!(ssn_of(&ctx, &julie).await?.as_deref(), Some(NEW_SSN));
    Ok(())
}

/// FPA-247 — of two records that hold the SSN, the one given is the one a created
/// procedure goes to; a record without a name is given without one.
#[tokio::test]
async fn fpa_247_the_holder_given_is_the_one_a_creation_uses() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = patient(&ctx, "Claire Exemple", CLAIRE_SSN).await?;
    let julie = patient(&ctx, "Julie Modèle", JULIE_SSN).await?;
    left_by_an_import(&ctx, &julie, &format!("ssn = '{CLAIRE_SSN}'")).await?;
    let unnamed = patient(&ctx, "Paul Fictif", OTHER_NEW_SSN).await?;
    left_by_an_import(&ctx, &unnamed, "name = NULL, is_anonymous = 1").await?;
    let lines = [
        pdf_line(0, CLAIRE_SSN, day(10)),
        pdf_line(1, OTHER_NEW_SSN, day(20)),
    ];

    let read = read_statement(&ctx, &lines).await?;
    validate(&ctx, &lines, vec![create(&lines[0]), create(&lines[1])]).await?;

    let of = patients_of_others(&ctx, &[]).await?;
    let holder = match &of[0] {
        id if *id == claire => "Claire Exemple",
        id if *id == julie => "Julie Modèle",
        id => panic!("the creation went to neither holder, but to {id}"),
    };
    assert_eq!(
        read.holders,
        [named(holder), Some(LineSsnHolder { name: None })]
    );
    Ok(())
}
