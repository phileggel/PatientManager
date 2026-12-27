//! Integration tests for a statement with a payment whose names cannot be read
//! (`docs/spec/core/fund-payment-auto-match.md`, FPA-032 to FPA-037, FPA-054, FPA-073,
//! FPA-074, FPA-077), from its text to its validation, against an in-memory SQLite database.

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
        api::reconcile_and_create_candidates_fn, parsing::pdf_parser::parse_pdf_text,
        AutoCorrection, FundPaymentReconciliationError, FundPaymentReconciliationOrchestrator,
        ReconcileAndCandidatesResponse, ReconciliationMatch, ReconciliationService,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const CLAIRE_READ: &str = "\
02/05/2026 001 CPAM n° 931 CLAIRE EXEMPLE 2000000000001 SF 28/04/2026 412,30 €
Total réglé le 02/05/2026 par la Caisse (n° 931) 412,30 €
";
const EMMA_NOT_READ: &str = "\
02/05/2026 002 MGEN EMMA EXEMPLE 2000000000002 SF 27/04/2026 60,00 €
Total réglé le 02/05/2026 par Mutuelle générale 60,00 €
";

struct Ctx {
    reading: Arc<ReconciliationService>,
    validation: FundPaymentReconciliationOrchestrator,
    patients: Arc<PatientService>,
    pool: SqlitePool,
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let bus = Arc::new(EventBus::new());
    let funds = Arc::new(SqliteFundRepository::new(pool.clone()));
    let payments = Arc::new(SqliteFundPaymentRepository::new(pool.clone()));
    let procedures = Arc::new(SqliteProcedureRepository::new(pool.clone()));
    let patients = Arc::new(SqlitePatientRepository::new(pool.clone()));
    Ok(Ctx {
        reading: Arc::new(ReconciliationService::new(
            procedures.clone(),
            funds.clone(),
            payments.clone(),
            patients.clone(),
            Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        )),
        validation: FundPaymentReconciliationOrchestrator::new(
            Arc::new(FundService::new(funds, bus.clone())),
            Arc::new(ProcedureService::new(procedures, bus.clone())),
            Arc::new(FundPaymentService::new(payments, bus.clone())),
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        ),
        patients: Arc::new(PatientService::new(patients, bus)),
        pool,
    })
}

async fn read(
    ctx: &Ctx,
    text: &str,
) -> Result<ReconcileAndCandidatesResponse, FundPaymentReconciliationError> {
    reconcile_and_create_candidates_fn(parse_pdf_text(text), ctx.reading.clone()).await
}

/// Validates with every line not found created (« Créer un nouvel acte »).
async fn validate(
    ctx: &Ctx,
    read: ReconcileAndCandidatesResponse,
) -> Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError> {
    let corrections = read
        .reconciliation
        .matches
        .into_iter()
        .filter_map(|found| match found {
            ReconciliationMatch::NotFoundIssue { pdf_line, .. } => {
                Some(AutoCorrection::CreateProcedure {
                    line_index: pdf_line.line_index,
                    ssn: pdf_line.ssn,
                    patient_name: pdf_line.patient_name,
                    procedure_date: pdf_line.procedure_start_date,
                    billed_amount: pdf_line.amount,
                    pdf_fund_label: pdf_line.fund_name,
                })
            }
            _ => None,
        })
        .collect();
    ctx.validation
        .create_multiple_with_auto_corrections(read.candidates, corrections, ctx.patients.clone())
        .await
}

fn day(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).expect("a real date")
}

/// The payments named as not read: fund, payment date, stated total.
fn unread(read: &ReconcileAndCandidatesResponse) -> Vec<(&str, NaiveDate, i64)> {
    read.unread_groups
        .iter()
        .map(|g| (g.fund_label.as_str(), g.payment_date, g.total_amount))
        .collect()
}

async fn patient_names(ctx: &Ctx) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT name FROM patient ORDER BY name")
        .fetch_all(&ctx.pool)
        .await?)
}

