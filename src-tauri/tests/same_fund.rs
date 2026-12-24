//! Integration tests for a fund spelled in more than one way
//! (`docs/spec/core/fund-payment-auto-match.md`, FPA-055 to FPA-057;
//! `docs/spec/core/procedure-orchestration.md`, PRO-292A to PRO-292C), against an
//! in-memory SQLite database: a statement goes from its text to its validation.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        fund::{
            Fund, FundError, FundPaymentGroup, FundPaymentService, FundRepository, FundService,
            SqliteFundPaymentRepository, SqliteFundRepository,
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
        api::reconcile_and_create_candidates_fn, parsing::pdf_parser::parse_pdf_text,
        AutoCorrection, FundPaymentReconciliationOrchestrator, ReconcileAndCandidatesResponse,
        ReconciliationMatch, ReconciliationService,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const CAPITALS: &str = "MUTUELLE GENERALE";
const ACCENTS: &str = "Mutuelle générale";
const CLAIRE_SSN: &str = "2000000000001";

struct Ctx {
    reading: Arc<ReconciliationService>,
    validation: FundPaymentReconciliationOrchestrator,
    fund_repo: Arc<SqliteFundRepository>,
    funds: Arc<FundService>,
    procedures: Arc<ProcedureService>,
    patients: Arc<PatientService>,
    types: ProcedureTypeService,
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
    let payments = Arc::new(SqliteFundPaymentRepository::new(pool.clone()));
    let procedure_repo = Arc::new(SqliteProcedureRepository::new(pool.clone()));
    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let funds = Arc::new(FundService::new(fund_repo.clone(), bus.clone()));
    let procedures = Arc::new(ProcedureService::new(procedure_repo.clone(), bus.clone()));
    Ok(Ctx {
        reading: Arc::new(ReconciliationService::new(
            procedure_repo,
            fund_repo.clone(),
            payments.clone(),
            patient_repo.clone(),
            Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        )),
        validation: FundPaymentReconciliationOrchestrator::new(
            funds.clone(),
            procedures.clone(),
            Arc::new(FundPaymentService::new(payments, bus.clone())),
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        ),
        fund_repo,
        funds,
        procedures,
        patients: Arc::new(PatientService::new(patient_repo, bus.clone())),
        types: ProcedureTypeService::new(
            Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
            bus,
        ),
        pool,
    })
}

/// Records a fund as it is, a second spelling included: the form refuses that one.
async fn record(ctx: &Ctx, identifier: &str) -> anyhow::Result<Fund> {
    ctx.fund_repo.create_fund(identifier, identifier).await
}

async fn recorded(ctx: &Ctx) -> anyhow::Result<Vec<String>> {
    let sql = "SELECT fund_identifier FROM fund ORDER BY fund_identifier";
    Ok(sqlx::query_scalar(sql).fetch_all(&ctx.pool).await?)
}

/// A payment of one line of the statement, as the PDF writes it.
fn payment(day: &str, fund: &str, patient: &str, ssn: &str, amount: &str) -> String {
    format!(
        "{day}/2026 001 {fund} {patient} {ssn} SF 28/04/2026 {amount} €\n\
         Total réglé le {day}/2026 par {fund} {amount} €\n"
    )
}

async fn read(ctx: &Ctx, text: &str) -> anyhow::Result<ReconcileAndCandidatesResponse> {
    Ok(reconcile_and_create_candidates_fn(parse_pdf_text(text), ctx.reading.clone()).await?)
}

fn not_found(read: &ReconcileAndCandidatesResponse) -> usize {
    let is_not_found =
        |m: &&ReconciliationMatch| matches!(m, ReconciliationMatch::NotFoundIssue { .. });
    read.reconciliation
        .matches
        .iter()
        .filter(is_not_found)
        .count()
}

/// Validates with every line not found created (« Créer un nouvel acte »), clicked from
/// the last of the statement to the first.
async fn validate(
    ctx: &Ctx,
    read: ReconcileAndCandidatesResponse,
) -> anyhow::Result<Vec<FundPaymentGroup>> {
    let created = read
        .reconciliation
        .matches
        .iter()
        .rev()
        .filter_map(|found| match found {
            ReconciliationMatch::NotFoundIssue { pdf_line, .. } => {
                Some(AutoCorrection::CreateProcedure {
                    ssn: pdf_line.ssn.clone(),
                    patient_name: pdf_line.patient_name.clone(),
                    procedure_date: pdf_line.procedure_start_date,
                    payment_date: pdf_line.payment_date,
                    billed_amount: pdf_line.amount,
                    pdf_fund_label: pdf_line.fund_name.clone(),
                })
            }
            _ => None,
        })
        .collect();
    Ok(ctx
        .validation
        .create_multiple_with_auto_corrections(read.candidates, created, ctx.patients.clone())
        .await?)
}

