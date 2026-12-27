//! A validation is judged on the statement's lines and the procedures as they are recorded
//! at that moment (FPA-301 to FPA-304, FPA-310), whatever the screen sent.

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
            PaymentMethod, ProcedureService, ProcedureStatus, ProcedureTypeService,
            SqliteProcedureRefundRepository, SqliteProcedureRepository,
            SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::fund_payment_reconciliation::{
        parsing::pdf_parser::parse_pdf_text, AmountChoice, AutoCorrection, DistributionShare,
        FundPaymentReconciliationError, FundPaymentReconciliationOrchestrator,
        ReconcileAndCandidatesResponse, ReconciliationService,
    },
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

struct Ctx {
    pool: SqlitePool,
    funds: Arc<FundService>,
    patients: Arc<PatientService>,
    procedures: Arc<ProcedureService>,
    types: ProcedureTypeService,
    reading: ReconciliationService,
    validation: FundPaymentReconciliationOrchestrator,
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let bus = Arc::new(EventBus::new());
    let fund_repo = Arc::new(SqliteFundRepository::new(pool.clone()));
    let payment_repo = Arc::new(SqliteFundPaymentRepository::new(pool.clone()));
    let patient_repo = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let procedure_repo = Arc::new(SqliteProcedureRepository::new(pool.clone()));
    let funds = Arc::new(FundService::new(fund_repo.clone(), bus.clone()));
    let procedures = Arc::new(ProcedureService::new(procedure_repo.clone(), bus.clone()));
    Ok(Ctx {
        patients: Arc::new(PatientService::new(patient_repo.clone(), bus.clone())),
        types: ProcedureTypeService::new(
            Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
            bus.clone(),
        ),
        reading: ReconciliationService::new(
            procedure_repo,
            fund_repo,
            payment_repo.clone(),
            patient_repo,
            Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        ),
        validation: FundPaymentReconciliationOrchestrator::new(
            funds.clone(),
            procedures.clone(),
            Arc::new(FundPaymentService::new(payment_repo, bus)),
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        ),
        funds,
        procedures,
        pool,
    })
}

fn april(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 4, day).expect("a valid date")
}

/// Claire's procedures, one per (day of April, billed amount), of a fund.
async fn record(ctx: &Ctx, fund: &str, billed: &[(u32, i64)]) -> anyhow::Result<Vec<String>> {
    let fund = (ctx.funds)
        .create_fund(fund.to_string(), fund.to_string())
        .await?;
    let visit = (ctx.types)
        .add_procedure_type("Visite".to_string(), 0, None)
        .await?;
    let claire = (ctx.patients)
        .create_patient(
            Some("Claire Exemple".to_string()),
            Some("2000000000001".to_string()),
        )
        .await?;
    let mut ids = Vec::new();
    for (day, amount) in billed {
        let procedure = (ctx.procedures)
            .create_procedure(
                claire.id.clone(),
                Some(fund.id.clone()),
                visit.id.clone(),
                april(*day),
                *amount,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await?;
        ids.push(procedure.id);
    }
    Ok(ids)
}

/// A statement of the fund 931: Claire's line of 28/04/2026, 160,00 €, and its total.
async fn read_claire_s_line(
    ctx: &Ctx,
    total: &str,
) -> anyhow::Result<ReconcileAndCandidatesResponse> {
    let parsed = parse_pdf_text(&format!(
        "02/05/2026 001 CPAM n° 931 CLAIRE EXEMPLE 2000000000001 SF 28/04/2026 160,00 €\n\
         Total réglé le 02/05/2026 par CPAM (n° 931) {total} €"
    ));
    Ok(ctx.reading.reconcile(parsed).await?)
}

async fn validate(
    ctx: &Ctx,
    read: ReconcileAndCandidatesResponse,
    corrections: Vec<AutoCorrection>,
) -> Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError> {
    (ctx.validation)
        .create_multiple_with_auto_corrections(read.candidates, corrections, ctx.patients.clone())
        .await
}

/// Asserts the refusal's code, and that nothing was written.
async fn assert_refused(
    ctx: &Ctx,
    result: Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError>,
    code: &str,
) -> anyhow::Result<()> {
    let refusal = serde_json::to_value(result.expect_err("refused"))?;
    assert_eq!(refusal["code"], code);
    let (payments, paid): (i64, i64) = sqlx::query_as(
        r#"SELECT (SELECT COUNT(*) FROM fund_payment_group),
                  (SELECT COUNT(*) FROM "procedure" WHERE paid_amount IS NOT NULL)"#,
    )
    .fetch_one(&ctx.pool)
    .await?;
    assert_eq!((payments, paid), (0, 0), "nothing is written");
    Ok(())
}

#[tokio::test]
async fn fpa_301_a_line_with_no_procedure_refuses_the_validation() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let read = read_claire_s_line(&ctx, "160,00").await?;

    let result = validate(&ctx, read, vec![]).await;

    assert_refused(&ctx, result, "LineAmountsDiffer").await
}