/// FPA-S11 — The line's number is enough, whatever the total line says.
#[tokio::test]
async fn fpa_s11_the_total_names_the_fund_in_other_words() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let read = read(
        &ctx,
        "02/05/2026 001 CPAM n° 931 CLAIRE EXEMPLE 2000000000001 SF 28/04/2026 60,00 €\n\
         Total réglé le 02/05/2026 par CPAM DE PARIS 60,00 €",
    )
    .await?;
    assert!(read.unread_groups.is_empty());

    let created = validate(&ctx, read).await?;

    assert_eq!(patient_names(&ctx).await?, ["CLAIRE EXEMPLE"]);
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].total_amount, 60_000);
    let fund: String = sqlx::query_scalar("SELECT fund_identifier FROM fund WHERE id = ?")
        .bind(&created[0].fund_id)
        .fetch_one(&ctx.pool)
        .await?;
    assert_eq!(fund, "931");
    Ok(())
}

/// FPA-S12 — The payment that cannot be read is named and not recorded; the other is.
#[tokio::test]
async fn fpa_s12_one_payment_cannot_be_read_the_other_is_imported() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let read = read(&ctx, &format!("{CLAIRE_READ}{EMMA_NOT_READ}")).await?;

    assert_eq!(unread(&read), [("Mutuelle générale", day(5, 2), 60_000)]);
    assert_eq!(read.issue_count, 1, "Claire's line alone");
    let range = read
        .pdf_date_range
        .as_ref()
        .expect("the statement has lines");
    assert_eq!(
        (range.start, range.end),
        (day(4, 27), day(4, 28)),
        "FPA-074"
    );

    let created = validate(&ctx, read).await?;

    assert_eq!(created.len(), 1);
    assert_eq!(created[0].total_amount, 412_300);
    assert_eq!(patient_names(&ctx).await?, ["CLAIRE EXEMPLE"]);
    assert_eq!(created[0].lines.len(), 1);
    let paid_for: String = sqlx::query_scalar(
        "SELECT patient.name FROM procedure JOIN patient ON patient.id = procedure.patient_id \
         WHERE procedure.id = ?",
    )
    .bind(&created[0].lines[0].procedure_id)
    .fetch_one(&ctx.pool)
    .await?;
    assert_eq!(
        paid_for, "CLAIRE EXEMPLE",
        "the payment holds their procedure"
    );
    Ok(())
}

/// FPA-S13 — A part of the fund's name is not enough, and nothing is left to validate.
#[tokio::test]
async fn fpa_s13_the_line_gives_a_part_of_the_fund_s_name_only() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let read = read(
        &ctx,
        "02/05/2026 001 MGEN EMMA EXEMPLE 2000000000002 SF 28/04/2026 60,00 €\n\
         Total réglé le 02/05/2026 par MGEN PARIS 60,00 €",
    )
    .await?;

    assert_eq!(unread(&read), [("MGEN PARIS", day(5, 2), 60_000)]);
    assert!(read.candidates.is_empty());
    assert!(!read.already_imported, "FPA-059");
    Ok(())
}

/// FPA-S14 — Read again, the statement still names the payment that could not be read.
#[tokio::test]
async fn fpa_s14_the_same_statement_is_imported_again() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let statement = format!("{CLAIRE_READ}{EMMA_NOT_READ}");
    let first = read(&ctx, &statement).await?;
    validate(&ctx, first).await?;

    let again = read(&ctx, &statement).await?;

    assert!(!again.already_imported, "FPA-054");
    assert_eq!(unread(&again), [("Mutuelle générale", day(5, 2), 60_000)]);
    let imported: Vec<_> = again
        .already_imported_groups
        .iter()
        .map(|g| (g.fund_label.as_str(), g.total_amount))
        .collect();
    assert_eq!(imported, [("CPAM n° 931", 412_300)]);
    assert!(again.candidates.is_empty());
    let alone = read(&ctx, CLAIRE_READ).await?;
    assert!(
        alone.already_imported,
        "FPA-058, once every payment is read"
    );
    Ok(())
}

