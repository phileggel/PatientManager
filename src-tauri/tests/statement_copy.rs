#![cfg(feature = "dev-fixtures")]
//! The anonymised copy of a statement, from its PDF to the PDF support makes of the copy
//! (`docs/spec/core/statement-copy.md`; `docs/spec/core/import-codec-fixtures.md`, IFC-066,
//! IFC-067), against an in-memory SQLite database.

mod common;

use std::path::Path;
use std::process::{Command, Output};
use std::sync::Arc;

use patient_manager_app::{
    context::{
        fund::{
            FundPaymentService, FundRepository, FundService, SqliteFundPaymentRepository,
            SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{ProcedureService, SqliteProcedureRefundRepository, SqliteProcedureRepository},
    },
    shared::{event_bus::EventBus, pdf_extractor::extract_pdf_text, uow::SqlxTransactionManager},
    use_cases::fund_payment_reconciliation::{
        api::reconcile_and_create_candidates_fn,
        parsing::pdf_parser::parse_pdf_text,
        statement_copy::{RealDataKind, StatementCopyService},
        AutoCorrection, FundPaymentReconciliationOrchestrator, ReconciliationMatch,
        ReconciliationService, StatementCopyError,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

async fn database() -> anyhow::Result<SqlitePool> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

fn copies(pool: &SqlitePool) -> StatementCopyService {
    StatementCopyService::new(
        Arc::new(SqlitePatientRepository::new(pool.clone())),
        Arc::new(SqliteFundRepository::new(pool.clone())),
    )
}

fn patients(pool: &SqlitePool) -> Arc<PatientService> {
    Arc::new(PatientService::new(
        Arc::new(SqlitePatientRepository::new(pool.clone())),
        Arc::new(EventBus::new()),
    ))
}

fn make_pdf(copy: &Path, pdf: &Path) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_generate_fixtures"))
        .arg("fund-pdf-copy")
        .args([copy, pdf])
        .output()
}

/// ASC-S3 — support imports the PDF of a copy in an application with one fund and no patient.
#[tokio::test]
async fn asc_s3_support_replays_the_statement() -> anyhow::Result<()> {
    let (statement, expected) = common::fixtures::fund_pdf::unparsed_line_present();
    let dir = tempfile::tempdir()?;
    let (copy_file, pdf) = (dir.path().join("copy.txt"), dir.path().join("copy.pdf"));
    let users = copies(&database().await?);
    let copy = users.prepare(&statement).await?;
    assert_eq!((copy.read_count, copy.unread_lines.len()), (1, 1));
    users.save(&copy_file).await?;

    let made = make_pdf(&copy_file, &pdf)?;
    assert!(made.status.success(), "{made:?}");
    let parsed = parse_pdf_text(&extract_pdf_text(&pdf)?);
    assert_eq!(parsed.unparsed_line_count, 1);
    let (group, real) = (&parsed.groups[0], &expected.groups[0]);
    assert_eq!(group.payment_date, real.payment_date);
    assert_eq!(group.total_amount, real.total_amount);
    assert_ne!(group.lines[0].patient_name, real.lines[0].patient_name);
    assert_ne!(group.fund_label, real.fund_label);

    let pool = database().await?;
    let bus = Arc::new(EventBus::new());
    let funds = Arc::new(SqliteFundRepository::new(pool.clone()));
    let payments = Arc::new(SqliteFundPaymentRepository::new(pool.clone()));
    let procedures = Arc::new(SqliteProcedureRepository::new(pool.clone()));
    funds.create_fund("75", "CPAM n° 75").await?;
    let reading = Arc::new(ReconciliationService::new(
        procedures.clone(),
        funds.clone(),
        payments.clone(),
        Arc::new(SqlitePatientRepository::new(pool.clone())),
        Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
    ));
    let read = reconcile_and_create_candidates_fn(parsed.clone(), reading).await?;
    let ReconciliationMatch::NotFoundIssue { pdf_line, .. } = &read.reconciliation.matches[0]
    else {
        anyhow::bail!("the line is not found: {:?}", read.reconciliation.matches);
    };
    let created = AutoCorrection::CreateProcedure {
        line_index: pdf_line.line_index,
        ssn: pdf_line.ssn.clone(),
        patient_name: pdf_line.patient_name.clone(),
        procedure_date: pdf_line.procedure_start_date,
        billed_amount: pdf_line.amount,
        pdf_fund_label: pdf_line.fund_name.clone(),
    };
    let validation = FundPaymentReconciliationOrchestrator::new(
        Arc::new(FundService::new(funds.clone(), bus.clone())),
        Arc::new(ProcedureService::new(procedures, bus.clone())),
        Arc::new(FundPaymentService::new(payments, bus)),
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );
    let recorded = validation
        .create_multiple_with_auto_corrections(read.candidates, vec![created], patients(&pool))
        .await?;

    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].total_amount, real.total_amount);
    assert_eq!(recorded[0].payment_date, real.payment_date);
    let fund = (funds.read_all_funds().await?.into_iter())
        .find(|fund| fund.id == recorded[0].fund_id)
        .map(|fund| format!("CPAM n° {}", fund.fund_identifier));
    assert_eq!(fund, Some(group.fund_label.clone()));
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM patient WHERE ssn IS NOT NULL")
        .fetch_all(&pool)
        .await?;
    assert_eq!(names, [group.lines[0].patient_name.clone()]);
    Ok(())
}