#[tokio::test]
async fn fpa_301_an_amount_left_different_refuses_the_validation() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, "931", &[(28, 150_000)]).await?;
    let read = read_claire_s_line(&ctx, "160,00").await?;
    assert_eq!(read.issue_count, 1);

    let result = validate(&ctx, read, vec![]).await;

    assert_refused(&ctx, result, "LineAmountsDiffer").await
}

#[tokio::test]
async fn fpa_301_a_disputed_procedure_counts_with_its_paid_amount() -> anyhow::Result<()> {
    for (paid_amount, is_accepted) in [(160_000, true), (150_000, false)] {
        let ctx = build_ctx().await?;
        let ids = record(&ctx, "931", &[(28, 200_000)]).await?;
        let read = read_claire_s_line(&ctx, "160,00").await?;
        let dispute = AutoCorrection::DisputeAmount {
            procedure_id: ids[0].clone(),
            paid_amount,
        };

        let result = validate(&ctx, read, vec![dispute]).await;

        if is_accepted {
            assert_eq!(result?.len(), 1);
        } else {
            assert_refused(&ctx, result, "LineAmountsDiffer").await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn fpa_302_a_fund_or_a_date_left_different_refuses_the_validation() -> anyhow::Result<()> {
    for (fund, day) in [("MGEN", 28), ("931", 27)] {
        let ctx = build_ctx().await?;
        record(&ctx, fund, &[(day, 160_000)]).await?;
        let read = read_claire_s_line(&ctx, "160,00").await?;
        assert_eq!(read.issue_count, 1, "{fund}, {day}");

        let result = validate(&ctx, read, vec![]).await;

        assert_refused(&ctx, result, "MatchedProcedureDiffers").await?;
    }
    Ok(())
}

#[tokio::test]
async fn fpa_303_a_procedure_changed_since_the_reading_refuses_the_validation() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    let ids = record(&ctx, "931", &[(28, 160_000)]).await?;
    let read = read_claire_s_line(&ctx, "160,00").await?;
    assert_eq!(read.issue_count, 0);
    let mut changed = (ctx.procedures.read_procedure(&ids[0]).await?).expect("recorded");
    changed.billed_amount = 170_000;
    ctx.procedures.update_procedure(changed).await?;

    let result = validate(&ctx, read, vec![]).await;

    assert_refused(&ctx, result, "LineAmountsDiffer").await
}

#[tokio::test]
async fn fpa_310_a_total_that_differs_from_its_lines_is_recorded_as_stated() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, "931", &[(28, 160_000)]).await?;
    let read = read_claire_s_line(&ctx, "170,00").await?;

    let created = validate(&ctx, read, vec![]).await?;

    assert_eq!(created[0].total_amount, 170_000);
    Ok(())
}

#[tokio::test]
async fn fpa_304_a_distribution_is_judged_on_its_amounts_and_choices() -> anyhow::Result<()> {
    use AmountChoice::{Corrected, Disputed};
    let ctx = build_ctx().await?;
    let ids = record(&ctx, "931", &[(27, 60_000), (28, 90_000)]).await?;

    for (first, second, is_accepted) in [
        ((60_000, None), (100_000, None), true),
        ((60_000, None), (90_000, None), false),
        ((50_000, None), (110_000, None), false),
        ((50_000, Some(Corrected)), (110_000, None), true),
        ((50_000, Some(Disputed)), (110_000, Some(Corrected)), true),
        ((70_000, Some(Disputed)), (90_000, None), false),
        ((-10_000, Some(Disputed)), (170_000, None), false),
        ((i64::MAX, None), (i64::MAX, None), false),
    ] {
        let shares = [first, second]
            .iter()
            .zip(&ids)
            .map(|((amount, choice), id)| DistributionShare {
                procedure_id: id.clone(),
                amount: *amount,
                choice: *choice,
            })
            .collect();
        let answer = (ctx.validation)
            .is_distribution_accepted(160_000, shares)
            .await?;
        assert_eq!(answer, is_accepted, "{first:?}, {second:?}");
    }
    Ok(())
}

#[tokio::test]
async fn fpa_303_a_distribution_over_a_procedure_deleted_since_is_refused() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let gone = DistributionShare {
        procedure_id: "gone".to_string(),
        amount: 160_000,
        choice: None,
    };

    let answer = (ctx.validation)
        .is_distribution_accepted(160_000, vec![gone])
        .await;

    let refusal = serde_json::to_value(answer.expect_err("refused"))?;
    assert_eq!(refusal["code"], "ProcedureNotFound");
    Ok(())
}