/// FPA-054, FPA-072, FPA-074 — With nothing left to match, each payment is named once, under
/// its own reason, those not read in the order of the PDF.
#[tokio::test]
async fn fpa_054_imported_left_out_and_unread_payments_are_each_named() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let first = read(&ctx, CLAIRE_READ).await?;
    validate(&ctx, first).await?;

    let again = read(
        &ctx,
        &format!(
            "{EMMA_NOT_READ}{CLAIRE_READ}\
             04/05/2026 003 CPAM n° 751 LOU EXEMPLE 2000000000003 SF 28/04/2026 -10,00 €\n\
             Total réglé le 04/05/2026 par la Caisse (n° 751) -10,00 €\n\
             03/05/2026 004 MGEN NOA EXEMPLE 2000000000004 SF 28/04/2026 20,00 €\n\
             Total réglé le 03/05/2026 par MGEN PARIS 20,00 €\n"
        ),
    )
    .await?;

    assert_eq!(
        unread(&again),
        [
            ("Mutuelle générale", day(5, 2), 60_000),
            ("MGEN PARIS", day(5, 3), 20_000)
        ]
    );
    assert_eq!(again.already_imported_groups.len(), 1);
    assert_eq!(again.left_out_groups.len(), 1);
    assert_eq!(again.left_out_groups[0].total_amount, -10_000);
    assert!(again.candidates.is_empty());
    assert!(!again.already_imported);
    Ok(())
}

/// FPA-077 — A payment that is not positive is left out, read or not.
#[tokio::test]
async fn fpa_077_a_payment_not_read_and_not_positive_is_left_out_alone() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let read = read(
        &ctx,
        "02/05/2026 001 MGEN EMMA EXEMPLE 2000000000002 SF 28/04/2026 -60,00 €\n\
         Total réglé le 02/05/2026 par Mutuelle générale -60,00 €",
    )
    .await?;

    assert!(read.unread_groups.is_empty());
    let left_out: Vec<_> = read
        .left_out_groups
        .iter()
        .map(|g| (g.fund_label.as_str(), g.total_amount))
        .collect();
    assert_eq!(left_out, [("Mutuelle générale", -60_000)]);
    Ok(())
}

/// Emma's line, whose total the application does not recognise.
const EMMA_WITHOUT_TOTAL: &str = "\
02/05/2026 002 CPAM n° 931 EMMA EXEMPLE 2000000000002 SF 27/04/2026 60,00 €
Somme versée : 60,00 €
";

/// FPA-S27 — A line no total closes is made known, and the other payment is imported.
#[tokio::test]
async fn fpa_s27_the_last_total_of_the_statement_is_not_recognised() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let statement = format!("{CLAIRE_READ}{EMMA_WITHOUT_TOTAL}");
    let parsed = parse_pdf_text(&statement);

    assert_eq!(parsed.unparsed_line_count, 1);
    assert_eq!(
        parsed.unparsed_lines,
        ["02/05/2026 002 CPAM n° 931 EMMA EXEMPLE 2000000000002 SF 27/04/2026 60,00 €"]
    );

    let read = read(&ctx, &statement).await?;
    let range = read
        .pdf_date_range
        .as_ref()
        .expect("the statement has lines");
    assert_eq!(
        (range.start, range.end),
        (day(4, 27), day(4, 28)),
        "the line's dates count toward the report's period"
    );
    let created = validate(&ctx, read).await?;

    assert_eq!(created.len(), 1);
    assert_eq!(created[0].total_amount, 412_300);
    assert_eq!(patient_names(&ctx).await?, ["CLAIRE EXEMPLE"]);
    Ok(())
}

/// FPA-S29 — Read again, the statement still makes the line known.
#[tokio::test]
async fn fpa_s29_the_same_statement_again_with_a_line_still_not_read() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let first = read(&ctx, &format!("{CLAIRE_READ}{EMMA_WITHOUT_TOTAL}")).await?;
    validate(&ctx, first).await?;

    let not_recognised = "02/05/2026 002 CPAM EMMA EXEMPLE 2000 SF 27/04/2026 60,00 €\n";
    for not_read in [EMMA_WITHOUT_TOTAL, not_recognised] {
        let again = read(&ctx, &format!("{CLAIRE_READ}{not_read}")).await?;

        assert!(!again.already_imported, "FPA-054: {not_read}");
        assert_eq!(again.already_imported_groups.len(), 1);
        assert!(again.candidates.is_empty(), "nothing can be validated");
    }
    Ok(())
}

