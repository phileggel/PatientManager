//! What the next procedure's form proposes follows the patient's latest procedure
//! (`docs/spec/core/procedure-orchestration.md`, PRO-260 to PRO-263), when a fund statement
//! creates it.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        fund::{
            FundPaymentService, FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{Patient, PatientService, SqlitePatientRepository},
        procedure::{
            ProcedureService, ProcedureTypeService, SqliteProcedureRefundRepository,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{
        event_bus::{EventBus, PatientUpdated},
        uow::SqlxTransactionManager,
    },
    use_cases::{
        fund_payment_reconciliation::{
            parsing::pdf_parser::parse_pdf_text, AutoCorrection,
            FundPaymentReconciliationOrchestrator, ReconciliationService,
        },
        procedure_orchestration::{CreateProcedureRequest, ProcedureOrchestrationService},
    },
};
use sqlx::sqlite::SqlitePoolOptions;

const CLAIRE: &str = "2000000000001";
const PAUL: &str = "2000000000002";
const LUCIE: &str = "2000000000003";

struct Ctx {
    bus: Arc<EventBus>,
    funds: Arc<FundService>,
    patients: Arc<PatientService>,
    types: ProcedureTypeService,
    form: ProcedureOrchestrationService,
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
    let type_repo = Arc::new(SqliteProcedureTypeRepository::new(pool.clone()));
    let refund_repo = Arc::new(SqliteProcedureRefundRepository::new(pool.clone()));
    let transactions = Arc::new(SqlxTransactionManager::new(pool));
    let funds = Arc::new(FundService::new(fund_repo.clone(), bus.clone()));
    let patients = Arc::new(PatientService::new(patient_repo.clone(), bus.clone()));
    let procedures = Arc::new(ProcedureService::new(procedure_repo.clone(), bus.clone()));
    Ok(Ctx {
        types: ProcedureTypeService::new(type_repo.clone(), bus.clone()),
        form: ProcedureOrchestrationService::new(
            procedures.clone(),
            patient_repo.clone(),
            type_repo,
            fund_repo.clone(),
            refund_repo.clone(),
            patients.clone(),
            transactions.clone(),
        ),
        reading: ReconciliationService::new(
            procedure_repo,
            fund_repo,
            payment_repo.clone(),
            patient_repo,
            refund_repo,
        ),
        validation: FundPaymentReconciliationOrchestrator::new(
            funds.clone(),
            procedures,
            Arc::new(FundPaymentService::new(payment_repo, bus.clone())),
            transactions,
        ),
        bus,
        funds,
        patients,
    })
}

fn september(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, day).expect("a valid date")
}

/// Records Claire with a `Consultation` of 02/09/2026, 40,00 €, for a mutual fund. Gives the
/// type's id and the fund's.
async fn record_claire(ctx: &Ctx) -> anyhow::Result<(String, String)> {
    let mutual = (ctx.funds)
        .create_fund("501".to_string(), "Mutuelle générale".to_string())
        .await?;
    let consultation = (ctx.types)
        .add_procedure_type("Consultation".to_string(), 0, None)
        .await?;
    let claire = (ctx.patients)
        .create_patient(Some("Claire Exemple".to_string()), Some(CLAIRE.to_string()))
        .await?;
    (ctx.form)
        .create_procedure(CreateProcedureRequest {
            patient_id: claire.id,
            fund_id: Some(mutual.id.clone()),
            procedure_type_id: consultation.id.clone(),
            procedure_date: september(2),
            billed_amount: 40_000,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            is_confirmed: false,
        })
        .await?;
    Ok((consultation.id, mutual.id))
}

/// Imports a statement of CPAM Paris with these lines (name, SSN, day of September, amount as
/// written, and in thousandths), and validates it, a procedure created for each.
async fn import_statement(
    ctx: &Ctx,
    lines: &[(&str, &str, u32, &str, i64)],
    total: &str,
) -> anyhow::Result<()> {
    let mut text = String::new();
    for (name, ssn, day, written, _) in lines {
        text +=
            &format!("25/09/2026 001 CPAM n° 931 {name} {ssn} SF {day:02}/09/2026 {written} €\n");
    }
    text += &format!("Total réglé le 25/09/2026 par CPAM (n° 931) {total} €");
    let read = ctx.reading.reconcile(parse_pdf_text(&text)).await?;
    let corrections = (0..)
        .zip(lines)
        .map(
            |(line_index, (name, ssn, day, _, amount))| AutoCorrection::CreateProcedure {
                line_index,
                ssn: ssn.to_string(),
                patient_name: name.to_string(),
                procedure_date: september(*day),
                billed_amount: *amount,
                pdf_fund_label: "CPAM n° 931".to_string(),
            },
        )
        .collect();
    (ctx.validation)
        .create_multiple_with_auto_corrections(read.candidates, corrections, ctx.patients.clone())
        .await?;
    Ok(())
}