/// ASC-030 — nothing is left to save after a refusal, even the copy prepared before it.
#[tokio::test]
async fn asc_030_a_refused_copy_cannot_be_saved() -> anyhow::Result<()> {
    let (statement, _) = common::fixtures::fund_pdf::unparsed_line_present();
    let pool = database().await?;
    let service = copies(&pool);
    service.prepare(&statement).await?;
    // Two words of the total line, which a copy keeps.
    patients(&pool)
        .create_patient(Some("Réglé TOTAL".to_string()), None)
        .await?;

    let refused = service.prepare(&statement).await;

    let Err(StatementCopyError::HoldsRealData { places }) = refused else {
        anyhow::bail!("not refused: {refused:?}");
    };
    assert_eq!(places.len(), 1);
    assert_eq!(places[0].kind, RealDataKind::Name);
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("copy.txt");
    assert_eq!(
        service.save(&file).await,
        Err(StatementCopyError::CopyFailed)
    );
    assert!(!file.exists());
    Ok(())
}

#[tokio::test]
async fn asc_031_a_file_that_is_no_pdf_has_its_own_refusal() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("letter.pdf");
    std::fs::write(&file, "not a pdf")?;
    let refused = copies(&database().await?).prepare(&file).await;
    assert_eq!(refused, Err(StatementCopyError::PdfExtractionFailed));
    Ok(())
}

/// IFC-066 — pages of one line, and one with no text, stay apart in the PDF.
#[test]
fn ifc_066_the_lines_of_the_pdf_are_those_of_the_copy() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (copy, pdf) = (dir.path().join("copy.txt"), dir.path().join("copy.pdf"));
    std::fs::write(
        &copy,
        "Lines read: 0\nUnread lines: 1\n\nPage 1, line 1: XXX  9 X\n\n\
         === Page 1 ===\nXXX  9 X\n=== Page 2 ===\nÉX 99,99 €\n=== Page 3 ===\n\
         === Page 4 ===\nX° 9\nXX\nXXX\n=== Page 5 ===\nXXXX\n",
    )?;
    let made = make_pdf(&copy, &pdf)?;
    assert!(made.status.success(), "{made:?}");

    let text = extract_pdf_text(&pdf)?;
    let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(
        lines,
        ["XXX  9 X", "ÉX 99,99 €", "X° 9", "XX", "XXX", "XXXX"]
    );
    Ok(())
}

#[test]
fn ifc_067_a_pdf_inside_the_repository_is_refused() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let copy = dir.path().join("copy.txt");
    std::fs::write(&copy, "=== Page 1 ===\nXXX\n")?;
    let pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fund_pdf/ifc_067.pdf");

    let refused = make_pdf(&copy, &pdf)?;

    let is_written = pdf.exists();
    if is_written {
        std::fs::remove_file(&pdf)?;
    }
    assert!(!refused.status.success() && !is_written);
    Ok(())
}