/// FPA-S30 — With no total recognised, the lines are made known and nothing is refused.
#[tokio::test]
async fn fpa_s30_no_total_of_the_statement_is_recognised() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let line = "02/05/2026 002 CPAM n° 931 EMMA EXEMPLE 2000000000002 SF 27/04/2026 20,00 €\n";
    let statement = format!("{}Somme versée : 60,00 €\n", line.repeat(3));

    assert_eq!(parse_pdf_text(&statement).unparsed_line_count, 3);
    let read = read(&ctx, &statement).await?;

    assert!(!read.already_imported);
    assert!(read.candidates.is_empty(), "nothing can be validated");
    Ok(())
}

/// FPA-S35 — A line whose total is not recognised stays out of the next payment.
#[tokio::test]
async fn fpa_s35_a_total_in_the_middle_is_not_recognised() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let statement = format!(
        "{EMMA_WITHOUT_TOTAL}\
         05/05/2026 003 CPAM n° 931 CLAIRE EXEMPLE 2000000000001 SF 28/04/2026 412,30 €\n\
         Total réglé le 05/05/2026 par la Caisse (n° 931) 412,30 €\n"
    );
    let parsed = parse_pdf_text(&statement);
    assert_eq!(
        parsed.unparsed_lines,
        ["02/05/2026 002 CPAM n° 931 EMMA EXEMPLE 2000000000002 SF 27/04/2026 60,00 €"]
    );

    let unclosed = parsed.unclosed_dates.expect("Emma's line has a date");
    assert_eq!((unclosed.start, unclosed.end), (day(4, 27), day(4, 27)));

    let read = read(&ctx, &statement).await?;
    let created = validate(&ctx, read).await?;

    assert_eq!(created.len(), 1);
    assert_eq!(
        (created[0].payment_date, created[0].total_amount),
        (day(5, 5), 412_300)
    );
    assert_eq!(created[0].lines.len(), 1);
    assert_eq!(patient_names(&ctx).await?, ["CLAIRE EXEMPLE"]);
    Ok(())
}

/// Claire's procedure of 28/04/2026, 160,00 €, for the fund `MUTUELLE 403`.
async fn record_claire_s_procedure(ctx: &Ctx) -> anyhow::Result<String> {
    let bus = Arc::new(EventBus::new());
    let fund = FundService::new(
        Arc::new(SqliteFundRepository::new(ctx.pool.clone())),
        bus.clone(),
    )
    .create_fund("MUTUELLE 403".to_string(), "MUTUELLE 403".to_string())
    .await?;
    let visit = ProcedureTypeService::new(
        Arc::new(SqliteProcedureTypeRepository::new(ctx.pool.clone())),
        bus.clone(),
    )
    .add_procedure_type("Visite".to_string(), 160_000, None)
    .await?;
    let claire = (ctx.patients)
        .create_patient(
            Some("Claire Exemple".to_string()),
            Some("2000000000001".to_string()),
        )
        .await?;
    let procedure = ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(ctx.pool.clone())),
        bus,
    )
    .create_procedure(
        claire.id,
        Some(fund.id),
        visit.id,
        day(4, 28),
        160_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await?;
    Ok(procedure.id)
}

/// FPA-S36 — The number the line gives with its fund is no part of the total.
#[tokio::test]
async fn fpa_s36_the_fund_s_name_ends_with_a_number() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let procedure = record_claire_s_procedure(&ctx).await?;
    let read = read(
        &ctx,
        "02/05/2026 001 MUTUELLE 403 CLAIRE EXEMPLE 2000000000001 SF 28/04/2026 160,00 €\n\
         Total réglé le 02/05/2026 par MUTUELLE 403 160,00 €",
    )
    .await?;
    assert_eq!(read.issue_count, 0, "Claire's line is not one to handle");
    let created = validate(&ctx, read).await?;

    assert_eq!(created.len(), 1);
    assert_eq!(created[0].total_amount, 160_000);
    assert_eq!(created[0].lines.len(), 1);
    assert_eq!(created[0].lines[0].procedure_id, procedure);
    let funds: Vec<(String, String)> = sqlx::query_as("SELECT id, name FROM fund")
        .fetch_all(&ctx.pool)
        .await?;
    assert_eq!(
        funds,
        [(created[0].fund_id.clone(), "MUTUELLE 403".to_string())]
    );
    Ok(())
}
