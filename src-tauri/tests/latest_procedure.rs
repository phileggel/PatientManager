//! What the next procedure's form proposes follows the patient's latest procedure
//! (`docs/spec/core/procedure-orchestration.md`, PRO-260 to PRO-265), when a fund statement
//! creates or corrects it, and when the user edits it.

#[path = "common/bank.rs"]
mod bank;
use bank::{bank_entries, bank_links};

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::{
        fund::{
            FundPaymentService, FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{Patient, PatientService, SqlitePatientRepository},
        procedure::{
            Procedure, ProcedureService, ProcedureTypeService, SqliteProcedureRefundRepository,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{
        event_bus::{EventBus, PatientUpdated, ProcedureUpdated},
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
    let transactions = Arc::new(SqlxTransactionManager::new(pool.clone()));
    let funds = Arc::new(FundService::new(fund_repo.clone(), bus.clone()));
    let patients = Arc::new(PatientService::new(patient_repo.clone(), bus.clone()));
    let procedures = Arc::new(ProcedureService::new(procedure_repo.clone(), bus.clone()));
    Ok(Ctx {
        types: ProcedureTypeService::new(type_repo.clone(), bus.clone()),
        form: ProcedureOrchestrationService {
            context_procedure_service: procedures.clone(),
            patient_repository: patient_repo.clone(),
            procedure_type_repository: type_repo,
            fund_repository: fund_repo.clone(),
            procedure_refund_repository: refund_repo.clone(),
            patient_service: patients.clone(),
            bank_entries: bank_entries(&pool, &bus),
            bank_links: bank_links(&pool),
            tracking: transactions.clone(),
        },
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
            expected_payment_method: Default::default(),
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

/// Records a procedure of September for the patient holding this SSN, recorded when unknown.
async fn record(
    ctx: &Ctx,
    (name, ssn): (&str, &str),
    day: u32,
    amount: i64,
    procedure_type: &str,
    fund: Option<&str>,
) -> anyhow::Result<Procedure> {
    let patient = match ctx.patients.find_patient_by_ssn(ssn).await? {
        Some(patient) => patient,
        None => {
            (ctx.patients)
                .create_patient(Some(name.to_string()), Some(ssn.to_string()))
                .await?
        }
    };
    let created = (ctx.form)
        .create_procedure(CreateProcedureRequest {
            patient_id: patient.id,
            fund_id: fund.map(str::to_string),
            procedure_type_id: procedure_type.to_string(),
            procedure_date: september(day),
            billed_amount: amount,
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            expected_payment_method: Default::default(),
            is_confirmed: true,
        })
        .await?;
    Ok(created)
}

async fn consultation(ctx: &Ctx) -> anyhow::Result<String> {
    let created = (ctx.types)
        .add_procedure_type("Consultation".to_string(), 0, None)
        .await?;
    Ok(created.id)
}

const HUGO: (&str, &str) = ("Hugo Exemple", "1000000000004");
const INES: (&str, &str) = ("Inès Exemple", "2000000000005");

#[tokio::test]
async fn pro_s16_the_fund_given_after_the_procedure_is_added_is_proposed() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let kind = consultation(&ctx).await?;
    let fund = (ctx.funds)
        .create_fund("931".to_string(), "CPAM".to_string())
        .await?;
    let mut procedure = record(&ctx, HUGO, 14, 60_000, &kind, None).await?;
    let patients_updated = ctx.bus.subscribe::<PatientUpdated>()?;
    let procedures_updated = ctx.bus.subscribe::<ProcedureUpdated>()?;

    procedure.fund_id = Some(fund.id.clone());
    ctx.form.edit_procedure(procedure).await?;

    assert_eq!(
        proposed(&patient(&ctx, HUGO.1).await?),
        (Some(kind.as_str()), Some(fund.id.as_str()), Some(60_000))
    );
    assert_eq!((patients_updated.len(), procedures_updated.len()), (1, 1));
    Ok(())
}

#[tokio::test]
async fn pro_s17_a_procedure_given_to_another_patient_moves_what_both_are_proposed(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let kind = consultation(&ctx).await?;
    record(&ctx, INES, 1, 20_000, &kind, None).await?;
    record(&ctx, HUGO, 2, 40_000, &kind, None).await?;
    let mut procedure = record(&ctx, HUGO, 14, 60_000, &kind, None).await?;
    let patients_updated = ctx.bus.subscribe::<PatientUpdated>()?;

    procedure.patient_id = patient(&ctx, INES.1).await?.id;
    ctx.form.edit_procedure(procedure).await?;

    let (hugo, ines) = (patient(&ctx, HUGO.1).await?, patient(&ctx, INES.1).await?);
    assert_eq!(hugo.latest_procedure_amount, Some(40_000));
    assert_eq!(ines.latest_procedure_amount, Some(60_000));
    assert_eq!(patients_updated.len(), 1);
    Ok(())
}

#[tokio::test]
async fn pro_264_an_older_procedure_edited_and_left_older_changes_nothing_proposed(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let kind = consultation(&ctx).await?;
    let mut older = record(&ctx, HUGO, 2, 40_000, &kind, None).await?;
    record(&ctx, HUGO, 14, 60_000, &kind, None).await?;
    let before = patient(&ctx, HUGO.1).await?;

    older.billed_amount = 45_000;
    older.procedure_date = september(10);
    ctx.form.edit_procedure(older).await?;

    let after = patient(&ctx, HUGO.1).await?;
    assert_eq!(proposed(&after), proposed(&before));
    assert_eq!(after.latest_date, before.latest_date);
    Ok(())
}

/// PRO-270 — of two on one date, the first recorded counts, an edited one keeping its rank.
#[tokio::test]
async fn pro_264_an_edit_that_brings_two_to_one_date_keeps_the_first_recorded() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    let kind = consultation(&ctx).await?;
    let mut first = record(&ctx, HUGO, 2, 40_000, &kind, None).await?;
    record(&ctx, HUGO, 14, 60_000, &kind, None).await?;

    first.procedure_date = september(14);
    ctx.form.edit_procedure(first).await?;

    let hugo = patient(&ctx, HUGO.1).await?;
    assert_eq!(hugo.latest_procedure_amount, Some(40_000));
    Ok(())
}

/// Claire's statement line of 14/09/2026, of 60,00 €, validated with these corrections.
async fn validate_claire_s_line(ctx: &Ctx, corrections: Vec<AutoCorrection>) -> anyhow::Result<()> {
    let text = format!(
        "25/09/2026 001 CPAM n° 931 CLAIRE EXEMPLE {CLAIRE} SF 14/09/2026 60,00 €\n\
         Total réglé le 25/09/2026 par CPAM (n° 931) 60,00 €"
    );
    let read = ctx.reading.reconcile(parse_pdf_text(&text)).await?;
    (ctx.validation)
        .create_multiple_with_auto_corrections(read.candidates, corrections, ctx.patients.clone())
        .await?;
    Ok(())
}

#[tokio::test]
async fn pro_s18_a_statement_that_corrects_the_last_procedure_changes_what_is_proposed(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let (kind, mutual) = record_claire(&ctx).await?;
    let claire = ("Claire Exemple", CLAIRE);
    let last = record(&ctx, claire, 14, 60_000, &kind, Some(&mutual)).await?;
    let patients_updated = ctx.bus.subscribe::<PatientUpdated>()?;

    validate_claire_s_line(
        &ctx,
        vec![AutoCorrection::FundMismatch {
            procedure_id: last.id,
            pdf_fund_label: "CPAM n° 931".to_string(),
        }],
    )
    .await?;

    let cpam = cpam_id(&ctx).await?;
    assert_eq!(
        proposed(&patient(&ctx, CLAIRE).await?),
        (Some(kind.as_str()), Some(cpam.as_str()), Some(60_000))
    );
    assert_eq!(patients_updated.len(), 1);
    Ok(())
}

#[tokio::test]
async fn pro_265_an_amount_or_a_date_a_statement_corrects_moves_what_is_proposed(
) -> anyhow::Result<()> {
    for (day, amount) in [(14, 50_000), (13, 60_000)] {
        let ctx = build_ctx().await?;
        let cpam = (ctx.funds)
            .create_fund("931".to_string(), "CPAM".to_string())
            .await?;
        let kind = consultation(&ctx).await?;
        let claire = ("Claire Exemple", CLAIRE);
        let procedure_id = (record(&ctx, claire, day, amount, &kind, Some(&cpam.id)).await?).id;
        let correction = if day == 14 {
            AutoCorrection::AmountMismatch {
                procedure_id,
                pdf_amount: 60_000,
            }
        } else {
            AutoCorrection::DateMismatch {
                procedure_id,
                pdf_date: september(14),
            }
        };

        validate_claire_s_line(&ctx, vec![correction]).await?;

        let claire = patient(&ctx, CLAIRE).await?;
        assert_eq!(claire.latest_procedure_amount, Some(60_000), "{day}");
        assert_eq!(claire.latest_date, Some(september(14)), "{day}");
    }
    Ok(())
}

#[tokio::test]
async fn pro_265_a_procedure_created_with_a_correction_counts_too() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let cpam = (ctx.funds)
        .create_fund("931".to_string(), "CPAM".to_string())
        .await?;
    let kind = consultation(&ctx).await?;
    let claire = ("Claire Exemple", CLAIRE);
    let corrected = record(&ctx, claire, 14, 50_000, &kind, Some(&cpam.id)).await?;
    let text = format!(
        "25/09/2026 001 CPAM n° 931 CLAIRE EXEMPLE {CLAIRE} SF 14/09/2026 60,00 €\n\
         25/09/2026 001 CPAM n° 931 CLAIRE EXEMPLE {CLAIRE} SF 16/09/2026 70,00 €\n\
         Total réglé le 25/09/2026 par CPAM (n° 931) 130,00 €"
    );
    let read = ctx.reading.reconcile(parse_pdf_text(&text)).await?;

    (ctx.validation)
        .create_multiple_with_auto_corrections(
            read.candidates,
            vec![
                AutoCorrection::AmountMismatch {
                    procedure_id: corrected.id,
                    pdf_amount: 60_000,
                },
                AutoCorrection::CreateProcedure {
                    line_index: 1,
                    ssn: CLAIRE.to_string(),
                    patient_name: "CLAIRE EXEMPLE".to_string(),
                    procedure_date: september(16),
                    billed_amount: 70_000,
                    pdf_fund_label: "CPAM n° 931".to_string(),
                },
            ],
            ctx.patients.clone(),
        )
        .await?;

    let claire = patient(&ctx, CLAIRE).await?;
    assert_eq!(claire.latest_date, Some(september(16)));
    assert_eq!(
        proposed(&claire),
        (Some(kind.as_str()), Some(cpam.id.as_str()), Some(70_000))
    );
    Ok(())
}