/// Claire's procedure of 28/04/2026, 60,00 €, of this fund.
async fn procedure_of_claire(ctx: &Ctx, fund: &Fund) -> anyhow::Result<String> {
    let claire = ctx
        .patients
        .create_patient(
            Some("CLAIRE EXEMPLE".to_string()),
            Some(CLAIRE_SSN.to_string()),
        )
        .await?;
    let visit = ctx
        .types
        .add_procedure_type("Visite".to_string(), 60_000, None)
        .await?;
    let created = ctx.procedures.create_procedure(
        claire.id,
        Some(fund.id.clone()),
        visit.id,
        NaiveDate::from_ymd_opt(2026, 4, 28).expect("a real date"),
        60_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    );
    Ok(created.await?.id)
}

/// FPA-S15 — the payment is the recorded fund's, and no fund is added.
#[tokio::test]
async fn fpa_s15_a_fund_the_statement_spells_another_way_is_the_recorded_one() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    let fund = record(&ctx, CAPITALS).await?;
    let procedure = procedure_of_claire(&ctx, &fund).await?;
    let statement = payment("02/05", ACCENTS, "CLAIRE EXEMPLE", CLAIRE_SSN, "60,00");

    let first = read(&ctx, &statement).await?;
    assert_eq!(
        first.issue_count, 0,
        "her line is not among those to handle"
    );
    let groups = validate(&ctx, first).await?;

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].fund_id, fund.id);
    assert_eq!(groups[0].total_amount, 60_000);
    assert_eq!(groups[0].lines[0].procedure_id, procedure);
    assert_eq!(recorded(&ctx).await?, [CAPITALS]);
    assert!(read(&ctx, &statement).await?.already_imported);
    Ok(())
}

/// FPA-S16 — a longer name is another fund.
#[tokio::test]
async fn fpa_s16_a_fund_with_a_longer_name_is_a_new_one() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let short = record(&ctx, ACCENTS).await?;
    let longer = "Mutuelle générale de Paris";

    let statement = payment("02/05", longer, "CLAIRE EXEMPLE", CLAIRE_SSN, "60,00");
    let read = read(&ctx, &statement).await?;
    assert_eq!(not_found(&read), 1);
    let groups = validate(&ctx, read).await?;

    assert_eq!(recorded(&ctx).await?, [ACCENTS, longer]);
    assert_ne!(groups[0].fund_id, short.id);
    assert_eq!(groups[0].total_amount, 60_000);
    Ok(())
}

/// FPA-S17 — a fund recorded twice: the payment already imported is found under
/// either, and the new one goes to the first in alphabetical order.
#[tokio::test]
async fn fpa_s17_a_fund_recorded_twice_is_searched_whole_and_keeps_both() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let capitals = record(&ctx, CAPITALS).await?;
    let accents = record(&ctx, ACCENTS).await?;
    let old = |fund| payment("02/05", fund, "CLAIRE EXEMPLE", CLAIRE_SSN, "412,30");
    let imported = validate(&ctx, read(&ctx, &old(ACCENTS)).await?).await?;
    assert_eq!(
        imported[0].fund_id, accents.id,
        "spelled as on the statement"
    );

    let third = "Mutuelle Generale";
    let new = payment("20/05", third, "LUCIE EXEMPLE", "2000000000002", "60,00");
    let read = read(&ctx, &(old(third) + &new)).await?;
    let named: Vec<i64> = read
        .already_imported_groups
        .iter()
        .map(|g| g.total_amount)
        .collect();
    assert_eq!(named, [412_300]);
    assert_eq!(not_found(&read), 1, "Lucie's line alone");
    let groups = validate(&ctx, read).await?;

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].total_amount, 60_000);
    assert_eq!(groups[0].fund_id, capitals.id);
    let payments: Vec<(String, i64)> = sqlx::query_as(
        "SELECT fund_id, total_amount FROM fund_payment_group ORDER BY total_amount",
    )
    .fetch_all(&ctx.pool)
    .await?;
    assert_eq!(payments, [(capitals.id, 60_000), (accents.id, 412_300)]);
    assert_eq!(recorded(&ctx).await?, [CAPITALS, ACCENTS]);
    Ok(())
}

/// FPA-260 — a new fund the statement spells in two ways is created once, as in the
/// first of its payments.
#[tokio::test]
async fn fpa_260_a_new_fund_spelled_in_two_ways_is_created_once() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let statement = payment("02/05", ACCENTS, "CLAIRE EXEMPLE", CLAIRE_SSN, "60,00")
        + &payment("20/05", CAPITALS, "LUCIE EXEMPLE", "2000000000002", "76,80");

    let groups = validate(&ctx, read(&ctx, &statement).await?).await?;

    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].fund_id, groups[1].fund_id);
    assert_eq!(recorded(&ctx).await?, [ACCENTS]);
    Ok(())
}