async fn patient(ctx: &Ctx, ssn: &str) -> anyhow::Result<Patient> {
    let found = ctx.patients.find_patient_by_ssn(ssn).await?;
    found.ok_or_else(|| anyhow::anyhow!("no patient holds this SSN"))
}

/// What the form proposes for a patient: the type, the fund, the amount.
fn proposed(patient: &Patient) -> (Option<&str>, Option<&str>, Option<i64>) {
    (
        patient.latest_procedure_type.as_deref(),
        patient.latest_fund.as_deref(),
        patient.latest_procedure_amount,
    )
}

async fn cpam_id(ctx: &Ctx) -> anyhow::Result<String> {
    let funds = ctx.funds.read_all_funds().await?;
    let cpam = funds
        .into_iter()
        .find(|fund| fund.name != "Mutuelle générale");
    Ok(cpam.expect("the statement created its fund").id)
}

#[tokio::test]
async fn pro_s8_a_statement_adds_a_more_recent_procedure() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (consultation, _) = record_claire(&ctx).await?;
    let patients_updated = ctx.bus.subscribe::<PatientUpdated>()?;

    import_statement(
        &ctx,
        &[("CLAIRE EXEMPLE", CLAIRE, 14, "60,00", 60_000)],
        "60,00",
    )
    .await?;

    let cpam = cpam_id(&ctx).await?;
    let claire = patient(&ctx, CLAIRE).await?;
    assert_eq!(
        proposed(&claire),
        (
            Some(consultation.as_str()),
            Some(cpam.as_str()),
            Some(60_000)
        )
    );
    assert_eq!(claire.latest_date, Some(september(14)));
    // PRO-262 — told once.
    assert_eq!(patients_updated.len(), 1);
    Ok(())
}

#[tokio::test]
async fn pro_s10_a_refund_line_not_linked_is_not_the_latest() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (consultation, mutual) = record_claire(&ctx).await?;

    import_statement(
        &ctx,
        &[
            ("CLAIRE EXEMPLE", CLAIRE, 14, "-76,80", -76_800),
            ("PAUL EXEMPLE", PAUL, 15, "100,00", 100_000),
        ],
        "23,20",
    )
    .await?;

    let claire = patient(&ctx, CLAIRE).await?;
    assert_eq!(
        proposed(&claire),
        (
            Some(consultation.as_str()),
            Some(mutual.as_str()),
            Some(40_000)
        )
    );
    Ok(())
}

#[tokio::test]
async fn pro_s11_the_type_of_a_statement_is_not_proposed() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;

    import_statement(
        &ctx,
        &[("LUCIE EXEMPLE", LUCIE, 14, "60,00", 60_000)],
        "60,00",
    )
    .await?;

    let cpam = cpam_id(&ctx).await?;
    let lucie = patient(&ctx, LUCIE).await?;
    assert_eq!(proposed(&lucie), (None, Some(cpam.as_str()), Some(60_000)));
    Ok(())
}

#[tokio::test]
async fn pro_262_of_two_lines_on_one_date_the_first_of_the_statement_counts() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    record_claire(&ctx).await?;

    import_statement(
        &ctx,
        &[
            ("CLAIRE EXEMPLE", CLAIRE, 10, "20,00", 20_000),
            ("CLAIRE EXEMPLE", CLAIRE, 14, "60,00", 60_000),
            ("CLAIRE EXEMPLE", CLAIRE, 14, "70,00", 70_000),
        ],
        "150,00",
    )
    .await?;

    assert_eq!(
        patient(&ctx, CLAIRE).await?.latest_procedure_amount,
        Some(60_000)
    );
    Ok(())
}