/// FPA-052, FPA-056 — a payment imported under one spelling since the statement was read
/// is refused under another.
#[tokio::test]
async fn fpa_052_056_a_payment_imported_meanwhile_under_another_spelling_is_refused(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, CAPITALS).await?;
    record(&ctx, ACCENTS).await?;
    let spelled = |fund| payment("02/05", fund, "CLAIRE EXEMPLE", CLAIRE_SSN, "60,00");
    let read_before = read(&ctx, &spelled("Mutuelle Generale")).await?;
    validate(&ctx, read(&ctx, &spelled(ACCENTS)).await?).await?;

    let refused = validate(&ctx, read_before).await;

    let error = refused.expect_err("the payment is recorded already");
    assert!(error.to_string().contains("already imported"), "{error}");
    Ok(())
}

/// FPA-057 — the payment goes to the first in alphabetical order, and the procedure it
/// pays keeps the other spelling it was recorded under.
#[tokio::test]
async fn fpa_057_a_procedure_of_the_other_spelling_keeps_its_fund() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let capitals = record(&ctx, CAPITALS).await?;
    let accents = record(&ctx, ACCENTS).await?;
    let procedure = procedure_of_claire(&ctx, &accents).await?;
    let third = "Mutuelle Generale";
    let statement = payment("02/05", third, "CLAIRE EXEMPLE", CLAIRE_SSN, "60,00");

    let groups = validate(&ctx, read(&ctx, &statement).await?).await?;

    assert_eq!(groups[0].fund_id, capitals.id);
    let paid = ctx.procedures.read_procedure(&procedure).await?;
    let paid = paid.expect("still there");
    assert_eq!(paid.fund_id, Some(accents.id));
    assert_eq!(paid.payment_status, ProcedureStatus::Reconciled);
    Ok(())
}

/// FPA-041, FPA-055 — a negative line takes the procedure waiting under the other
/// spelling of its fund.
#[tokio::test]
async fn fpa_041_055_a_negative_line_finds_its_procedure_under_either_spelling(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, CAPITALS).await?;
    let accents = record(&ctx, ACCENTS).await?;
    let claire = ctx
        .patients
        .create_patient(
            Some("CLAIRE EXEMPLE".to_string()),
            Some(CLAIRE_SSN.to_string()),
        )
        .await?;
    sqlx::query(
        "INSERT INTO \"procedure\" (id, patient_id, fund_id, procedure_type_id, procedure_date,
                                    billed_amount, payment_method, payment_status)
         VALUES ('waiting', ?, ?, 'import-pdf', '2026-04-28', -76800, 'NONE', 'CREATED')",
    )
    .bind(&claire.id)
    .bind(&accents.id)
    .execute(&ctx.pool)
    .await?;
    let statement = format!(
        "02/05/2026 001 {CAPITALS} LUCIE EXEMPLE 2000000000002 SF 28/04/2026 412,30 €\n\
         02/05/2026 002 {CAPITALS} CLAIRE EXEMPLE {CLAIRE_SSN} SF 28/04/2026 -76,80 €\n\
         Total réglé le 02/05/2026 par {CAPITALS} 335,50 €\n"
    );

    let read = read(&ctx, &statement).await?;

    assert_eq!(not_found(&read), 1, "Lucie's line alone");
    let taken = read.candidates.iter().flat_map(|c| &c.procedure_ids);
    assert_eq!(taken.collect::<Vec<_>>(), ["waiting"]);
    Ok(())
}

/// PRO-S5 — the form refuses a fund already recorded in another spelling.
#[tokio::test]
async fn pro_s5_a_fund_typed_again_in_another_spelling_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, CAPITALS).await?;

    let again = ctx
        .funds
        .create_fund(ACCENTS.to_string(), "Mutuelle".to_string())
        .await;

    assert!(matches!(again, Err(FundError::IdentifierAlreadyUsed)));
    assert_eq!(recorded(&ctx).await?, [CAPITALS]);
    Ok(())
}

/// PRO-S6 — a fund recorded twice can still be edited.
#[tokio::test]
async fn pro_s6_a_fund_recorded_twice_changes_its_name() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, CAPITALS).await?;
    let second = record(&ctx, ACCENTS).await?;

    let edit = Fund::restore(
        second.id.clone(),
        ACCENTS.to_string(),
        "Mutuelle".to_string(),
    );
    ctx.funds.update_fund(edit).await?;

    let read = ctx.funds.read_fund(&second.id).await?;
    let read = read.expect("still there");
    assert_eq!(read.name, "Mutuelle");
    assert_eq!(recorded(&ctx).await?, [CAPITALS, ACCENTS]);
    Ok(())
}
